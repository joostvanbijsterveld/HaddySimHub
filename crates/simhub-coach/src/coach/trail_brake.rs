use crate::coach::types::{CoachingEvent, CornerTrace, DeliveryMode, RuleId, TelemetrySample};

/// Evaluates trail-braking quality for a completed corner.
#[derive(Debug, Clone)]
pub struct TrailBrakeEvaluator {
    pub steer_turn_in: f32,
    pub brake_active: f32,
    pub brake_trail_max: f32,
    pub abrupt_release_ms: u64,
}

impl Default for TrailBrakeEvaluator {
    fn default() -> Self {
        Self {
            steer_turn_in: 0.18,
            brake_active: 0.20,
            brake_trail_max: 0.70,
            abrupt_release_ms: 120,
        }
    }
}

impl TrailBrakeEvaluator {
    pub fn evaluate(&self, corner: &CornerTrace) -> Vec<CoachingEvent> {
        let mut events = Vec::new();
        let samples = &corner.samples;
        if samples.len() < 6 {
            return events;
        }

        let turn_in_idx = samples
            .iter()
            .position(|s| s.steer_abs() >= self.steer_turn_in)
            .unwrap_or(0);
        let apex_idx = samples
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.speed_kmh.total_cmp(&b.1.speed_kmh))
            .map(|(i, _)| i)
            .unwrap_or(samples.len() / 2);

        let brake_at_turn_in = samples.get(turn_in_idx).map(|s| s.brake).unwrap_or(0.0);
        let peak_brake_before_turn = samples[..=turn_in_idx]
            .iter()
            .map(|s| s.brake)
            .fold(0.0_f32, f32::max);
        let release_idx = find_release_index(samples, turn_in_idx, apex_idx, self.brake_active);
        let release_ms = release_duration_ms(samples, turn_in_idx, release_idx);
        let has_trail = has_trail_brake(samples, turn_in_idx, apex_idx, self.brake_active);
        let braked_before_turn = peak_brake_before_turn > self.brake_active;

        if braked_before_turn && !has_trail && brake_at_turn_in <= self.brake_active {
            events.push(CoachingEvent {
                rule_id: RuleId::EarlyReleaseNoTrail,
                corner_index: corner.corner_index,
                delivery: DeliveryMode::LiveCue,
                cue: RuleId::EarlyReleaseNoTrail.cue(),
                priority: 80,
                spoken_text: "Houd rem vast bij insturen".into(),
                message: format!(
                    "Bocht {}: rem werd losgelaten voor het insturen, geen trail braking.",
                    corner.corner_index + 1
                ),
                metric_summary: format!("rem bij insturen {:.0}%", brake_at_turn_in * 100.0),
            });
        }

        if let Some(ms) = release_ms {
            let abrupt = ms <= self.abrupt_release_ms;
            let meaningful_brake = brake_at_turn_in > 0.40 || peak_brake_before_turn > 0.60;
            if abrupt && meaningful_brake && !has_trail {
                events.push(CoachingEvent {
                    rule_id: RuleId::AbruptBrakeRelease,
                    corner_index: corner.corner_index,
                    delivery: DeliveryMode::LiveCue,
                    cue: RuleId::AbruptBrakeRelease.cue(),
                    priority: 75,
                    spoken_text: "Laat rem geleidelijk los".into(),
                    message: format!(
                        "Bocht {}: remdruk viel te abrupt weg tijdens het insturen.",
                        corner.corner_index + 1
                    ),
                    metric_summary: format!("release in {}ms", ms),
                });
            }
        }

        if is_overbrake_on_entry(samples, turn_in_idx, apex_idx, self.steer_turn_in) {
            events.push(CoachingEvent {
                rule_id: RuleId::OverBrakeOnEntry,
                corner_index: corner.corner_index,
                delivery: DeliveryMode::LiveCue,
                cue: RuleId::OverBrakeOnEntry.cue(),
                priority: 85,
                spoken_text: "Minder rem bij insturen".into(),
                message: format!(
                    "Bocht {}: te veel remdruk terwijl het stuur al ver ingedraaid is.",
                    corner.corner_index + 1
                ),
                metric_summary: "hoge rem + hoge stuurhoek".into(),
            });
        }

        let overbrake = is_overbrake_on_entry(samples, turn_in_idx, apex_idx, self.steer_turn_in);
        let abrupt = release_ms.is_some_and(|ms| ms <= self.abrupt_release_ms) && !has_trail;
        if has_trail && !overbrake && !abrupt {
            // Keep positive feedback low-priority and debrief-oriented.
            events.push(CoachingEvent {
                rule_id: RuleId::CleanTrailBrake,
                corner_index: corner.corner_index,
                delivery: DeliveryMode::LapDebrief,
                cue: RuleId::CleanTrailBrake.cue(),
                priority: 20,
                spoken_text: "Netjes trail braking".into(),
                message: format!(
                    "Bocht {}: remdruk werd geleidelijk afgebouwd tijdens het insturen.",
                    corner.corner_index + 1
                ),
                metric_summary: release_ms
                    .map(|ms| format!("release in {}ms", ms))
                    .unwrap_or_else(|| "trail aanwezig".into()),
            });
        }

        events
    }
}

fn find_release_index(
    samples: &[TelemetrySample],
    from: usize,
    to: usize,
    brake_active: f32,
) -> Option<usize> {
    let end = to.min(samples.len().saturating_sub(1));
    (from..=end).find(|&i| samples[i].brake <= brake_active)
}

fn release_duration_ms(
    samples: &[TelemetrySample],
    from: usize,
    release_idx: Option<usize>,
) -> Option<u64> {
    let release_idx = release_idx?;
    let start = samples.get(from)?.timestamp_ms;
    let end = samples.get(release_idx)?.timestamp_ms;
    Some(end.saturating_sub(start))
}

fn has_trail_brake(samples: &[TelemetrySample], from: usize, to: usize, brake_active: f32) -> bool {
    let end = to.min(samples.len().saturating_sub(1));
    if from >= end {
        return false;
    }
    // Trail: brake is still present after turn-in but decreases toward apex.
    let mut saw_brake_while_steering = false;
    let mut prev = samples[from].brake;
    let mut decreasing_steps = 0;
    for s in &samples[from..=end] {
        if s.brake > brake_active && s.steer_abs() > 0.12 {
            saw_brake_while_steering = true;
        }
        if s.brake < prev {
            decreasing_steps += 1;
        }
        prev = s.brake;
    }
    saw_brake_while_steering && decreasing_steps >= 2
}

fn is_overbrake_on_entry(
    samples: &[TelemetrySample],
    from: usize,
    to: usize,
    steer_turn_in: f32,
) -> bool {
    let end = to.min(samples.len().saturating_sub(1));
    samples[from..=end].iter().any(|s| {
        let high_brake = s.brake >= 0.75;
        let high_steer = s.steer_abs() >= (steer_turn_in + 0.20);
        let front_slip = s.wheel_slip[0].abs().max(s.wheel_slip[1].abs());
        high_brake && high_steer && front_slip > 1.5
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: u64, speed: f32, brake: f32, steer: f32, slip: f32) -> TelemetrySample {
        TelemetrySample {
            timestamp_ms: t,
            track_id: "spa".into(),
            completed_laps: 1,
            sector_index: 1,
            normalized_pos: t as f32 / 1000.0,
            world_pos: [0.0, 0.0, 0.0],
            speed_kmh: speed,
            gas: 0.0,
            brake,
            steer_angle: steer,
            wheel_slip: [slip, slip, 0.0, 0.0],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        }
    }

    fn corner(samples: Vec<TelemetrySample>) -> CornerTrace {
        let apex = samples
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.speed_kmh.partial_cmp(&b.1.speed_kmh).unwrap())
            .map(|(i, _)| i)
            .unwrap_or(0);
        CornerTrace {
            corner_index: 0,
            entry_norm_pos: samples.first().unwrap().normalized_pos,
            apex_norm_pos: samples[apex].normalized_pos,
            exit_norm_pos: samples.last().unwrap().normalized_pos,
            entry_world_pos: [0.0; 3],
            apex_world_pos: [0.0; 3],
            exit_world_pos: [0.0; 3],
            min_speed_kmh: samples[apex].speed_kmh,
            exit_speed_kmh: samples.last().unwrap().speed_kmh,
            straight_after_duration_ms: 0,
            max_steer_abs: 0.4,
            samples,
        }
    }

    #[test]
    fn early_release_without_trail_is_flagged() {
        let samples = vec![
            sample(0, 180.0, 0.90, 0.00, 0.2),
            sample(16, 170.0, 0.80, 0.05, 0.2),
            sample(32, 160.0, 0.00, 0.20, 0.2), // released at turn-in
            sample(48, 145.0, 0.00, 0.35, 0.2),
            sample(64, 135.0, 0.00, 0.40, 0.2),
            sample(80, 140.0, 0.00, 0.25, 0.2),
            sample(96, 150.0, 0.00, 0.10, 0.2),
        ];
        let events = TrailBrakeEvaluator::default().evaluate(&corner(samples));
        assert!(
            events
                .iter()
                .any(|e| e.rule_id == RuleId::EarlyReleaseNoTrail)
        );
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::EarlyReleaseNoTrail)
            .unwrap();
        assert_eq!(event.cue, crate::coach::types::EarconCue::BrakeError);
    }

    #[test]
    fn smooth_trail_brake_is_reported_as_clean() {
        let samples = vec![
            sample(0, 180.0, 0.90, 0.00, 0.2),
            sample(40, 165.0, 0.70, 0.10, 0.2),
            sample(80, 150.0, 0.50, 0.22, 0.2),
            sample(120, 135.0, 0.30, 0.35, 0.2),
            sample(160, 125.0, 0.15, 0.40, 0.2),
            sample(200, 130.0, 0.00, 0.30, 0.2),
            sample(240, 145.0, 0.00, 0.10, 0.2),
        ];
        let events = TrailBrakeEvaluator::default().evaluate(&corner(samples));
        assert!(events.iter().any(|e| e.rule_id == RuleId::CleanTrailBrake));
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::CleanTrailBrake)
            .unwrap();
        assert_eq!(event.cue, crate::coach::types::EarconCue::GoodTrailBraking);
        assert!(
            !events
                .iter()
                .any(|e| e.rule_id == RuleId::EarlyReleaseNoTrail)
        );
    }

    #[test]
    fn abrupt_release_is_flagged() {
        let samples = vec![
            sample(0, 180.0, 0.90, 0.00, 0.2),
            sample(16, 170.0, 0.85, 0.10, 0.2),
            sample(32, 160.0, 0.00, 0.25, 0.2), // abrupt
            sample(48, 145.0, 0.00, 0.35, 0.2),
            sample(64, 135.0, 0.00, 0.40, 0.2),
            sample(80, 145.0, 0.00, 0.20, 0.2),
        ];
        let events = TrailBrakeEvaluator::default().evaluate(&corner(samples));
        assert!(
            events
                .iter()
                .any(|e| e.rule_id == RuleId::AbruptBrakeRelease)
        );
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::AbruptBrakeRelease)
            .unwrap();
        assert_eq!(event.cue, crate::coach::types::EarconCue::BrakeError);
    }

    #[test]
    fn overbrake_on_entry_is_flagged_when_slip_is_high() {
        let samples = vec![
            sample(0, 180.0, 0.90, 0.00, 0.2),
            sample(16, 165.0, 0.90, 0.25, 2.5),
            sample(32, 145.0, 0.85, 0.45, 2.8),
            sample(48, 130.0, 0.40, 0.50, 1.8),
            sample(64, 125.0, 0.10, 0.35, 0.8),
            sample(80, 140.0, 0.00, 0.15, 0.4),
        ];
        let events = TrailBrakeEvaluator::default().evaluate(&corner(samples));
        assert!(events.iter().any(|e| e.rule_id == RuleId::OverBrakeOnEntry));
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::OverBrakeOnEntry)
            .unwrap();
        assert_eq!(event.cue, crate::coach::types::EarconCue::BrakeError);
    }
}
