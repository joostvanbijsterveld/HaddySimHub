//! Per-corner comparison of completed laps against the best-ever lap.
//!
//! The debrief model built here is pure logic over the coaching engine's
//! corner traces: corners are matched across laps by apex position, and
//! each session lap becomes a column showing its corner times and signed
//! deltas to the best-ever lap.
//!
//! Durable storage of lap records is a separate concern that lands in
//! this crate later; its records convert to [`simhub_coach`] corner
//! traces, which is the input shape this crate consumes.

pub mod comparison;

pub use comparison::{
    APEX_MATCH_TOLERANCE_M, ComparisonRow, CornerCell, DemoLapHistory, LapColumn, LapComparison,
    SessionLap, build_comparison, demo_lap_history,
};
