/// Normalized telemetry sample consumed by the coaching engine.
///
/// This is intentionally independent from simulator-specific shared memory
/// layouts. Callers map their source telemetry into this shape.
#[derive(Debug, Clone, PartialEq)]
pub struct TelemetrySample {
    pub timestamp_ms: u64,
    pub track_id: String,
    pub completed_laps: u32,
    pub sector_index: u8,
    /// 0.0 ..= 1.0 along the track.
    pub normalized_pos: f32,
    /// [x, y, z] in meters (x and z are the horizontal plane).
    pub world_pos: [f32; 3],
    pub speed_kmh: f32,
    /// 0.0 ..= 1.0
    pub gas: f32,
    /// 0.0 ..= 1.0
    pub brake: f32,
    /// Normalized or radians, depending on source; consumers use absolute magnitude.
    pub steer_angle: f32,
    /// [FL, FR, RL, RR]
    pub wheel_slip: [f32; 4],
    pub pitch: f32,
    pub is_in_pit: bool,
    pub is_valid_lap: bool,
    pub has_yellow_flag: bool,
}

impl TelemetrySample {
    pub fn steer_abs(&self) -> f32 {
        self.steer_angle.abs()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CornerTrace {
    pub corner_index: usize,
    pub entry_norm_pos: f32,
    pub apex_norm_pos: f32,
    pub exit_norm_pos: f32,
    pub entry_world_pos: [f32; 3],
    pub apex_world_pos: [f32; 3],
    pub exit_world_pos: [f32; 3],
    pub min_speed_kmh: f32,
    pub exit_speed_kmh: f32,
    pub straight_after_duration_ms: u64,
    pub max_steer_abs: f32,
    pub samples: Vec<TelemetrySample>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleId {
    // Trail braking
    EarlyReleaseNoTrail,
    AbruptBrakeRelease,
    OverBrakeOnEntry,
    CleanTrailBrake,
    // Racing line & apex
    EntryTooNarrow,
    EarlyApex,
    LateApexSuboptimal,
    LateApexEffective,
    PostApexThrottleLift,
    UnusedExitWidth,
}

impl RuleId {
    pub fn is_positive(self) -> bool {
        matches!(self, Self::CleanTrailBrake | Self::LateApexEffective)
    }

    /// The short earcon cue for this rule: valence (good vs error) crossed
    /// with category (trail braking vs racing line).
    pub fn cue(self) -> EarconCue {
        match self {
            Self::CleanTrailBrake => EarconCue::GoodTrailBraking,
            Self::EarlyReleaseNoTrail | Self::AbruptBrakeRelease | Self::OverBrakeOnEntry => {
                EarconCue::BrakeError
            }
            Self::LateApexEffective => EarconCue::GoodLine,
            Self::EntryTooNarrow
            | Self::EarlyApex
            | Self::LateApexSuboptimal
            | Self::PostApexThrottleLift
            | Self::UnusedExitWidth => EarconCue::LineError,
        }
    }
}

/// Short earcon played for a coaching event instead of spoken text while
/// driving: good vs error crossed with trail braking vs racing line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EarconCue {
    GoodTrailBraking,
    BrakeError,
    GoodLine,
    LineError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryMode {
    /// Short direct audio cue (e.g. just after corner exit).
    LiveCue,
    /// Bundled for spoken summary after lap/stint.
    LapDebrief,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoachMode {
    LiveAndDebrief,
    DebriefOnly,
    Muted,
}

impl CoachMode {
    pub fn allows_live(self) -> bool {
        matches!(self, Self::LiveAndDebrief)
    }

    pub fn allows_debrief(self) -> bool {
        matches!(self, Self::LiveAndDebrief | Self::DebriefOnly)
    }

    pub fn is_muted(self) -> bool {
        matches!(self, Self::Muted)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoachingEvent {
    pub rule_id: RuleId,
    pub corner_index: usize,
    pub delivery: DeliveryMode,
    /// Short earcon for this rule; `spoken_text`/`message` stay for log/UI.
    pub cue: EarconCue,
    /// Higher = more important when triggers collide.
    pub priority: u8,
    /// Short and rhythmic for audio/TTS (max ~1-2s for LiveCue).
    pub spoken_text: String,
    /// Full text for log/UI.
    pub message: String,
    /// Short factual backing (e.g. "release in 75ms", "apex -1.6m").
    pub metric_summary: String,
}

#[cfg(test)]
mod tests {
    use super::{EarconCue, RuleId};

    #[test]
    fn every_live_rule_maps_to_its_earcon_cue() {
        // Trail braking: clean is good, every fault is a brake error.
        assert_eq!(RuleId::CleanTrailBrake.cue(), EarconCue::GoodTrailBraking);
        assert_eq!(RuleId::EarlyReleaseNoTrail.cue(), EarconCue::BrakeError);
        assert_eq!(RuleId::AbruptBrakeRelease.cue(), EarconCue::BrakeError);
        assert_eq!(RuleId::OverBrakeOnEntry.cue(), EarconCue::BrakeError);
        // Racing line: effective late apex is good, every fault is a line error.
        assert_eq!(RuleId::LateApexEffective.cue(), EarconCue::GoodLine);
        assert_eq!(RuleId::EntryTooNarrow.cue(), EarconCue::LineError);
        assert_eq!(RuleId::EarlyApex.cue(), EarconCue::LineError);
        assert_eq!(RuleId::LateApexSuboptimal.cue(), EarconCue::LineError);
        assert_eq!(RuleId::PostApexThrottleLift.cue(), EarconCue::LineError);
        assert_eq!(RuleId::UnusedExitWidth.cue(), EarconCue::LineError);
    }
}
