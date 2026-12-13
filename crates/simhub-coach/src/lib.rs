//! ACC trail-braking and racing-line coaching engine.
//!
//! This crate is independent of the UI and of the shared-memory reader.
//! It consumes normalized telemetry samples, detects corners, evaluates rules,
//! and emits structured coaching events. Audio playback is behind a backend
//! trait so callers can run muted or use a real sink.

pub mod coach;

pub use coach::engine::CoachEngine;
