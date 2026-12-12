use simhub_coach::coach::types::TelemetrySample;
use simhub_model::telemetry::AccTelemetry;

/// Maps ACC telemetry into the normalized coaching sample.
///
/// `timestamp_ms` is supplied by the caller (monotonic feed clock).
pub fn to_coach_sample(source: &AccTelemetry, timestamp_ms: u64) -> TelemetrySample {
    TelemetrySample {
        timestamp_ms,
        track_id: source.track_id.clone(),
        completed_laps: source.current_lap.max(0) as u32,
        sector_index: source.sector_index.clamp(0, u8::MAX as i32) as u8,
        normalized_pos: source.normalized_pos.clamp(0.0, 1.0),
        world_pos: source.world_pos,
        speed_kmh: source.speed_kmh,
        gas: source.gas.clamp(0.0, 1.0),
        brake: source.brake.clamp(0.0, 1.0),
        steer_angle: source.steer_angle,
        wheel_slip: source.wheel_slip,
        pitch: source.pitch,
        is_in_pit: source.is_in_pit,
        is_valid_lap: source.is_valid_lap,
        has_yellow_flag: source.has_yellow_flag,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_acc_telemetry_to_coach_sample() {
        let source = AccTelemetry {
            gas: 0.4,
            brake: 1.2,
            steer_angle: -0.3,
            speed_kmh: 123.0,
            current_lap: 4,
            sector_index: 2,
            normalized_pos: 1.4,
            world_pos: [1.0, 2.0, 3.0],
            wheel_slip: [0.1, 0.2, 0.3, 0.4],
            pitch: 0.05,
            is_in_pit: true,
            is_valid_lap: false,
            has_yellow_flag: true,
            track_id: "monza".into(),
            ..Default::default()
        };

        let sample = to_coach_sample(&source, 4242);
        assert_eq!(sample.timestamp_ms, 4242);
        assert_eq!(sample.track_id, "monza");
        assert_eq!(sample.completed_laps, 4);
        assert_eq!(sample.sector_index, 2);
        assert_eq!(sample.normalized_pos, 1.0);
        assert_eq!(sample.brake, 1.0);
        assert_eq!(sample.world_pos, [1.0, 2.0, 3.0]);
        assert_eq!(sample.wheel_slip, [0.1, 0.2, 0.3, 0.4]);
        assert!(sample.is_in_pit);
        assert!(!sample.is_valid_lap);
        assert!(sample.has_yellow_flag);
    }
}
