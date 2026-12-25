//! Per-corner lap comparison: the debrief table model.
//!
//! [`build_comparison`] takes one session's laps plus the best-ever lap
//! for the track and returns one row per corner with one column per
//! session lap. Corners are matched across laps by apex position in the
//! world XZ plane; each cell shows the corner time and its signed delta
//! to the best-ever lap's corner time (positive = slower).

use simhub_coach::coach::types::{
    CoachingEvent, CornerTrace, DeliveryMode, RuleId, TelemetrySample,
};

/// Maximum apex distance in the XZ plane for two corners to be the same
/// corner, in metres.
pub const APEX_MATCH_TOLERANCE_M: f32 = 2.5;

/// One completed lap as the comparison consumes it.
///
/// The caller sets `is_in_out_lap` when the lap was driven in or out of
/// the pits; the coaching traces alone carry no surviving pit signal for
/// the lap as a whole, because pit samples are dropped before
/// segmentation.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionLap {
    /// The track this lap belongs to. Every lap passed to one
    /// [`build_comparison`] call must share it; grouping by track is
    /// the caller's job (stored archives are per-track).
    pub track_id: String,
    pub lap_number: u32,
    pub lap_time_ms: u64,
    pub is_valid: bool,
    pub is_in_out_lap: bool,
    pub corners: Vec<CornerTrace>,
    /// Coach events recorded during this lap (`CoachEngine::take_debrief`
    /// at the lap boundary); the debrief window lists the ones matching
    /// the selected corner.
    pub events: Vec<CoachingEvent>,
}

/// One session lap as a column of the comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct LapColumn {
    pub lap_number: u32,
    pub lap_time_ms: u64,
    pub is_valid: bool,
}

/// One lap's value in a corner row.
#[derive(Debug, Clone, PartialEq)]
pub struct CornerCell {
    /// The corner's own index within its lap.
    pub corner_index: usize,
    /// Last minus first sample timestamp of the corner, in milliseconds.
    pub corner_time_ms: u64,
    /// `corner_time_ms` minus the best-ever lap's corner time; `None`
    /// when the row has no best-ever corner to delta against.
    pub delta_ms: Option<i64>,
}

/// One corner across all laps.
#[derive(Debug, Clone, PartialEq)]
pub struct ComparisonRow {
    /// The best-ever lap's own corner index, when it has a corner here.
    pub best_corner_index: Option<usize>,
    /// The best-ever lap's corner time, when it has a corner here.
    pub best_corner_time_ms: Option<u64>,
    /// One cell per column in [`LapComparison::laps`]; `None` when that
    /// lap has no corner in this row.
    pub cells: Vec<Option<CornerCell>>,
}

/// The debrief table: lap columns crossed with corner rows.
#[derive(Debug, Clone, PartialEq)]
pub struct LapComparison {
    pub laps: Vec<LapColumn>,
    pub rows: Vec<ComparisonRow>,
    /// The baseline lap's track, or the first kept lap's when there is
    /// no baseline; `None` when the model has no laps at all.
    pub track_id: Option<String>,
    /// The lap whose corners the deltas are signed against.
    pub best_lap_number: Option<u32>,
    pub best_lap_time_ms: Option<u64>,
    /// Session laps dropped as in/out laps; they never become columns
    /// or the baseline.
    pub omitted_in_out_laps: usize,
}

/// Where the baseline corners come from.
enum Baseline<'a> {
    /// The supplied best-ever lap, kept apart from the session columns.
    External(&'a SessionLap),
    /// A session lap (index into the kept laps), also a column.
    Session(usize),
    None,
}

/// A lap contributing its corners to the matching, in scan order.
struct SourceLap<'a> {
    lap: &'a SessionLap,
    column: Option<usize>,
    is_baseline: bool,
}

/// The corner time of one trace: last minus first sample timestamp,
/// saturating at 0.
fn corner_time_ms(corner: &CornerTrace) -> u64 {
    match (corner.samples.first(), corner.samples.last()) {
        (Some(first), Some(last)) => last.timestamp_ms.saturating_sub(first.timestamp_ms),
        _ => 0,
    }
}

fn apex_distance_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    dx * dx + dz * dz
}

fn is_usable_best(lap: &SessionLap) -> bool {
    lap.is_valid && !lap.is_in_out_lap && !lap.corners.is_empty()
}

/// Build the per-corner comparison of a session against the best-ever lap.
///
/// `best_lap` is the stored best-ever lap for the track, when one
/// exists. An invalid, in/out or corner-less supplied best is ignored;
/// without a usable supplied best, the first valid session lap with at
/// least one corner becomes the baseline. With no usable baseline at
/// all, every delta is `None`.
///
/// All laps must share one `track_id`: the caller groups laps by track
/// (stored archives are per-track), and the model reports the baseline
/// lap's track. Matching itself consults only apex positions, so
/// behaviour for mixed-track input is unspecified. When the stored
/// best lap is also among the session laps, pass it as `best_lap`
/// anyway: its column then shows zero deltas against itself.
pub fn build_comparison(
    session_laps: &[SessionLap],
    best_lap: Option<&SessionLap>,
) -> LapComparison {
    let kept: Vec<&SessionLap> = session_laps
        .iter()
        .filter(|lap| !lap.is_in_out_lap)
        .collect();
    let omitted_in_out_laps = session_laps.len() - kept.len();

    let baseline = match best_lap {
        Some(best) if is_usable_best(best) => Baseline::External(best),
        _ => match kept
            .iter()
            .position(|lap| lap.is_valid && !lap.corners.is_empty())
        {
            Some(position) => Baseline::Session(position),
            None => Baseline::None,
        },
    };

    let (best_lap_number, best_lap_time_ms) = match &baseline {
        Baseline::External(best) => (Some(best.lap_number), Some(best.lap_time_ms)),
        Baseline::Session(position) => (
            Some(kept[*position].lap_number),
            Some(kept[*position].lap_time_ms),
        ),
        Baseline::None => (None, None),
    };
    let track_id = match &baseline {
        Baseline::External(best) => Some(best.track_id.clone()),
        Baseline::Session(position) => Some(kept[*position].track_id.clone()),
        Baseline::None => kept.first().map(|lap| lap.track_id.clone()),
    };

    // Scan order defines row order: baseline corners first (they name
    // the track's corners), then the session laps in input order.
    let mut sources: Vec<SourceLap<'_>> = Vec::new();
    let baseline_session = match &baseline {
        Baseline::External(best) => {
            sources.push(SourceLap {
                lap: best,
                column: None,
                is_baseline: true,
            });
            None
        }
        Baseline::Session(position) => {
            sources.push(SourceLap {
                lap: kept[*position],
                column: Some(*position),
                is_baseline: true,
            });
            Some(*position)
        }
        Baseline::None => None,
    };
    for (position, lap) in kept.iter().enumerate() {
        if Some(position) != baseline_session {
            sources.push(SourceLap {
                lap,
                column: Some(position),
                is_baseline: false,
            });
        }
    }

    // One node per corner instance, in scan order.
    struct Node {
        source: usize,
        corner_pos: usize,
    }
    let mut nodes: Vec<Node> = Vec::new();
    for (source, src) in sources.iter().enumerate() {
        for corner_pos in 0..src.lap.corners.len() {
            nodes.push(Node { source, corner_pos });
        }
    }
    let apex_of = |node: &Node| sources[node.source].lap.corners[node.corner_pos].apex_world_pos;

    // Symmetric matching: union every pair of apexes within tolerance,
    // so a row is a connected component regardless of lap order.
    let tolerance_sq = APEX_MATCH_TOLERANCE_M * APEX_MATCH_TOLERANCE_M;
    let mut parent: Vec<usize> = (0..nodes.len()).collect();
    fn find(parent: &mut [usize], mut node: usize) -> usize {
        while parent[node] != node {
            node = parent[node];
        }
        node
    }
    for a in 0..nodes.len() {
        for b in (a + 1)..nodes.len() {
            if apex_distance_sq(apex_of(&nodes[a]), apex_of(&nodes[b])) <= tolerance_sq {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent[rb] = ra;
                }
            }
        }
    }

    // Group node indices by component, components in first-appearance order.
    let mut components: Vec<Vec<usize>> = Vec::new();
    let mut component_of_root: Vec<(usize, usize)> = Vec::new();
    for node_idx in 0..nodes.len() {
        let root = find(&mut parent, node_idx);
        match component_of_root.iter().find(|(r, _)| *r == root) {
            Some((_, component)) => components[*component].push(node_idx),
            None => {
                component_of_root.push((root, components.len()));
                components.push(vec![node_idx]);
            }
        }
    }

    let rows = components
        .iter()
        .map(|component| {
            let best_node = component
                .iter()
                .copied()
                .find(|&node_idx| sources[nodes[node_idx].source].is_baseline);
            let reference_apex = match best_node {
                Some(node_idx) => apex_of(&nodes[node_idx]),
                // No baseline corner in this row: reference the component
                // centroid so the per-lap pick does not depend on the
                // order the laps were given in.
                None => {
                    let mut sum = [0.0f32; 3];
                    for &node_idx in component {
                        let apex = apex_of(&nodes[node_idx]);
                        sum[0] += apex[0];
                        sum[1] += apex[1];
                        sum[2] += apex[2];
                    }
                    let count = component.len() as f32;
                    [sum[0] / count, sum[1] / count, sum[2] / count]
                }
            };
            let (best_corner_index, best_corner_time_ms) = match best_node {
                Some(node_idx) => {
                    let node = &nodes[node_idx];
                    let corner = &sources[node.source].lap.corners[node.corner_pos];
                    (Some(corner.corner_index), Some(corner_time_ms(corner)))
                }
                None => (None, None),
            };
            let cells = (0..kept.len())
                .map(|column| {
                    let chosen = component
                        .iter()
                        .copied()
                        .filter(|&node_idx| sources[nodes[node_idx].source].column == Some(column))
                        .min_by(|&a, &b| {
                            apex_distance_sq(apex_of(&nodes[a]), reference_apex)
                                .partial_cmp(&apex_distance_sq(apex_of(&nodes[b]), reference_apex))
                                .unwrap_or(std::cmp::Ordering::Equal)
                                .then_with(|| a.cmp(&b))
                        });
                    chosen.map(|node_idx| {
                        let node = &nodes[node_idx];
                        let corner = &sources[node.source].lap.corners[node.corner_pos];
                        let time = corner_time_ms(corner);
                        CornerCell {
                            corner_index: corner.corner_index,
                            corner_time_ms: time,
                            delta_ms: best_corner_time_ms
                                .map(|best_time| time as i64 - best_time as i64),
                        }
                    })
                })
                .collect();

            ComparisonRow {
                best_corner_index,
                best_corner_time_ms,
                cells,
            }
        })
        .collect();

    LapComparison {
        track_id,
        laps: kept
            .iter()
            .map(|lap| LapColumn {
                lap_number: lap.lap_number,
                lap_time_ms: lap.lap_time_ms,
                is_valid: lap.is_valid,
            })
            .collect(),
        rows,
        best_lap_number,
        best_lap_time_ms,
        omitted_in_out_laps,
    }
}

/// Synthetic laps for the debrief window's demo mode.
#[derive(Debug, Clone, PartialEq)]
pub struct DemoLapHistory {
    pub session_laps: Vec<SessionLap>,
    pub best_lap: SessionLap,
}

fn demo_sample(
    timestamp_ms: u64,
    apex: [f32; 3],
    normalized_pos: f32,
    speed_kmh: f32,
    steer_angle: f32,
) -> TelemetrySample {
    TelemetrySample {
        timestamp_ms,
        track_id: "monza".to_string(),
        completed_laps: 0,
        sector_index: 0,
        normalized_pos,
        world_pos: apex,
        speed_kmh,
        gas: 0.5,
        brake: 0.0,
        steer_angle,
        wheel_slip: [0.0; 4],
        pitch: 0.0,
        is_in_pit: false,
        is_valid_lap: true,
        has_yellow_flag: false,
    }
}

/// A synthetic corner with a speed curve: nine samples from entry speed
/// down to `min_speed_kmh` at the middle (apex) sample and back up to the
/// exit speed, with timestamps spanning exactly `corner_time_ms` so the
/// corner time (last minus first) is unchanged.
fn demo_corner(
    corner_index: usize,
    apex: [f32; 3],
    start_ms: u64,
    corner_time_ms: u64,
    min_speed_kmh: f32,
) -> CornerTrace {
    let entry_norm_pos = 0.08 + corner_index as f32 * 0.22;
    let apex_norm_pos = entry_norm_pos + 0.06;
    let exit_norm_pos = entry_norm_pos + 0.12;
    let entry_speed = min_speed_kmh + 75.0;
    let exit_speed = min_speed_kmh + 40.0;
    let samples = (0..9)
        .map(|step| {
            let fraction = step as f32 / 8.0;
            let speed = if fraction <= 0.5 {
                entry_speed + (min_speed_kmh - entry_speed) * (fraction / 0.5)
            } else {
                min_speed_kmh + (exit_speed - min_speed_kmh) * ((fraction - 0.5) / 0.5)
            };
            let steer = if step == 0 {
                0.0
            } else if fraction <= 0.5 {
                0.4
            } else {
                0.25
            };
            demo_sample(
                start_ms + (fraction * corner_time_ms as f32) as u64,
                apex,
                entry_norm_pos + (exit_norm_pos - entry_norm_pos) * fraction,
                speed,
                steer,
            )
        })
        .collect();
    CornerTrace {
        corner_index,
        entry_norm_pos,
        apex_norm_pos,
        exit_norm_pos,
        entry_world_pos: apex,
        apex_world_pos: apex,
        exit_world_pos: apex,
        min_speed_kmh,
        exit_speed_kmh: exit_speed,
        straight_after_duration_ms: 0,
        max_steer_abs: 0.4,
        samples,
    }
}

/// Three track corners with fixed apexes, jittered per lap below.
const DEMO_APEXES: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [200.0, 0.0, 0.0]];
const DEMO_BEST_TIMES_MS: [u64; 3] = [9_820, 6_140, 7_400];
const DEMO_MIN_SPEEDS_KMH: [f32; 3] = [95.0, 125.0, 110.0];

fn demo_event(rule_id: RuleId, priority: u8, message: &str, metric_summary: &str) -> CoachingEvent {
    CoachingEvent {
        rule_id,
        corner_index: 0,
        delivery: DeliveryMode::LapDebrief,
        cue: rule_id.cue(),
        priority,
        spoken_text: message.to_string(),
        message: message.to_string(),
        metric_summary: metric_summary.to_string(),
    }
}

/// Synthetic session laps plus a separate best-ever lap, for `--demo`.
pub fn demo_lap_history() -> DemoLapHistory {
    fn lap(
        lap_number: u32,
        lap_time_ms: u64,
        is_valid: bool,
        is_in_out_lap: bool,
        jitter_m: f32,
        deltas_ms: [i64; 3],
        extra_unmatched_corner: bool,
    ) -> SessionLap {
        let mut corners: Vec<CornerTrace> = DEMO_APEXES
            .iter()
            .enumerate()
            .map(|(index, apex)| {
                let jittered = [apex[0] + jitter_m, apex[1], apex[2] - jitter_m];
                let time = (DEMO_BEST_TIMES_MS[index] as i64 + deltas_ms[index]).max(0) as u64;
                let min_speed =
                    (DEMO_MIN_SPEEDS_KMH[index] - deltas_ms[index] as f32 * 0.02).max(40.0);
                demo_corner(index, jittered, 60_000, time, min_speed)
            })
            .collect();
        if extra_unmatched_corner {
            corners.push(demo_corner(3, [500.0, 0.0, 0.0], 60_000, 9_000, 105.0));
        }
        SessionLap {
            track_id: "monza".to_string(),
            lap_number,
            lap_time_ms,
            is_valid,
            is_in_out_lap,
            corners,
            events: Vec::new(),
        }
    }

    let best_lap = SessionLap {
        track_id: "monza".to_string(),
        lap_number: 9,
        lap_time_ms: 92_814,
        is_valid: true,
        is_in_out_lap: false,
        corners: DEMO_APEXES
            .iter()
            .enumerate()
            .map(|(index, apex)| {
                demo_corner(
                    index,
                    *apex,
                    60_000,
                    DEMO_BEST_TIMES_MS[index],
                    DEMO_MIN_SPEEDS_KMH[index],
                )
            })
            .collect(),
        events: Vec::new(),
    };

    let mut session_laps = vec![
        lap(4, 93_021, true, false, 1.0, [130, 90, 120], false),
        lap(5, 93_310, true, false, -0.5, [60, -30, 50], false),
        lap(6, 94_102, false, false, 0.0, [390, 300, 210], false),
        lap(7, 93_120, true, false, 1.5, [90, 40, 80], true),
        lap(8, 98_500, true, true, 0.0, [2_000, 2_000, 2_000], false),
    ];
    // Lap 5 has no detected third corner, so its cell in that row is empty.
    session_laps[1].corners.pop();
    // Lap 7 (the last valid lap, the debrief's default selection) carries
    // the coach events the detail panel lists for its first corner.
    session_laps[3].events = vec![
        demo_event(
            RuleId::OverBrakeOnEntry,
            80,
            "Brake released before apex",
            "brake released before apex, +0.9 m",
        ),
        demo_event(
            RuleId::LateApexEffective,
            60,
            "Late apex gained exit speed",
            "exit +3 km/h",
        ),
        demo_event(
            RuleId::PostApexThrottleLift,
            70,
            "Throttle lifted after apex",
            "throttle < 40% after apex",
        ),
    ];

    DemoLapHistory {
        session_laps,
        best_lap,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        APEX_MATCH_TOLERANCE_M, CornerCell, DEMO_BEST_TIMES_MS, SessionLap, build_comparison,
        corner_time_ms, demo_lap_history,
    };
    use simhub_coach::coach::types::{CornerTrace, TelemetrySample};

    fn sample(timestamp_ms: u64, x: f32, z: f32) -> TelemetrySample {
        TelemetrySample {
            timestamp_ms,
            track_id: "monza".to_string(),
            completed_laps: 0,
            sector_index: 0,
            normalized_pos: 0.0,
            world_pos: [x, 0.0, z],
            speed_kmh: 100.0,
            gas: 0.5,
            brake: 0.0,
            steer_angle: 0.2,
            wheel_slip: [0.0; 4],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        }
    }

    fn corner(corner_index: usize, apex_x: f32, apex_z: f32, corner_time_ms: u64) -> CornerTrace {
        corner_at(corner_index, [apex_x, 0.0, apex_z], corner_time_ms)
    }

    fn corner_at(corner_index: usize, apex: [f32; 3], corner_time_ms: u64) -> CornerTrace {
        CornerTrace {
            corner_index,
            entry_norm_pos: 0.0,
            apex_norm_pos: 0.0,
            exit_norm_pos: 0.0,
            entry_world_pos: apex,
            apex_world_pos: apex,
            exit_world_pos: apex,
            min_speed_kmh: 90.0,
            exit_speed_kmh: 120.0,
            straight_after_duration_ms: 0,
            max_steer_abs: 0.4,
            samples: vec![
                sample(60_000, apex[0], apex[2]),
                sample(60_000 + corner_time_ms, apex[0], apex[2]),
            ],
        }
    }

    fn lap(
        lap_number: u32,
        lap_time_ms: u64,
        is_valid: bool,
        is_in_out_lap: bool,
        corners: Vec<CornerTrace>,
    ) -> SessionLap {
        SessionLap {
            track_id: "monza".to_string(),
            lap_number,
            lap_time_ms,
            is_valid,
            is_in_out_lap,
            corners,
            events: Vec::new(),
        }
    }

    #[test]
    fn each_matched_corner_is_a_row_with_one_column_per_session_lap() {
        let session = vec![
            lap(
                1,
                90_000,
                true,
                false,
                vec![corner(0, 0.0, 0.0, 10_000), corner(1, 100.0, 0.0, 5_000)],
            ),
            lap(
                2,
                91_000,
                true,
                false,
                vec![corner(0, 1.0, 0.0, 10_200), corner(1, 101.0, 0.0, 4_900)],
            ),
        ];

        let comparison = build_comparison(&session, None);

        assert_eq!(comparison.laps.len(), 2);
        assert_eq!(comparison.laps[0].lap_time_ms, 90_000);
        assert_eq!(comparison.laps[1].lap_time_ms, 91_000);
        assert!(comparison.laps[0].is_valid);
        assert!(comparison.laps[1].is_valid);
        assert_eq!(comparison.track_id.as_deref(), Some("monza"));
        assert_eq!(comparison.best_lap_number, Some(1));
        assert_eq!(comparison.best_lap_time_ms, Some(90_000));
        assert_eq!(comparison.rows.len(), 2);
        assert_eq!(comparison.rows[0].best_corner_index, Some(0));
        assert_eq!(comparison.rows[1].best_corner_index, Some(1));
        assert_eq!(comparison.rows[0].best_corner_time_ms, Some(10_000));
        assert_eq!(comparison.rows[1].best_corner_time_ms, Some(5_000));
        assert_eq!(comparison.rows[0].cells.len(), comparison.laps.len());
        assert_eq!(
            comparison.rows[0].cells[1],
            Some(CornerCell {
                corner_index: 0,
                corner_time_ms: 10_200,
                delta_ms: Some(200),
            })
        );
        assert_eq!(
            comparison.rows[1].cells[1].as_ref().unwrap().delta_ms,
            Some(-100)
        );
        assert_eq!(
            comparison.rows[0].cells[0].as_ref().unwrap().delta_ms,
            Some(0)
        );
    }

    #[test]
    fn an_invalid_lap_is_a_marked_column_and_never_the_baseline() {
        let session = vec![
            lap(1, 80_000, false, false, vec![corner(0, 0.0, 0.0, 9_000)]),
            lap(2, 90_000, true, false, vec![corner(0, 0.0, 0.0, 10_000)]),
        ];

        let comparison = build_comparison(&session, None);

        assert_eq!(comparison.laps[0].is_valid, false);
        assert_eq!(comparison.best_lap_number, Some(2));
        assert_eq!(
            comparison.rows[0].cells[0].as_ref().unwrap().delta_ms,
            Some(-1_000)
        );
    }

    #[test]
    fn an_in_out_lap_is_absent_and_counted() {
        let session = vec![
            lap(1, 80_000, true, true, vec![corner(0, 0.0, 0.0, 9_000)]),
            lap(2, 90_000, true, false, vec![corner(0, 0.0, 0.0, 10_000)]),
            lap(3, 91_000, true, false, vec![corner(0, 0.0, 0.0, 10_500)]),
        ];

        let comparison = build_comparison(&session, None);

        assert_eq!(comparison.omitted_in_out_laps, 1);
        assert_eq!(
            comparison
                .laps
                .iter()
                .map(|l| l.lap_number)
                .collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(comparison.best_lap_number, Some(2));
    }

    #[test]
    fn apexes_within_2_5_metres_share_a_row_and_a_far_corner_gets_its_own_row_without_a_delta() {
        let best = lap(9, 92_000, true, false, vec![corner(0, 0.0, 0.0, 10_000)]);
        let session = vec![lap(
            1,
            93_000,
            true,
            false,
            vec![corner(0, 2.5, 0.0, 11_000), corner(1, 100.0, 0.0, 2_000)],
        )];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.rows.len(), 2);
        assert_eq!(comparison.best_lap_time_ms, Some(92_000));
        assert_eq!(comparison.rows[0].best_corner_index, Some(0));
        assert_eq!(comparison.rows[0].best_corner_time_ms, Some(10_000));
        assert_eq!(
            comparison.rows[0].cells[0].as_ref().unwrap().delta_ms,
            Some(1_000)
        );
        assert_eq!(comparison.rows[1].best_corner_index, None);
        assert_eq!(comparison.rows[1].best_corner_time_ms, None);
        let unmatched = comparison.rows[1].cells[0].as_ref().unwrap();
        assert_eq!(unmatched.corner_time_ms, 2_000);
        assert_eq!(unmatched.delta_ms, None);
    }

    #[test]
    fn matching_is_symmetric_when_the_lap_order_is_reversed() {
        let best = lap(9, 92_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]);
        let near = lap(1, 90_000, true, false, vec![corner(0, 1.0, 0.0, 1_100)]);
        let farther = lap(2, 91_000, true, false, vec![corner(0, 2.0, 0.0, 1_200)]);

        let forward = build_comparison(&[near.clone(), farther.clone()], Some(&best));
        let reversed = build_comparison(&[farther, near], Some(&best));

        assert_eq!(forward.rows.len(), 1);
        assert_eq!(reversed.rows.len(), 1);
        assert_eq!(forward.rows[0].best_corner_time_ms, Some(1_000));
        assert_eq!(reversed.rows[0].best_corner_time_ms, Some(1_000));
        let forward_times: Vec<u64> = forward.rows[0]
            .cells
            .iter()
            .filter_map(|c| c.as_ref().map(|cell| cell.corner_time_ms))
            .collect();
        let reversed_times: Vec<u64> = reversed.rows[0]
            .cells
            .iter()
            .filter_map(|c| c.as_ref().map(|cell| cell.corner_time_ms))
            .collect();
        assert_eq!(forward_times, vec![1_100, 1_200]);
        assert_eq!(reversed_times, vec![1_200, 1_100]);
        // Deltas follow their lap, not their position.
        assert_eq!(
            forward.rows[0].cells[0].as_ref().unwrap().delta_ms,
            Some(100)
        );
        assert_eq!(
            reversed.rows[0].cells[1].as_ref().unwrap().delta_ms,
            Some(100)
        );

        // A chain A-B-C (A and C more than 2.5 m apart) is one row in
        // every lap order, bridge lap last included, and each lap's
        // time follows its lap.
        let chain = vec![
            lap(1, 90_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]),
            lap(2, 91_000, true, false, vec![corner(0, 2.0, 0.0, 1_100)]),
            lap(3, 92_000, true, false, vec![corner(0, 4.0, 0.0, 1_200)]),
        ];
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let permuted: Vec<SessionLap> = order.iter().map(|&i| chain[i].clone()).collect();
            let built = build_comparison(&permuted, None);
            assert_eq!(built.rows.len(), 1, "order {order:?}");
            assert_eq!(built.rows[0].cells.len(), 3);
            for (column, lap_column) in built.laps.iter().enumerate() {
                let expected_ms = 1_000 + 100 * (lap_column.lap_number as u64 - 1);
                assert_eq!(
                    built.rows[0].cells[column].as_ref().unwrap().corner_time_ms,
                    expected_ms,
                    "order {order:?}, lap {}",
                    lap_column.lap_number
                );
            }
        }
    }

    #[test]
    fn the_first_valid_lap_becomes_the_baseline_when_no_best_is_stored() {
        let session = vec![
            lap(1, 85_000, false, false, vec![corner(0, 0.0, 0.0, 8_000)]),
            lap(2, 90_000, true, false, vec![corner(0, 0.0, 0.0, 10_000)]),
            lap(3, 91_000, true, false, vec![corner(0, 0.0, 0.0, 10_300)]),
        ];

        let comparison = build_comparison(&session, None);

        assert_eq!(comparison.best_lap_number, Some(2));
        assert_eq!(comparison.best_lap_time_ms, Some(90_000));
        assert_eq!(
            comparison.rows[0].cells[2].as_ref().unwrap().delta_ms,
            Some(300)
        );
    }

    #[test]
    fn a_lap_with_zero_corners_contributes_no_deltas() {
        let best = lap(9, 92_000, true, false, vec![corner(0, 0.0, 0.0, 10_000)]);
        let session = vec![
            lap(1, 93_000, true, false, vec![]),
            lap(2, 94_000, true, false, vec![corner(0, 0.0, 0.0, 10_400)]),
        ];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.laps.len(), 2);
        assert_eq!(comparison.rows[0].cells[0], None);
        assert_eq!(
            comparison.rows[0].cells[1].as_ref().unwrap().delta_ms,
            Some(400)
        );

        // Without a stored best, a zero-corner first valid lap does not
        // block the next valid lap from becoming the baseline.
        let no_stored = build_comparison(&session, None);
        assert_eq!(no_stored.best_lap_number, Some(2));
        assert_eq!(
            no_stored.rows[0].cells[1].as_ref().unwrap().delta_ms,
            Some(0)
        );

        // A supplied best with zero corners is ignored the same way.
        let empty_best = lap(9, 92_000, true, false, vec![]);
        let ignored = build_comparison(&session, Some(&empty_best));
        assert_eq!(ignored.best_lap_number, Some(2));
        assert_eq!(ignored.rows[0].cells[1].as_ref().unwrap().delta_ms, Some(0));
    }

    #[test]
    fn an_invalid_supplied_best_is_ignored() {
        let best = lap(9, 80_000, false, false, vec![corner(0, 0.0, 0.0, 8_000)]);
        let session = vec![
            lap(1, 90_000, true, false, vec![corner(0, 0.0, 0.0, 10_000)]),
            lap(2, 91_000, true, false, vec![corner(0, 1.0, 0.0, 10_100)]),
        ];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.best_lap_number, Some(1));
        assert_eq!(comparison.rows[0].best_corner_time_ms, Some(10_000));
    }

    #[test]
    fn an_in_out_supplied_best_is_ignored() {
        let best = lap(9, 80_000, true, true, vec![corner(0, 0.0, 0.0, 8_000)]);
        let session = vec![lap(
            1,
            90_000,
            true,
            false,
            vec![corner(0, 0.0, 0.0, 10_000)],
        )];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.best_lap_number, Some(1));
        assert_eq!(comparison.rows[0].best_corner_time_ms, Some(10_000));
    }

    #[test]
    fn a_lap_with_two_corners_in_one_row_contributes_the_corner_nearest_the_baseline() {
        let best = lap(9, 92_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]);
        let session = vec![lap(
            1,
            93_000,
            true,
            false,
            vec![corner(3, 2.4, 0.0, 1_500), corner(5, 0.5, 0.0, 1_100)],
        )];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.rows.len(), 1);
        let cell = comparison.rows[0].cells[0].clone().unwrap();
        assert_eq!(cell.corner_index, 5);
        assert_eq!(cell.corner_time_ms, 1_100);
        assert_eq!(cell.delta_ms, Some(100));
    }

    #[test]
    fn no_valid_lap_means_no_baseline_and_no_deltas() {
        let session = vec![lap(
            1,
            90_000,
            false,
            false,
            vec![corner(0, 0.0, 0.0, 10_000)],
        )];

        let comparison = build_comparison(&session, None);

        assert_eq!(comparison.best_lap_number, None);
        assert_eq!(comparison.rows.len(), 1);
        assert_eq!(comparison.rows[0].best_corner_time_ms, None);
        assert_eq!(comparison.rows[0].cells[0].as_ref().unwrap().delta_ms, None);
    }

    #[test]
    fn corner_time_is_the_last_minus_the_first_sample_timestamp() {
        assert_eq!(corner_time_ms(&corner(0, 0.0, 0.0, 250)), 250);

        let mut single = corner(0, 0.0, 0.0, 250);
        single.samples.truncate(1);
        assert_eq!(corner_time_ms(&single), 0);

        let mut empty = corner(0, 0.0, 0.0, 250);
        empty.samples.clear();
        assert_eq!(corner_time_ms(&empty), 0);

        // Three samples: first to last, later samples included.
        let mut three = corner(0, 0.0, 0.0, 250);
        three.samples.push(sample(61_500, 0.0, 0.0));
        assert_eq!(corner_time_ms(&three), 1_500);

        // Decreasing timestamps saturate at 0 instead of wrapping.
        let mut backwards = corner(0, 0.0, 0.0, 250);
        backwards.samples[1].timestamp_ms = 59_000;
        assert_eq!(corner_time_ms(&backwards), 0);
    }

    #[test]
    fn apex_matching_uses_the_xz_plane_at_a_literal_2_5_metres() {
        assert_eq!(APEX_MATCH_TOLERANCE_M, 2.5);
        let best = lap(
            9,
            92_000,
            true,
            false,
            vec![corner_at(0, [0.0, 0.0, 0.0], 1_000)],
        );
        let shares_the_best_row = |apex: [f32; 3]| {
            let session = vec![lap(1, 93_000, true, false, vec![corner_at(0, apex, 1_100)])];
            let comparison = build_comparison(&session, Some(&best));
            comparison.rows.len() == 1 && comparison.rows[0].best_corner_time_ms.is_some()
        };

        assert!(shares_the_best_row([2.5, 0.0, 0.0]), "exactly 2.5 m on x");
        assert!(!shares_the_best_row([2.6, 0.0, 0.0]), "just beyond on x");
        assert!(
            shares_the_best_row([0.0, 0.0, 2.0]),
            "z-only within tolerance"
        );
        assert!(
            shares_the_best_row([0.0, 0.0, -2.5]),
            "boundary on negative z"
        );
        assert!(
            !shares_the_best_row([2.0, 0.0, 2.0]),
            "diagonal 2.83 m is Euclidean, not per-axis"
        );
        assert!(
            shares_the_best_row([1.5, 0.0, 1.5]),
            "diagonal within tolerance"
        );
        assert!(shares_the_best_row([0.0, 50.0, 0.0]), "y is ignored");
    }

    #[test]
    fn baseline_corners_come_first_in_row_order() {
        let best = lap(
            9,
            92_000,
            true,
            false,
            vec![corner(0, 0.0, 0.0, 1_000), corner(1, 100.0, 0.0, 2_000)],
        );
        let session = vec![lap(
            1,
            93_000,
            true,
            false,
            vec![corner(7, 500.0, 0.0, 3_000), corner(0, 1.0, 0.0, 1_100)],
        )];

        let comparison = build_comparison(&session, Some(&best));

        let best_indices: Vec<Option<usize>> = comparison
            .rows
            .iter()
            .map(|row| row.best_corner_index)
            .collect();
        assert_eq!(best_indices, vec![Some(0), Some(1), None]);
        assert_eq!(
            comparison.rows[0].cells[0].as_ref().unwrap().delta_ms,
            Some(100)
        );
        assert_eq!(comparison.rows[1].cells[0], None);
        assert_eq!(
            comparison.rows[2].cells[0].as_ref().unwrap().corner_time_ms,
            3_000
        );
    }

    #[test]
    fn unmatched_row_corner_choice_does_not_depend_on_lap_order() {
        let best = lap(9, 92_000, true, false, vec![corner(0, 100.0, 0.0, 1_000)]);
        let laps = vec![
            lap(1, 90_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]),
            lap(
                2,
                91_000,
                true,
                false,
                vec![corner(0, 2.0, 0.0, 1_100), corner(1, 4.4, 0.0, 1_200)],
            ),
            lap(3, 92_000, true, false, vec![corner(0, 6.8, 0.0, 1_300)]),
        ];

        for order in [[0, 1, 2], [2, 1, 0]] {
            let permuted: Vec<SessionLap> = order.iter().map(|&i| laps[i].clone()).collect();
            let built = build_comparison(&permuted, Some(&best));
            assert_eq!(built.rows.len(), 2, "order {order:?}");
            let lap_two_column = built
                .laps
                .iter()
                .position(|column| column.lap_number == 2)
                .unwrap();
            let cell = built.rows[1].cells[lap_two_column].as_ref().unwrap();
            assert_eq!(cell.corner_index, 1, "order {order:?}");
            assert_eq!(cell.corner_time_ms, 1_200, "order {order:?}");
            assert_eq!(cell.delta_ms, None, "order {order:?}");
        }
    }

    #[test]
    fn two_corners_equidistant_from_the_baseline_keep_the_earlier_one() {
        let best = lap(9, 92_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]);
        let session = vec![lap(
            1,
            93_000,
            true,
            false,
            vec![corner(2, 1.0, 0.0, 1_100), corner(4, -1.0, 0.0, 1_200)],
        )];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.rows.len(), 1);
        let cell = comparison.rows[0].cells[0].as_ref().unwrap();
        assert_eq!(cell.corner_index, 2);
        assert_eq!(cell.corner_time_ms, 1_100);
        assert_eq!(cell.delta_ms, Some(100));
    }

    #[test]
    fn empty_and_degenerate_sessions_build_an_empty_or_baseline_free_model() {
        let empty = build_comparison(&[], None);
        assert_eq!(empty.track_id, None);
        assert!(empty.laps.is_empty());
        assert!(empty.rows.is_empty());
        assert_eq!(empty.best_lap_number, None);
        assert_eq!(empty.best_lap_time_ms, None);
        assert_eq!(empty.omitted_in_out_laps, 0);

        // With a supplied best, its corners still become rows.
        let best = lap(9, 92_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]);
        let with_best = build_comparison(&[], Some(&best));
        assert_eq!(with_best.rows.len(), 1);
        assert_eq!(with_best.rows[0].best_corner_time_ms, Some(1_000));
        assert!(with_best.rows[0].cells.is_empty());

        // Only in/out laps: nothing is modelled, whatever their apexes.
        let only_in_out = vec![
            lap(1, 90_000, true, true, vec![corner(0, 500.0, 0.0, 1_000)]),
            lap(2, 91_000, true, true, vec![corner(0, 600.0, 0.0, 1_100)]),
        ];
        let omitted = build_comparison(&only_in_out, None);
        assert!(omitted.laps.is_empty());
        assert!(omitted.rows.is_empty());
        assert_eq!(omitted.omitted_in_out_laps, 2);
        assert_eq!(omitted.best_lap_number, None);

        // Valid laps without corners keep their columns, with no rows.
        let cornerless = vec![
            lap(1, 90_000, true, false, vec![]),
            lap(2, 91_000, true, false, vec![]),
        ];
        let cornerless = build_comparison(&cornerless, None);
        assert_eq!(cornerless.laps.len(), 2);
        assert!(cornerless.rows.is_empty());
        assert_eq!(cornerless.best_lap_number, None);

        // A lap missing one of several matched corners is empty only
        // in that row.
        let partial = vec![
            lap(
                1,
                90_000,
                true,
                false,
                vec![corner(0, 0.0, 0.0, 1_000), corner(1, 100.0, 0.0, 2_000)],
            ),
            lap(2, 91_000, true, false, vec![corner(0, 0.0, 0.0, 1_100)]),
        ];
        let partial = build_comparison(&partial, Some(&best));
        assert_eq!(partial.rows.len(), 2);
        assert!(partial.rows[0].cells[1].is_some());
        assert_eq!(partial.rows[1].cells[1], None);
    }

    #[test]
    fn fallback_baseline_corners_come_first_in_row_order() {
        let session = vec![
            lap(1, 85_000, false, false, vec![corner(0, 500.0, 0.0, 3_000)]),
            lap(2, 90_000, true, false, vec![corner(0, 0.0, 0.0, 1_000)]),
            lap(
                3,
                91_000,
                true,
                false,
                vec![corner(0, 1.0, 0.0, 1_100), corner(1, 600.0, 0.0, 4_000)],
            ),
        ];

        let comparison = build_comparison(&session, None);

        assert_eq!(comparison.best_lap_number, Some(2));
        let best_indices: Vec<Option<usize>> = comparison
            .rows
            .iter()
            .map(|row| row.best_corner_index)
            .collect();
        assert_eq!(best_indices, vec![Some(0), None, None]);
        assert_eq!(comparison.rows[0].cells[0], None);
        assert_eq!(
            comparison.rows[0].cells[2].as_ref().unwrap().delta_ms,
            Some(100)
        );
        assert_eq!(
            comparison.rows[1].cells[0].as_ref().unwrap().corner_time_ms,
            3_000
        );
        assert_eq!(
            comparison.rows[2].cells[2].as_ref().unwrap().corner_time_ms,
            4_000
        );
    }

    #[test]
    fn best_corner_index_is_the_corners_own_index_not_its_position_in_the_lap() {
        let best = lap(9, 92_000, true, false, vec![corner(7, 0.0, 0.0, 1_000)]);
        let session = vec![lap(
            1,
            93_000,
            true,
            false,
            vec![corner(3, 1.0, 0.0, 1_100)],
        )];

        let comparison = build_comparison(&session, Some(&best));

        assert_eq!(comparison.rows[0].best_corner_index, Some(7));
        assert_eq!(
            comparison.rows[0].cells[0].as_ref().unwrap().corner_index,
            3
        );
    }

    #[test]
    fn demo_lap_history_builds_a_comparison_with_an_omitted_in_out_lap() {
        let history = demo_lap_history();

        let comparison = build_comparison(&history.session_laps, Some(&history.best_lap));

        assert_eq!(comparison.omitted_in_out_laps, 1);
        assert_eq!(comparison.laps.len(), 4);
        assert_eq!(
            comparison
                .laps
                .iter()
                .map(|l| l.lap_number)
                .collect::<Vec<_>>(),
            vec![4, 5, 6, 7]
        );
        assert_eq!(
            comparison.laps[2].is_valid, false,
            "lap 6 is the invalid one"
        );
        assert_eq!(comparison.best_lap_number, Some(9));
        assert_eq!(comparison.best_lap_time_ms, Some(92_814));
        assert_eq!(
            comparison
                .laps
                .iter()
                .map(|l| l.lap_time_ms)
                .collect::<Vec<_>>(),
            vec![93_021, 93_310, 94_102, 93_120]
        );
        assert_eq!(
            comparison.rows.len(),
            4,
            "three matched corners plus the unmatched one"
        );
        assert_eq!(comparison.rows[1].best_corner_index, Some(1));
        assert_eq!(comparison.rows[1].best_corner_time_ms, Some(6_140));
        assert_eq!(comparison.rows[2].best_corner_index, Some(2));
        assert_eq!(comparison.rows[2].best_corner_time_ms, Some(7_400));
        assert_eq!(
            comparison.rows[2].cells[1], None,
            "lap 5 has no detected third corner"
        );
        assert_eq!(comparison.rows[3].best_corner_index, None);
        assert_eq!(comparison.rows[3].best_corner_time_ms, None);
        assert_eq!(comparison.rows[0].best_corner_index, Some(0));
        assert_eq!(comparison.rows[0].cells.len(), comparison.laps.len());
        assert_eq!(
            comparison.rows[0].cells[0].as_ref().unwrap().delta_ms,
            Some(130)
        );
        assert_eq!(
            comparison.rows[1].cells[1].as_ref().unwrap().delta_ms,
            Some(-30)
        );
        assert_eq!(
            comparison.rows[3].cells[3].as_ref().unwrap().corner_time_ms,
            9_000
        );
        assert_eq!(comparison.rows[3].cells[3].as_ref().unwrap().delta_ms, None);
    }

    #[test]
    fn demo_corners_have_a_speed_curve_with_the_minimum_at_the_apex_sample() {
        let history = demo_lap_history();
        let mut laps = history.session_laps.clone();
        laps.push(history.best_lap.clone());
        for lap in &laps {
            for corner in &lap.corners {
                assert!(
                    corner.samples.len() >= 5,
                    "lap {} corner {}",
                    lap.lap_number,
                    corner.corner_index
                );
                let apex = corner
                    .samples
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.speed_kmh.total_cmp(&b.1.speed_kmh))
                    .unwrap();
                assert!(apex.0 > 0 && apex.0 < corner.samples.len() - 1);
                assert_eq!(corner.min_speed_kmh, apex.1.speed_kmh);
                assert_eq!(
                    corner.exit_speed_kmh,
                    corner.samples.last().unwrap().speed_kmh
                );
                assert!(corner.entry_norm_pos < corner.apex_norm_pos);
                assert!(corner.apex_norm_pos < corner.exit_norm_pos);
            }
        }
        // The best lap's curves span exactly the best corner times.
        for (index, corner) in history.best_lap.corners.iter().enumerate() {
            assert_eq!(corner_time_ms(corner), DEMO_BEST_TIMES_MS[index]);
        }
    }

    #[test]
    fn demo_lap_7_carries_coach_events_for_its_first_corner() {
        use simhub_coach::coach::types::RuleId;

        let history = demo_lap_history();
        let lap7 = history
            .session_laps
            .iter()
            .find(|lap| lap.lap_number == 7)
            .unwrap();

        assert_eq!(lap7.events.len(), 3);
        assert!(lap7.events.iter().all(|event| event.corner_index == 0));
        assert_eq!(lap7.events[0].rule_id, RuleId::OverBrakeOnEntry);
        assert_eq!(lap7.events[1].rule_id, RuleId::LateApexEffective);
        assert_eq!(lap7.events[2].rule_id, RuleId::PostApexThrottleLift);
    }
}
