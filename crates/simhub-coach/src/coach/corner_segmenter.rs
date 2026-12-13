use crate::coach::types::{CornerTrace, TelemetrySample};

/// Segments a stream of telemetry samples into corner traces.
///
/// Detection is heuristic and based on steering magnitude + speed drop.
/// It does not require a circuit map.
#[derive(Debug, Clone)]
pub struct CornerSegmenter {
    steer_on: f32,
    steer_off: f32,
    min_corner_samples: usize,
    min_straight_samples: usize,
    pre_roll: usize,
    state: SegmentState,
    current: Vec<TelemetrySample>,
    /// Recent straight samples kept so braking before turn-in is included.
    history: Vec<TelemetrySample>,
    straight_count: usize,
    corners_seen: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SegmentState {
    Straight,
    Corner,
}

impl Default for CornerSegmenter {
    fn default() -> Self {
        Self::new()
    }
}

impl CornerSegmenter {
    pub fn new() -> Self {
        Self {
            steer_on: 0.18,
            steer_off: 0.10,
            min_corner_samples: 8,
            min_straight_samples: 10,
            pre_roll: 20,
            state: SegmentState::Straight,
            current: Vec::new(),
            history: Vec::new(),
            straight_count: 0,
            corners_seen: 0,
        }
    }

    pub fn with_thresholds(mut self, steer_on: f32, steer_off: f32) -> Self {
        self.steer_on = steer_on;
        self.steer_off = steer_off;
        self
    }

    pub fn reset(&mut self) {
        self.state = SegmentState::Straight;
        self.current.clear();
        self.history.clear();
        self.straight_count = 0;
        self.corners_seen = 0;
    }

    /// Feeds one sample and returns a completed corner trace when a corner ends.
    pub fn push(&mut self, sample: TelemetrySample) -> Option<CornerTrace> {
        let steer = sample.steer_abs();
        match self.state {
            SegmentState::Straight => {
                if steer >= self.steer_on && sample.speed_kmh > 10.0 {
                    self.state = SegmentState::Corner;
                    self.current.clear();
                    self.current.extend(self.history.iter().cloned());
                    self.current.push(sample);
                    self.straight_count = 0;
                } else {
                    self.history.push(sample);
                    if self.history.len() > self.pre_roll {
                        let drop = self.history.len() - self.pre_roll;
                        self.history.drain(0..drop);
                    }
                }
                None
            }
            SegmentState::Corner => {
                self.current.push(sample.clone());
                if steer <= self.steer_off {
                    self.straight_count += 1;
                } else {
                    self.straight_count = 0;
                }

                let steer_samples = self
                    .current
                    .iter()
                    .filter(|s| s.steer_abs() >= self.steer_off)
                    .count();
                let long_enough = self.current.len() >= self.min_corner_samples;
                let sustained_steer = steer_samples >= self.min_corner_samples / 2;
                let corner_done = self.straight_count >= self.min_straight_samples;
                if long_enough && corner_done {
                    let trace = if sustained_steer {
                        self.finish_corner()
                    } else {
                        None
                    };
                    self.state = SegmentState::Straight;
                    self.current.clear();
                    self.history.clear();
                    self.straight_count = 0;
                    return trace;
                }
                None
            }
        }
    }

    /// Flushes the current corner, if any. Useful at lap end.
    pub fn flush(&mut self) -> Option<CornerTrace> {
        if self.state != SegmentState::Corner || self.current.len() < self.min_corner_samples {
            self.current.clear();
            self.state = SegmentState::Straight;
            return None;
        }
        let trace = self.finish_corner();
        self.state = SegmentState::Straight;
        self.current.clear();
        self.straight_count = 0;
        trace
    }

    fn finish_corner(&mut self) -> Option<CornerTrace> {
        if self.current.is_empty() {
            return None;
        }
        let apex_idx = self
            .current
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.speed_kmh.total_cmp(&b.1.speed_kmh))
            .map(|(i, _)| i)
            .unwrap_or(0);
        let entry = self.current.first().cloned()?;
        let apex = self.current.get(apex_idx).cloned()?;
        let exit = self.current.last().cloned()?;
        let min_speed_kmh = apex.speed_kmh;
        let exit_speed_kmh = exit.speed_kmh;
        let max_steer_abs = self
            .current
            .iter()
            .map(|s| s.steer_abs())
            .fold(0.0_f32, f32::max);
        let straight_after_duration_ms = (self.straight_count as u64).saturating_mul(16);
        // Stable id across laps: quantize entry position along track.
        let corner_index = ((entry.normalized_pos.rem_euclid(1.0)) * 200.0).round() as usize;

        let trace = CornerTrace {
            corner_index,
            entry_norm_pos: entry.normalized_pos,
            apex_norm_pos: apex.normalized_pos,
            exit_norm_pos: exit.normalized_pos,
            entry_world_pos: entry.world_pos,
            apex_world_pos: apex.world_pos,
            exit_world_pos: exit.world_pos,
            min_speed_kmh,
            exit_speed_kmh,
            straight_after_duration_ms,
            max_steer_abs,
            samples: self.current.clone(),
        };
        self.corners_seen += 1;
        Some(trace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: u64, pos: f32, speed: f32, brake: f32, steer: f32) -> TelemetrySample {
        TelemetrySample {
            timestamp_ms: t,
            track_id: "monza".into(),
            completed_laps: 1,
            sector_index: 1,
            normalized_pos: pos,
            world_pos: [pos * 100.0, 0.0, 0.0],
            speed_kmh: speed,
            gas: 0.0,
            brake,
            steer_angle: steer,
            wheel_slip: [0.0; 4],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        }
    }

    #[test]
    fn a_corner_is_detected_when_steering_and_speed_form_a_v_shape() {
        let mut seg = CornerSegmenter::new();
        let mut traces = Vec::new();

        // Straight
        for i in 0..15 {
            traces.extend(seg.push(sample(i * 16, i as f32 * 0.01, 180.0, 0.0, 0.0)));
        }
        // Braking/turn-in
        for i in 0..12 {
            traces.extend(seg.push(sample(
                300 + i * 16,
                0.15 + i as f32 * 0.01,
                160.0 - i as f32 * 6.0,
                0.8 - i as f32 * 0.05,
                0.35,
            )));
        }
        // Exit/straighten
        for i in 0..15 {
            traces.extend(seg.push(sample(
                600 + i * 16,
                0.27 + i as f32 * 0.01,
                110.0 + i as f32 * 5.0,
                0.0,
                0.02,
            )));
        }

        assert_eq!(traces.len(), 1);
        let c = &traces[0];
        assert_eq!(c.corner_index, 0);
        assert!(c.min_speed_kmh < c.exit_speed_kmh);
        assert!(c.max_steer_abs >= 0.3);
        assert!(c.apex_norm_pos > c.entry_norm_pos);
        assert!(c.exit_norm_pos > c.apex_norm_pos);
    }

    #[test]
    fn short_steering_noise_does_not_create_a_corner() {
        let mut seg = CornerSegmenter::new();
        let mut traces = Vec::new();
        for i in 0..30 {
            let steer = if (10..13).contains(&i) { 0.3 } else { 0.0 };
            traces.extend(seg.push(sample(i * 16, i as f32 * 0.01, 200.0, 0.0, steer)));
        }
        assert!(traces.is_empty());
    }
}
