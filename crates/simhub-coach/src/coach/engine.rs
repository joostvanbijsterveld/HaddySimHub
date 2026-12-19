use crate::coach::audio::{AudioBackend, AudioOutput, NoopAudioBackend};
use crate::coach::corner_segmenter::CornerSegmenter;
use crate::coach::racing_line::{RacingLineEvaluator, ReferenceStore};
use crate::coach::trail_brake::TrailBrakeEvaluator;
use crate::coach::types::{
    CoachMode, CoachingEvent, CornerTrace, DeliveryMode, EarconCue, TelemetrySample,
};
use std::collections::HashMap;

/// Main orchestrator: feed samples in, get coaching events out.
///
/// It owns no threads and no audio device; callers drive it from their
/// telemetry loop and call [`CoachEngine::pump_audio`] periodically.
pub struct CoachEngine<B: AudioBackend = NoopAudioBackend> {
    mode: CoachMode,
    segmenter: CornerSegmenter,
    trail_brake: TrailBrakeEvaluator,
    racing_line: RacingLineEvaluator,
    references: ReferenceStore,
    audio: AudioOutput<B>,
    debrief: Vec<CoachingEvent>,
    completed_corners: Vec<CornerTrace>,
    /// Per (corner_index, rule) cooldown in completed-lap units.
    last_spoken_lap: HashMap<(usize, crate::coach::types::RuleId), u32>,
    lap_cooldown: u32,
    current_lap: u32,
    current_track: String,
}

impl CoachEngine<NoopAudioBackend> {
    pub fn muted() -> Self {
        Self::with_backend(NoopAudioBackend)
    }
}

impl<B: AudioBackend> CoachEngine<B> {
    pub fn with_backend(backend: B) -> Self {
        Self {
            mode: CoachMode::LiveAndDebrief,
            segmenter: CornerSegmenter::new(),
            trail_brake: TrailBrakeEvaluator::default(),
            racing_line: RacingLineEvaluator::default(),
            references: ReferenceStore::default(),
            audio: AudioOutput::new(backend),
            debrief: Vec::new(),
            completed_corners: Vec::new(),
            last_spoken_lap: HashMap::new(),
            lap_cooldown: 2,
            current_lap: 0,
            current_track: String::new(),
        }
    }

    pub fn set_mode(&mut self, mode: CoachMode) {
        self.mode = mode;
    }

    pub fn mode(&self) -> CoachMode {
        self.mode
    }

    pub fn debrief_events(&self) -> &[CoachingEvent] {
        &self.debrief
    }

    pub fn take_debrief(&mut self) -> Vec<CoachingEvent> {
        std::mem::take(&mut self.debrief)
    }

    pub fn take_completed_corners(&mut self) -> Vec<CornerTrace> {
        std::mem::take(&mut self.completed_corners)
    }

    pub fn audio(&self) -> &AudioOutput<B> {
        &self.audio
    }

    pub fn audio_mut(&mut self) -> &mut AudioOutput<B> {
        &mut self.audio
    }

    /// Feed a telemetry sample. Completed-corner events are returned.
    pub fn push_sample(&mut self, sample: TelemetrySample) -> Vec<CoachingEvent> {
        if !self.accepts_sample(&sample) {
            return Vec::new();
        }
        self.current_lap = sample.completed_laps;
        self.current_track = sample.track_id.clone();

        let mut out = Vec::new();
        if let Some(corner) = self.segmenter.push(sample) {
            self.completed_corners.push(corner.clone());
            out.extend(self.evaluate_corner(corner));
        }
        out
    }

    /// Call at lap boundary to flush an in-progress corner and refresh reference.
    pub fn finish_lap(&mut self, track_id: &str, completed_lap: u32, corners: &[CornerTrace]) {
        self.current_lap = completed_lap;
        self.current_track = track_id.to_string();
        if let Some(corner) = self.segmenter.flush() {
            self.completed_corners.push(corner.clone());
            let _ = self.evaluate_corner(corner);
        }
        if !corners.is_empty() {
            self.references.update_if_better(track_id, corners);
        }
    }

    /// Pump one queued audio message (non-blocking, caller-controlled).
    pub fn pump_audio(&mut self) -> Result<Option<EarconCue>, String> {
        if self.mode.is_muted() {
            return Ok(None);
        }
        Ok(self.audio.pump()?.map(|m| m.cue))
    }

    fn accepts_sample(&self, sample: &TelemetrySample) -> bool {
        !sample.is_in_pit && sample.is_valid_lap && !sample.has_yellow_flag
    }

    fn evaluate_corner(&mut self, corner: CornerTrace) -> Vec<CoachingEvent> {
        let mut events = self.trail_brake.evaluate(&corner);

        if let Some(reference) = self.references.get(&self.current_track).and_then(|lap| {
            lap.corners
                .iter()
                .find(|r| r.corner_index == corner.corner_index)
        }) {
            events.extend(self.racing_line.evaluate(&corner, reference));
        } else if self.references.get(&self.current_track).is_none() {
            // No reference lap yet: seed from this corner as a baseline.
            // Once a lap exists, only finish_lap (with a full lap of
            // corners) replaces it, so single corners cannot overwrite it.
            self.references
                .update_if_better(&self.current_track, std::slice::from_ref(&corner));
        }

        // Sort by priority descending for deterministic handling.
        events.sort_by(|a, b| b.priority.cmp(&a.priority));

        let mut emitted = Vec::new();
        for event in events {
            let speak_now = self.should_speak_live(&event);
            if speak_now {
                let key = format!(
                    "{}:{}:{:?}",
                    self.current_track, event.corner_index, event.rule_id
                );
                self.audio.enqueue(event.priority, key, event.cue);
                self.last_spoken_lap
                    .insert((event.corner_index, event.rule_id), self.current_lap);
            }

            if self.mode.allows_debrief() && event.delivery == DeliveryMode::LapDebrief {
                self.debrief.push(event.clone());
            }
            // Live cues are also useful in logs/UI; always emit.
            emitted.push(event);
        }
        emitted
    }

    fn should_speak_live(&self, event: &CoachingEvent) -> bool {
        if !self.mode.allows_live() || event.delivery != DeliveryMode::LiveCue {
            return false;
        }
        let key = (event.corner_index, event.rule_id);
        match self.last_spoken_lap.get(&key) {
            Some(last_lap) => self.current_lap.saturating_sub(*last_lap) >= self.lap_cooldown,
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::audio::AudioBackend;
    use crate::coach::types::RuleId;

    #[derive(Default)]
    struct RecordingBackend {
        played: Vec<EarconCue>,
    }
    impl AudioBackend for RecordingBackend {
        fn play_clip(&mut self, cue: EarconCue) -> Result<(), String> {
            self.played.push(cue);
            Ok(())
        }
    }

    fn sample(
        lap: u32,
        t: u64,
        pos: f32,
        speed: f32,
        brake: f32,
        steer: f32,
        gas: f32,
    ) -> TelemetrySample {
        TelemetrySample {
            timestamp_ms: t,
            track_id: "monza".into(),
            completed_laps: lap,
            sector_index: 1,
            normalized_pos: pos,
            world_pos: [pos * 100.0, 0.0, 0.0],
            speed_kmh: speed,
            gas,
            brake,
            steer_angle: steer,
            wheel_slip: [0.0; 4],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        }
    }

    fn drive_corner(
        engine: &mut CoachEngine<RecordingBackend>,
        lap: u32,
        brake_release_early: bool,
    ) -> Vec<CoachingEvent> {
        drive_corner_at(engine, lap, brake_release_early, 0.0, 0.0)
    }

    /// Drives one corner starting at `pos_offset` along the track, with the
    /// exit speeds shifted by `exit_speed_delta`. A non-zero offset makes the
    /// detected `corner_index` (quantized entry position) differ from the
    /// corner's position in detection order, as on a real lap.
    fn drive_corner_at(
        engine: &mut CoachEngine<RecordingBackend>,
        lap: u32,
        brake_release_early: bool,
        pos_offset: f32,
        exit_speed_delta: f32,
    ) -> Vec<CoachingEvent> {
        let mut out = Vec::new();
        // Straight
        for i in 0..15 {
            let t = lap as u64 * 10000 + i * 16;
            out.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + i as f32 * 0.01,
                180.0,
                0.0,
                0.0,
                0.8,
            )));
        }
        // Braking before turn-in
        for i in 0..6 {
            let t = lap as u64 * 10000 + 240 + i * 16;
            out.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + 0.15 + i as f32 * 0.005,
                175.0 - i as f32 * 4.0,
                0.85,
                0.02,
                0.0,
            )));
        }
        // Turn-in: release brake early (no trail) or keep trailing.
        for i in 0..12 {
            let t = lap as u64 * 10000 + 340 + i * 16;
            let brake = if brake_release_early {
                0.0
            } else {
                (0.55 - i as f32 * 0.05).max(0.0)
            };
            out.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + 0.18 + i as f32 * 0.01,
                150.0 - i as f32 * 5.0,
                brake,
                0.35,
                0.0,
            )));
        }
        // Exit
        for i in 0..15 {
            let t = lap as u64 * 10000 + 600 + i * 16;
            out.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + 0.30 + i as f32 * 0.01,
                110.0 + i as f32 * 5.0 + exit_speed_delta,
                0.0,
                0.02,
                0.9,
            )));
        }
        out
    }

    #[test]
    fn engine_emits_events_for_a_detected_corner() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        let all = drive_corner(&mut engine, 1, true);
        eprintln!(
            "events={} ids={:?}",
            all.len(),
            all.iter().map(|e| e.rule_id).collect::<Vec<_>>()
        );
        assert!(!all.is_empty());
        assert!(all.iter().any(|e| e.rule_id == RuleId::EarlyReleaseNoTrail));
    }

    #[test]
    fn a_second_lap_corner_matches_its_reference_by_corner_index() {
        fn is_racing_line(rule: RuleId) -> bool {
            matches!(
                rule,
                RuleId::EntryTooNarrow
                    | RuleId::EarlyApex
                    | RuleId::LateApexSuboptimal
                    | RuleId::LateApexEffective
                    | RuleId::PostApexThrottleLift
                    | RuleId::UnusedExitWidth
            )
        }

        let mut engine = CoachEngine::with_backend(RecordingBackend::default());

        // Lap 1: two corners at track positions whose quantized
        // corner_indices (~22 and ~112) differ from their detection-order
        // positions (0 and 1). The first corner only seeds the store; the
        // two-corner reference lap comes from finish_lap.
        let _ = drive_corner_at(&mut engine, 1, true, 0.10, 0.0);
        let _ = drive_corner_at(&mut engine, 1, true, 0.55, 0.0);
        let corners = engine.take_completed_corners();
        assert_eq!(corners.len(), 2);
        let (first, second) = (&corners[0], &corners[1]);
        assert_ne!(first.corner_index, second.corner_index);
        assert!(second.corner_index > 10);
        engine.finish_lap("monza", 1, &corners);

        let stored = engine.references.get("monza").expect("reference lap");
        assert_eq!(stored.corners.len(), 2);
        assert_eq!(stored.corners[0].corner_index, first.corner_index);
        assert_eq!(stored.corners[1].corner_index, second.corner_index);

        // Lap 2: the second corner again, with a much lower exit speed and
        // identical positions. Matching its own reference can only trigger
        // the exit-speed rule; matching the first corner (or any wrong
        // corner) would also fire entry/apex rules from the position gap.
        let lap2 = drive_corner_at(&mut engine, 2, true, 0.55, -30.0);
        let lap2_corners = engine.take_completed_corners();
        assert_eq!(lap2_corners.len(), 1);
        assert_eq!(lap2_corners[0].corner_index, second.corner_index);
        assert!(
            lap2.iter().any(|e| matches!(
                e.rule_id,
                RuleId::PostApexThrottleLift | RuleId::UnusedExitWidth
            )),
            "lap 2 must emit the exit-speed racing-line event, got {:?}",
            lap2.iter().map(|e| e.rule_id).collect::<Vec<_>>()
        );
        assert!(
            !lap2.iter().any(|e| matches!(
                e.rule_id,
                RuleId::EntryTooNarrow
                    | RuleId::EarlyApex
                    | RuleId::LateApexSuboptimal
                    | RuleId::LateApexEffective
            )),
            "lap 2 matched the wrong reference corner: {:?}",
            lap2.iter().map(|e| e.rule_id).collect::<Vec<_>>()
        );

        // A corner with no reference (different corner_index, also slower)
        // must not produce racing-line events against some other corner.
        let unmatched = drive_corner_at(&mut engine, 2, true, 0.30, -30.0);
        let unmatched_corners = engine.take_completed_corners();
        assert_eq!(unmatched_corners.len(), 1);
        assert_ne!(unmatched_corners[0].corner_index, first.corner_index);
        assert_ne!(unmatched_corners[0].corner_index, second.corner_index);
        assert!(
            !unmatched.iter().any(|e| is_racing_line(e.rule_id)),
            "an unmatched corner must not emit racing-line events, got {:?}",
            unmatched.iter().map(|e| e.rule_id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_second_unmatched_corner_does_not_overwrite_the_seeded_reference() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());

        // First corner seeds the reference store (no finish_lap in between).
        let _ = drive_corner_at(&mut engine, 1, true, 0.10, 0.0);
        let first = engine.take_completed_corners();
        assert_eq!(first.len(), 1);
        let seeded = engine.references.get("monza").expect("seeded lap");
        assert_eq!(seeded.corners.len(), 1);
        assert_eq!(seeded.corners[0].corner_index, first[0].corner_index);

        // A second, different corner with higher exit speeds (so it would
        // win update_if_better as a single-corner lap) must not replace it.
        let _ = drive_corner_at(&mut engine, 1, true, 0.55, 20.0);
        let second = engine.take_completed_corners();
        assert_eq!(second.len(), 1);
        assert_ne!(second[0].corner_index, first[0].corner_index);
        // The overwrite precondition: as single-corner laps the second
        // corner must actually out-score the first (exit + 0.5 * min), or
        // update_if_better would keep the seed even without the guard.
        let score = |t: &CornerTrace| t.exit_speed_kmh + 0.5 * t.min_speed_kmh;
        assert!(
            score(&second[0]) > score(&first[0]),
            "second corner score {} must beat first {}",
            score(&second[0]),
            score(&first[0])
        );

        let stored = engine.references.get("monza").expect("stored lap");
        assert_eq!(stored.corners.len(), 1);
        assert_eq!(
            stored.corners[0].corner_index, first[0].corner_index,
            "the seeded reference must survive a second unmatched corner"
        );
    }

    fn push_partial_corner(engine: &mut CoachEngine<RecordingBackend>, lap: u32) {
        // Straight approach
        for i in 0..15 {
            let t = lap as u64 * 10000 + i * 16;
            engine.push_sample(sample(lap, t, i as f32 * 0.01, 180.0, 0.0, 0.0, 0.8));
        }
        // Turn-in: keep steering above steer_off so the corner stays open.
        for i in 0..8 {
            let t = lap as u64 * 10000 + 240 + i * 16;
            engine.push_sample(sample(
                lap,
                t,
                0.15 + i as f32 * 0.01,
                150.0 - i as f32 * 4.0,
                0.5,
                0.35,
                0.0,
            ));
        }
    }

    #[test]
    fn a_corner_flushed_at_lap_end_is_returned_once_with_its_samples() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        push_partial_corner(&mut engine, 1);
        assert!(engine.take_completed_corners().is_empty());

        engine.finish_lap("monza", 1, &[]);

        let flushed = engine.take_completed_corners();
        assert_eq!(flushed.len(), 1);
        assert!(flushed[0].samples.len() >= 8);
        assert!(flushed[0].samples.iter().any(|s| s.steer_abs() >= 0.3));
        assert!(engine.take_completed_corners().is_empty());
    }

    #[test]
    fn finish_lap_without_an_in_progress_corner_adds_no_completed_corner() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        for i in 0..15 {
            engine.push_sample(sample(1, i * 16, i as f32 * 0.01, 180.0, 0.0, 0.0, 0.8));
        }
        assert!(engine.take_completed_corners().is_empty());

        engine.finish_lap("monza", 1, &[]);

        assert!(engine.take_completed_corners().is_empty());
    }

    #[test]
    fn an_already_taken_corner_is_not_duplicated_by_finish_lap() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        let events = drive_corner(&mut engine, 1, true);
        assert!(!events.is_empty());
        let corners = engine.take_completed_corners();
        assert_eq!(corners.len(), 1);
        let debrief_before = engine.debrief_events().len();

        engine.finish_lap("monza", 1, &corners);

        assert!(engine.take_completed_corners().is_empty());
        assert_eq!(engine.debrief_events().len(), debrief_before);
    }

    #[test]
    fn muted_mode_produces_no_audio() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        engine.set_mode(CoachMode::Muted);
        let _ = drive_corner(&mut engine, 1, true);
        let spoken = engine.pump_audio().unwrap();
        assert!(spoken.is_none());
        assert!(engine.audio().is_empty());
    }

    #[test]
    fn invalid_or_pit_samples_are_ignored() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        let mut pit = sample(1, 0, 0.0, 50.0, 0.0, 0.0, 0.0);
        pit.is_in_pit = true;
        let mut invalid = sample(1, 16, 0.01, 50.0, 0.0, 0.0, 0.0);
        invalid.is_valid_lap = false;
        let mut yellow = sample(1, 32, 0.02, 50.0, 0.0, 0.0, 0.0);
        yellow.has_yellow_flag = true;

        assert!(engine.push_sample(pit).is_empty());
        assert!(engine.push_sample(invalid).is_empty());
        assert!(engine.push_sample(yellow).is_empty());
    }

    #[test]
    fn live_cues_respect_lap_cooldown() {
        let mut engine = CoachEngine::with_backend(RecordingBackend::default());
        let _ = drive_corner(&mut engine, 1, true);
        let mut spoken_count = 0;
        let mut played_cues = Vec::new();
        while let Some(cue) = engine.pump_audio().unwrap() {
            spoken_count += 1;
            played_cues.push(cue);
        }
        assert!(spoken_count >= 1, "first lap should produce a live cue");
        assert!(played_cues.contains(&EarconCue::BrakeError));

        let _ = drive_corner(&mut engine, 2, true);
        let mut spoken_count_lap2 = 0;
        while engine.pump_audio().unwrap().is_some() {
            spoken_count_lap2 += 1;
        }
        assert_eq!(spoken_count_lap2, 0, "cooldown should suppress lap 2");

        let _ = drive_corner(&mut engine, 4, true);
        let mut spoken_count_lap4 = 0;
        while engine.pump_audio().unwrap().is_some() {
            spoken_count_lap4 += 1;
        }
        assert!(
            spoken_count_lap4 >= 1,
            "lap 4 should speak again after cooldown"
        );
    }
}
