use crate::coach::audio::{AudioBackend, AudioOutput, NoopAudioBackend};
use crate::coach::corner_segmenter::CornerSegmenter;
use crate::coach::racing_line::{RacingLineEvaluator, ReferenceStore};
use crate::coach::trail_brake::TrailBrakeEvaluator;
use crate::coach::types::{CoachMode, CoachingEvent, CornerTrace, DeliveryMode, TelemetrySample};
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
            let _ = self.evaluate_corner(corner);
        }
        if !corners.is_empty() {
            self.references.update_if_better(track_id, corners);
        }
    }

    /// Pump one queued audio message (non-blocking, caller-controlled).
    pub fn pump_audio(&mut self) -> Result<Option<String>, String> {
        if self.mode.is_muted() {
            return Ok(None);
        }
        Ok(self.audio.pump()?.map(|m| m.text))
    }

    fn accepts_sample(&self, sample: &TelemetrySample) -> bool {
        !sample.is_in_pit && sample.is_valid_lap && !sample.has_yellow_flag
    }

    fn evaluate_corner(&mut self, corner: CornerTrace) -> Vec<CoachingEvent> {
        let mut events = self.trail_brake.evaluate(&corner);

        if let Some(reference) = self
            .references
            .get(&self.current_track)
            .and_then(|lap| lap.corners.get(corner.corner_index))
        {
            events.extend(self.racing_line.evaluate(&corner, reference));
        } else {
            // No reference yet: seed from this corner as a baseline.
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
                self.audio
                    .enqueue(event.priority, key, event.spoken_text.clone());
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
        spoken: Vec<String>,
    }
    impl AudioBackend for RecordingBackend {
        fn speak(&mut self, text: &str) -> Result<(), String> {
            self.spoken.push(text.to_string());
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
        let mut out = Vec::new();
        // Straight
        for i in 0..15 {
            let t = lap as u64 * 10000 + i * 16;
            out.extend(engine.push_sample(sample(lap, t, i as f32 * 0.01, 180.0, 0.0, 0.0, 0.8)));
        }
        // Braking before turn-in
        for i in 0..6 {
            let t = lap as u64 * 10000 + 240 + i * 16;
            out.extend(engine.push_sample(sample(
                lap,
                t,
                0.15 + i as f32 * 0.005,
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
                0.18 + i as f32 * 0.01,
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
                0.30 + i as f32 * 0.01,
                110.0 + i as f32 * 5.0,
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
        while engine.pump_audio().unwrap().is_some() {
            spoken_count += 1;
        }
        assert!(spoken_count >= 1, "first lap should produce a live cue");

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
