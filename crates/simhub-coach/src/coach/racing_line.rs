use crate::coach::types::{CoachingEvent, CornerTrace, DeliveryMode, RuleId};
use std::collections::HashMap;

/// A stable reference for a corner on a specific track.
#[derive(Debug, Clone, PartialEq)]
pub struct CornerReference {
    pub corner_index: usize,
    pub entry_world_pos: [f32; 3],
    pub apex_world_pos: [f32; 3],
    pub exit_world_pos: [f32; 3],
    pub entry_speed_kmh: f32,
    pub min_speed_kmh: f32,
    pub exit_speed_kmh: f32,
}

/// Reference lap for one track (identified by `track_id` at the engine layer).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReferenceLap {
    pub corners: Vec<CornerReference>,
}

impl ReferenceLap {
    pub fn from_corners(corners: &[CornerTrace]) -> Self {
        let refs = corners
            .iter()
            .map(|c| CornerReference {
                corner_index: c.corner_index,
                entry_world_pos: c.entry_world_pos,
                apex_world_pos: c.apex_world_pos,
                exit_world_pos: c.exit_world_pos,
                entry_speed_kmh: c
                    .samples
                    .first()
                    .map(|s| s.speed_kmh)
                    .unwrap_or(c.min_speed_kmh),
                min_speed_kmh: c.min_speed_kmh,
                exit_speed_kmh: c.exit_speed_kmh,
            })
            .collect();
        Self { corners: refs }
    }
}

/// Stores best-known reference laps per track.
#[derive(Debug, Default)]
pub struct ReferenceStore {
    laps: HashMap<String, ReferenceLap>,
}

impl ReferenceStore {
    pub fn get(&self, track_id: &str) -> Option<&ReferenceLap> {
        self.laps.get(track_id)
    }

    pub fn insert(&mut self, track_id: impl Into<String>, lap: ReferenceLap) {
        self.laps.insert(track_id.into(), lap);
    }

    /// Updates the reference when the lap is faster (higher exit/min speed sum heuristic).
    pub fn update_if_better(&mut self, track_id: &str, corners: &[CornerTrace]) {
        let candidate = ReferenceLap::from_corners(corners);
        let candidate_score = score(&candidate);
        match self.laps.get(track_id) {
            Some(existing) if score(existing) >= candidate_score => {}
            _ => {
                self.laps.insert(track_id.to_string(), candidate);
            }
        }
    }
}

fn score(lap: &ReferenceLap) -> f32 {
    lap.corners
        .iter()
        .map(|c| c.exit_speed_kmh + c.min_speed_kmh * 0.5)
        .sum()
}

/// Compares a corner trace against a reference corner and emits line/apex events.
#[derive(Debug, Clone)]
pub struct RacingLineEvaluator {
    /// Minimum distance (meters) to consider "off reference".
    pub pos_tolerance_m: f32,
    /// Exit speed loss considered meaningful.
    pub exit_speed_tolerance_kmh: f32,
}

impl Default for RacingLineEvaluator {
    fn default() -> Self {
        Self {
            pos_tolerance_m: 1.5,
            exit_speed_tolerance_kmh: 3.0,
        }
    }
}

impl RacingLineEvaluator {
    pub fn evaluate(
        &self,
        corner: &CornerTrace,
        reference: &CornerReference,
    ) -> Vec<CoachingEvent> {
        let mut events = Vec::new();

        let entry_dx = lateral_distance_xz(corner.entry_world_pos, reference.entry_world_pos);
        let apex_dx = signed_lateral_delta_xz(corner.apex_world_pos, reference.apex_world_pos);
        let exit_dx = lateral_distance_xz(corner.exit_world_pos, reference.exit_world_pos);
        let apex_dist = lateral_distance_xz(corner.apex_world_pos, reference.apex_world_pos);

        if entry_dx > self.pos_tolerance_m {
            events.push(CoachingEvent {
                rule_id: RuleId::EntryTooNarrow,
                corner_index: corner.corner_index,
                delivery: DeliveryMode::LapDebrief,
                cue: RuleId::EntryTooNarrow.cue(),
                priority: 55,
                spoken_text: "Gebruik meer breedte bij ingang".into(),
                message: format!(
                    "Bocht {}: entry was {:.1}m van de referentielijn.",
                    corner.corner_index + 1,
                    entry_dx
                ),
                metric_summary: format!("entry {:+.1}m", entry_dx),
            });
        }

        if apex_dist > self.pos_tolerance_m {
            let (rule, spoken, msg) = if apex_dx < 0.0 {
                (
                    RuleId::EarlyApex,
                    "Apex te vroeg",
                    "apex lag te vroeg ten opzichte van referentie",
                )
            } else {
                let improved_exit = corner.exit_speed_kmh + self.exit_speed_tolerance_kmh
                    >= reference.exit_speed_kmh;
                if improved_exit {
                    (
                        RuleId::LateApexEffective,
                        "Late apex werkte",
                        "late apex gaf een betere exit",
                    )
                } else {
                    (
                        RuleId::LateApexSuboptimal,
                        "Apex te laat",
                        "late apex kostte exit-snelheid",
                    )
                }
            };
            events.push(CoachingEvent {
                rule_id: rule,
                corner_index: corner.corner_index,
                delivery: DeliveryMode::LapDebrief,
                cue: rule.cue(),
                priority: if matches!(rule, RuleId::EarlyApex) {
                    65
                } else {
                    50
                },
                spoken_text: spoken.into(),
                message: format!("Bocht {}: {}.", corner.corner_index + 1, msg),
                metric_summary: format!(
                    "apex {:+.1}m, exit {:.0} km/h",
                    apex_dx, corner.exit_speed_kmh
                ),
            });
        }

        if corner.exit_speed_kmh + self.exit_speed_tolerance_kmh < reference.exit_speed_kmh {
            let likely_throttle_lift = corner
                .samples
                .iter()
                .rev()
                .take(10)
                .any(|s| s.gas < 0.40 && s.speed_kmh > corner.min_speed_kmh + 5.0);
            let rule = if likely_throttle_lift {
                RuleId::PostApexThrottleLift
            } else {
                RuleId::UnusedExitWidth
            };
            let (spoken, message) = if likely_throttle_lift {
                (
                    "Blijf op gas na apex",
                    "gas werd na de apex te vroeg losgelaten",
                )
            } else {
                (
                    "Gebruik volledige uitgang",
                    "uitgangsbreedte werd niet volledig benut",
                )
            };
            events.push(CoachingEvent {
                rule_id: rule,
                corner_index: corner.corner_index,
                delivery: DeliveryMode::LiveCue,
                cue: rule.cue(),
                priority: 70,
                spoken_text: spoken.into(),
                message: format!("Bocht {}: {}.", corner.corner_index + 1, message),
                metric_summary: format!(
                    "exit {:.0} km/h (ref {:.0}), exit-afstand {:.1}m",
                    corner.exit_speed_kmh, reference.exit_speed_kmh, exit_dx
                ),
            });
        }

        events
    }
}

fn lateral_distance_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    (dx * dx + dz * dz).sqrt()
}

/// Signed delta in XZ plane projected on X for simple heuristic use.
/// Positive means "later/wider" in this simplified model; callers treat sign
/// relative to their reference convention.
fn signed_lateral_delta_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    // Preserve sign but report magnitude in XZ; bias by dominant axis.
    let mag = (dx * dx + dz * dz).sqrt();
    if dx.abs() >= dz.abs() {
        mag.copysign(dx)
    } else {
        mag.copysign(dz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::types::TelemetrySample;

    fn sample(t: u64, x: f32, z: f32, speed: f32, gas: f32) -> TelemetrySample {
        TelemetrySample {
            timestamp_ms: t,
            track_id: "monza".into(),
            completed_laps: 1,
            sector_index: 1,
            normalized_pos: t as f32 / 1000.0,
            world_pos: [x, 0.0, z],
            speed_kmh: speed,
            gas,
            brake: 0.0,
            steer_angle: 0.2,
            wheel_slip: [0.0; 4],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        }
    }

    fn trace(entry: [f32; 3], apex: [f32; 3], exit: [f32; 3], exit_speed: f32) -> CornerTrace {
        CornerTrace {
            corner_index: 0,
            entry_norm_pos: 0.10,
            apex_norm_pos: 0.12,
            exit_norm_pos: 0.15,
            entry_world_pos: entry,
            apex_world_pos: apex,
            exit_world_pos: exit,
            min_speed_kmh: 90.0,
            exit_speed_kmh: exit_speed,
            straight_after_duration_ms: 300,
            max_steer_abs: 0.4,
            samples: vec![
                sample(0, entry[0], entry[2], 150.0, 0.1),
                sample(100, apex[0], apex[2], 90.0, 0.2),
                sample(200, exit[0], exit[2], exit_speed, 0.2),
            ],
        }
    }

    fn reference() -> CornerReference {
        CornerReference {
            corner_index: 0,
            entry_world_pos: [0.0, 0.0, 0.0],
            apex_world_pos: [10.0, 0.0, 2.0],
            exit_world_pos: [20.0, 0.0, 0.0],
            entry_speed_kmh: 150.0,
            min_speed_kmh: 95.0,
            exit_speed_kmh: 160.0,
        }
    }

    #[test]
    fn early_apex_is_detected() {
        let corner = trace([0.0, 0.0, 0.0], [7.0, 0.0, 2.0], [20.0, 0.0, 0.0], 150.0);
        let events = RacingLineEvaluator::default().evaluate(&corner, &reference());
        assert!(events.iter().any(|e| e.rule_id == RuleId::EarlyApex));
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::EarlyApex)
            .unwrap();
        assert_eq!(event.cue, crate::coach::types::EarconCue::LineError);
    }

    #[test]
    fn effective_late_apex_carries_good_line_cue() {
        // Late apex with an exit speed at the reference level: the
        // LateApexEffective branch, whose cue is the good-line earcon.
        let corner = trace([0.0, 0.0, 0.0], [13.0, 0.0, 2.0], [20.0, 0.0, 0.0], 160.0);
        let events = RacingLineEvaluator::default().evaluate(&corner, &reference());
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::LateApexEffective)
            .expect("late apex at reference exit speed is effective");
        assert_eq!(event.cue, crate::coach::types::EarconCue::GoodLine);
    }

    #[test]
    fn late_apex_is_detected() {
        let corner = trace([0.0, 0.0, 0.0], [13.0, 0.0, 2.0], [20.0, 0.0, 0.0], 150.0);
        let events = RacingLineEvaluator::default().evaluate(&corner, &reference());
        assert!(events.iter().any(|e| matches!(
            e.rule_id,
            RuleId::LateApexSuboptimal | RuleId::LateApexEffective
        )));
    }

    #[test]
    fn low_exit_speed_flags_throttle_or_exit_width_issue() {
        let corner = trace([0.0, 0.0, 0.0], [10.0, 0.0, 2.0], [18.0, 0.0, 0.0], 145.0);
        let events = RacingLineEvaluator::default().evaluate(&corner, &reference());
        assert!(events.iter().any(|e| matches!(
            e.rule_id,
            RuleId::PostApexThrottleLift | RuleId::UnusedExitWidth
        )));
        let event = events
            .iter()
            .find(|e| {
                matches!(
                    e.rule_id,
                    RuleId::PostApexThrottleLift | RuleId::UnusedExitWidth
                )
            })
            .unwrap();
        assert_eq!(event.cue, crate::coach::types::EarconCue::LineError);
    }

    #[test]
    fn narrow_entry_carries_line_error_cue() {
        let corner = trace([5.0, 0.0, 0.0], [10.0, 0.0, 2.0], [20.0, 0.0, 0.0], 160.0);
        let events = RacingLineEvaluator::default().evaluate(&corner, &reference());
        let event = events
            .iter()
            .find(|e| e.rule_id == RuleId::EntryTooNarrow)
            .expect("entry 5m off reference is too narrow");
        assert_eq!(event.cue, crate::coach::types::EarconCue::LineError);
    }

    #[test]
    fn reference_store_keeps_better_lap() {
        let mut store = ReferenceStore::default();
        let slow = vec![trace(
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 2.0],
            [20.0, 0.0, 0.0],
            140.0,
        )];
        let fast = vec![trace(
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 2.0],
            [20.0, 0.0, 0.0],
            165.0,
        )];
        store.update_if_better("monza", &slow);
        store.update_if_better("monza", &fast);
        let lap = store.get("monza").unwrap();
        assert_eq!(lap.corners[0].exit_speed_kmh, 165.0);
    }
}
