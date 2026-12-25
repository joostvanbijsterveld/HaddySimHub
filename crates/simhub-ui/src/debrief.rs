//! The ACC lap debrief window: a second, manually opened window over the
//! per-corner comparison model from `simhub-laplog`.
//!
//! This module owns the pure view-model (paging, selection, formatting,
//! trace paths, detail cards, coach-event filtering) plus the window
//! wiring. Everything here is a function of a [`DebriefData`] bundle, so
//! the live ACC feed can supply the same bundle later; until then the app
//! passes the synthetic demo history (or nothing, for the empty state).

use crate::{DebriefCard, DebriefCell, DebriefColumn, DebriefEvent, DebriefRow, DebriefWindow};
use simhub_coach::coach::types::CornerTrace;
use simhub_laplog::{LapComparison, SessionLap};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use std::cell::RefCell;
use std::error::Error;
use std::fmt::Write as _;
use std::rc::Rc;

/// Lap columns shown per page; the BEST column is pinned outside the page.
pub const PAGE_COLUMNS: usize = 5;

/// Everything the debrief window renders, resolved once by the caller.
///
/// Invariant the caller must uphold: lap numbers are unique across the
/// session laps — every lookup keys on `lap_number`. The stored best
/// lap may duplicate a session lap's number when it is that same lap
/// (the case `build_comparison` documents); the external copy then
/// resolves the baseline trace.
#[derive(Debug, Clone, PartialEq)]
pub struct DebriefData {
    comparison: LapComparison,
    /// The kept session laps (in/out laps already removed), carrying
    /// traces/events.
    laps: Vec<SessionLap>,
    /// The stored best-ever lap, when the caller supplied one apart from
    /// the session laps; the baseline trace resolves by lap number.
    best_lap: Option<SessionLap>,
}

impl DebriefData {
    pub fn comparison(&self) -> &LapComparison {
        &self.comparison
    }

    pub fn laps(&self) -> &[SessionLap] {
        &self.laps
    }

    pub fn best_lap(&self) -> Option<&SessionLap> {
        self.best_lap.as_ref()
    }
}

impl DebriefData {
    /// Builds the bundle from raw session laps and an optional best-ever
    /// lap: the comparison and the in/out filter are derived here, once,
    /// so no caller can assemble an inconsistent triple.
    pub fn from_session(session_laps: Vec<SessionLap>, best_lap: Option<SessionLap>) -> Self {
        let comparison = simhub_laplog::build_comparison(&session_laps, best_lap.as_ref());
        let laps = session_laps
            .into_iter()
            .filter(|lap| !lap.is_in_out_lap)
            .collect();
        Self {
            comparison,
            laps,
            best_lap,
        }
    }
}

/// Paging and selection state, pure over [`DebriefData`].
#[derive(Debug, Clone, PartialEq)]
pub struct DebriefState {
    data: Option<DebriefData>,
    page: usize,
    selected_lap: Option<u32>,
    selected_row: usize,
}

impl DebriefState {
    pub fn new(data: DebriefData) -> Self {
        let selected_lap = data
            .comparison
            .laps
            .iter()
            .filter(|lap| lap.is_valid)
            .last()
            .or_else(|| data.comparison.laps.last())
            .map(|lap| lap.lap_number);
        let selected_column = selected_lap.and_then(|lap_number| {
            data.comparison
                .laps
                .iter()
                .position(|lap| lap.lap_number == lap_number)
        });
        let selected_row = selected_column
            .and_then(|column| {
                data.comparison
                    .rows
                    .iter()
                    .position(|row| row.cells.get(column).is_some_and(|cell| cell.is_some()))
            })
            .unwrap_or(0);
        // The first page must contain the default selection.
        let page = selected_column.map_or(0, |column| column / PAGE_COLUMNS);
        Self {
            data: Some(data),
            page,
            selected_lap,
            selected_row,
        }
    }

    pub fn empty() -> Self {
        Self {
            data: None,
            page: 0,
            selected_lap: None,
            selected_row: 0,
        }
    }

    pub fn has_data(&self) -> bool {
        self.data
            .as_ref()
            .is_some_and(|data| !data.comparison.laps.is_empty())
    }

    pub fn page(&self) -> usize {
        self.page
    }

    pub fn selected_lap(&self) -> Option<u32> {
        self.selected_lap
    }

    pub fn selected_row(&self) -> usize {
        self.selected_row
    }

    fn lap_count(&self) -> usize {
        self.data
            .as_ref()
            .map_or(0, |data| data.comparison.laps.len())
    }

    pub fn page_count(&self) -> usize {
        let count = self.lap_count();
        if count == 0 {
            0
        } else {
            count.div_ceil(PAGE_COLUMNS)
        }
    }

    /// The `[start, end)` lap-column range of the current page.
    pub fn visible_laps(&self) -> (usize, usize) {
        let start = self.page * PAGE_COLUMNS;
        (start, (start + PAGE_COLUMNS).min(self.lap_count()))
    }

    pub fn page_next(&mut self) {
        let count = self.page_count();
        if count > 0 {
            self.page = (self.page + 1).min(count - 1);
        }
    }

    pub fn page_prev(&mut self) {
        self.page = self.page.saturating_sub(1);
    }

    pub fn select(&mut self, row: usize, lap_number: u32) {
        let Some(data) = &self.data else { return };
        let Some(column) = data
            .comparison
            .laps
            .iter()
            .position(|lap| lap.lap_number == lap_number)
        else {
            return;
        };
        if data.comparison.rows.is_empty() {
            return;
        }
        self.selected_lap = Some(lap_number);
        self.selected_row = row.min(data.comparison.rows.len() - 1);
        // Keep the selected column on the visible page.
        self.page = column / PAGE_COLUMNS;
    }

    fn selected_column(&self) -> Option<usize> {
        let data = self.data.as_ref()?;
        let lap = self.selected_lap?;
        data.comparison
            .laps
            .iter()
            .position(|column| column.lap_number == lap)
    }

    fn session_lap(&self, lap_number: u32) -> Option<&SessionLap> {
        self.data
            .as_ref()
            .and_then(|data| data.laps.iter().find(|lap| lap.lap_number == lap_number))
    }

    fn baseline_lap(&self) -> Option<&SessionLap> {
        let data = self.data.as_ref()?;
        let best_number = data.comparison.best_lap_number?;
        data.best_lap
            .as_ref()
            .filter(|lap| lap.lap_number == best_number)
            .or_else(|| data.laps.iter().find(|lap| lap.lap_number == best_number))
    }

    fn selected_cell(&self) -> Option<(&SessionLap, Option<&simhub_laplog::CornerCell>)> {
        let data = self.data.as_ref()?;
        let lap_number = self.selected_lap?;
        let lap = self.session_lap(lap_number)?;
        let column = self.selected_column()?;
        let cell = data
            .comparison
            .rows
            .get(self.selected_row)
            .and_then(|row| row.cells.get(column).and_then(|cell| cell.as_ref()));
        Some((lap, cell))
    }

    fn selected_corner(&self) -> Option<&CornerTrace> {
        let (lap, cell) = self.selected_cell()?;
        let cell = cell?;
        lap.corners
            .iter()
            .find(|corner| corner.corner_index == cell.corner_index)
    }

    fn best_corner(&self) -> Option<&CornerTrace> {
        let data = self.data.as_ref()?;
        let row = data.comparison.rows.get(self.selected_row)?;
        let index = row.best_corner_index?;
        let baseline = self.baseline_lap()?;
        baseline
            .corners
            .iter()
            .find(|corner| corner.corner_index == index)
    }
}

impl Default for DebriefState {
    fn default() -> Self {
        Self::empty()
    }
}

/// The manually opened debrief window and its placement timer. Lives on
/// the UI thread like the dashboard window.
pub struct DebriefUi {
    window: DebriefWindow,
    _placement: Option<slint::Timer>,
    state: Rc<RefCell<DebriefState>>,
}

impl DebriefUi {
    pub fn new() -> Result<Self, Box<dyn Error>> {
        let window = DebriefWindow::new()?;
        let placement = crate::remember_placement(&window, crate::window_state::debrief_path());
        let state = Rc::new(RefCell::new(DebriefState::empty()));

        let weak = window.as_weak();
        let callback_state = Rc::clone(&state);
        window.on_toggle_debrief(move || toggle_with(&weak, &callback_state));

        let weak = window.as_weak();
        let callback_state = Rc::clone(&state);
        window.on_page_prev(move || {
            if let Some(window) = weak.upgrade() {
                callback_state.borrow_mut().page_prev();
                apply(&window, &callback_state.borrow());
            }
        });

        let weak = window.as_weak();
        let callback_state = Rc::clone(&state);
        window.on_page_next(move || {
            if let Some(window) = weak.upgrade() {
                callback_state.borrow_mut().page_next();
                apply(&window, &callback_state.borrow());
            }
        });

        let weak = window.as_weak();
        let callback_state = Rc::clone(&state);
        window.on_cell_selected(move |row, lap_number| {
            if let Some(window) = weak.upgrade() {
                callback_state
                    .borrow_mut()
                    .select(row as usize, lap_number as u32);
                apply(&window, &callback_state.borrow());
            }
        });

        apply(&window, &state.borrow());
        Ok(Self {
            window,
            _placement: placement,
            state,
        })
    }

    pub fn set_data(&self, data: DebriefData) {
        *self.state.borrow_mut() = DebriefState::new(data);
        apply(&self.window, &self.state.borrow());
    }

    /// Handles for the dashboard window's `D` callback, which cannot own
    /// this `DebriefUi` directly.
    pub fn toggle_handle(&self) -> (Weak<DebriefWindow>, Rc<RefCell<DebriefState>>) {
        (self.window.as_weak(), Rc::clone(&self.state))
    }
}

/// Hides the debrief window if it is shown.
pub fn hide_with(weak: &Weak<DebriefWindow>) {
    if let Some(window) = weak.upgrade() {
        if window.window().is_visible() {
            log::info!("Closing the debrief window");
            if let Err(error) = window.hide() {
                log::warn!("Could not hide the debrief window: {error}");
            }
        }
    }
}

/// Shows the debrief window if hidden (re-applying the current model),
/// hides it if shown.
pub fn toggle_with(weak: &Weak<DebriefWindow>, state: &Rc<RefCell<DebriefState>>) {
    if let Some(window) = weak.upgrade() {
        if window.window().is_visible() {
            log::info!("Closing the debrief window");
            if let Err(error) = window.hide() {
                log::warn!("Could not hide the debrief window: {error}");
            }
        } else {
            log::info!("Opening the debrief window");
            apply(&window, &state.borrow());
            if let Err(error) = window.show() {
                log::warn!("Could not show the debrief window: {error}");
            }
            // A size set while hidden is not honoured on show, so apply
            // the display size the layout is drawn for afterwards.
            if !window.window().is_maximized()
                && window.window().size().width != crate::DISPLAY_WIDTH
            {
                window.window().set_size(slint::PhysicalSize::new(
                    crate::DISPLAY_WIDTH,
                    crate::DISPLAY_HEIGHT,
                ));
            }
        }
    }
}

/// Writes the whole model into the window's properties.
pub fn apply(window: &DebriefWindow, state: &DebriefState) {
    let data = state.data.as_ref();
    window.set_has_data(state.has_data());
    window.set_subtitle_text(
        data.map_or_else(String::new, |data| {
            let track = data
                .comparison
                .track_id
                .as_deref()
                .unwrap_or_default()
                .to_uppercase();
            let stored = data.comparison.laps.len() + data.comparison.omitted_in_out_laps;
            if track.is_empty() {
                format!("{stored} laps stored")
            } else {
                format!("{track} · {stored} laps stored")
            }
        })
        .into(),
    );

    let (
        best_text,
        selected_label,
        selected_text,
        delta_text,
        delta_status,
        valid_text,
        omitted_text,
    ) = match data {
        Some(data) => {
            let comparison = &data.comparison;
            let best = comparison
                .best_lap_time_ms
                .map_or_else(|| "—".to_string(), format_lap_time);
            let valid = comparison.laps.iter().filter(|lap| lap.is_valid).count();
            let (label, text, delta, status) = match state
                .selected_column()
                .and_then(|column| comparison.laps.get(column))
            {
                Some(column) => {
                    let delta = comparison
                        .best_lap_time_ms
                        .map(|best| column.lap_time_ms as i64 - best as i64);
                    (
                        format!("SELECTED — LAP {}", column.lap_number),
                        format_lap_time(column.lap_time_ms),
                        delta.map_or_else(
                            || "—".to_string(),
                            |delta| format_signed_seconds(delta, 3),
                        ),
                        delta.map_or(0, sign_status),
                    )
                }
                None => (
                    "SELECTED — LAP".to_string(),
                    "—".to_string(),
                    "—".to_string(),
                    0,
                ),
            };
            (
                best,
                label,
                text,
                delta,
                status,
                format!("{valid} / {}", comparison.laps.len()),
                comparison.omitted_in_out_laps.to_string(),
            )
        }
        None => (
            "—".to_string(),
            "SELECTED — LAP".to_string(),
            "—".to_string(),
            "—".to_string(),
            0,
            "—".to_string(),
            "—".to_string(),
        ),
    };
    window.set_best_ever_text(best_text.into());
    window.set_selected_lap_label(selected_label.into());
    window.set_selected_lap_text(selected_text.into());
    window.set_selected_delta_text(delta_text.into());
    window.set_selected_delta_status(delta_status);
    window.set_valid_laps_text(valid_text.into());
    window.set_omitted_text(omitted_text.into());

    window.set_columns(ModelRc::new(VecModel::from(columns(state))));
    window.set_rows(ModelRc::new(VecModel::from(rows(state))));

    let detail = detail_model(state);
    let traces = trace_visuals(state.selected_corner(), state.best_corner());
    window.set_detail_title(detail.title.into());
    window.set_detail_times(detail.times.into());
    window.set_selected_trace(traces.selected_path.clone().into());
    window.set_best_trace(traces.best_path.clone().into());
    window.set_entry_marker_path(traces.entry_path.clone().into());
    window.set_apex_marker_path(traces.apex_path.clone().into());
    window.set_exit_marker_path(traces.exit_path.clone().into());
    window.set_speed_ticks(ModelRc::new(VecModel::from(
        traces
            .ticks
            .iter()
            .map(|tick| slint::SharedString::from(tick.as_str()))
            .collect::<Vec<slint::SharedString>>(),
    )));
    window.set_marker_entry(traces.entry_fraction);
    window.set_marker_apex(traces.apex_fraction);
    window.set_marker_exit(traces.exit_fraction);
    window.set_has_trace(traces.has_trace);
    window.set_selected_trace_label(detail.lap_label.into());
    window.set_cards(ModelRc::new(VecModel::from(detail.cards)));
    window.set_events(ModelRc::new(VecModel::from(detail.events)));
}

fn columns(state: &DebriefState) -> Vec<DebriefColumn> {
    let Some(data) = &state.data else {
        return Vec::new();
    };
    let (start, end) = state.visible_laps();
    data.comparison.laps[start..end]
        .iter()
        .map(|column| DebriefColumn {
            lap_number: column.lap_number as i32,
            label: format!("L{}", column.lap_number).into(),
            invalid: !column.is_valid,
            selected: state.selected_lap == Some(column.lap_number),
        })
        .collect()
}

fn rows(state: &DebriefState) -> Vec<DebriefRow> {
    let Some(data) = &state.data else {
        return Vec::new();
    };
    let (start, end) = state.visible_laps();
    data.comparison
        .rows
        .iter()
        .enumerate()
        .map(|(row_index, row)| {
            // Cells follow the same page slice as the header columns.
            let cells: Vec<DebriefCell> = data
                .comparison
                .laps
                .iter()
                .skip(start)
                .take(end - start)
                .zip(row.cells.iter().skip(start))
                .map(|(column, cell)| match cell {
                    Some(cell) => DebriefCell {
                        text: format_corner_seconds(cell.corner_time_ms).into(),
                        delta_text: cell
                            .delta_ms
                            .map_or_else(String::new, |delta| format_delta_seconds(delta))
                            .into(),
                        delta_status: cell.delta_ms.map_or(0, sign_status),
                        empty: false,
                        dimmed: !column.is_valid,
                        selected: state.selected_lap == Some(column.lap_number)
                            && state.selected_row == row_index,
                        row_index: row_index as i32,
                        lap_number: column.lap_number as i32,
                    },
                    None => DebriefCell {
                        text: "—".into(),
                        delta_text: "".into(),
                        delta_status: 0,
                        empty: true,
                        dimmed: !column.is_valid,
                        selected: state.selected_lap == Some(column.lap_number)
                            && state.selected_row == row_index,
                        row_index: row_index as i32,
                        lap_number: column.lap_number as i32,
                    },
                })
                .collect();
            DebriefRow {
                label: format!("{}", row_index + 1).into(),
                best_text: row
                    .best_corner_time_ms
                    .map_or_else(|| "—".to_string(), format_corner_seconds)
                    .into(),
                has_best: row.best_corner_time_ms.is_some(),
                cells: ModelRc::new(VecModel::from(cells)),
            }
        })
        .collect()
}

struct DetailModel {
    title: String,
    times: String,
    lap_label: String,
    cards: Vec<DebriefCard>,
    events: Vec<DebriefEvent>,
}

fn detail_model(state: &DebriefState) -> DetailModel {
    let empty = |title: String| DetailModel {
        title,
        times: String::new(),
        lap_label: String::new(),
        cards: Vec::new(),
        events: Vec::new(),
    };
    let Some(data) = &state.data else {
        return empty(String::new());
    };
    let Some(lap_number) = state.selected_lap else {
        return empty("CORNER —".to_string());
    };
    let title = format!(
        "CORNER {} · LAP {lap_number} vs BEST EVER",
        state.selected_row + 1
    );
    let row = data.comparison.rows.get(state.selected_row);
    let cell = state
        .selected_column()
        .and_then(|column| row.and_then(|row| row.cells.get(column)))
        .and_then(|cell| cell.as_ref());
    let corner = state.selected_corner();
    let best = state.best_corner();
    let times = format!(
        "{} / {}",
        cell.map_or("—".to_string(), |cell| format!(
            "{}s",
            format_corner_seconds(cell.corner_time_ms)
        )),
        row.and_then(|row| row.best_corner_time_ms)
            .map_or("—".to_string(), |best_ms| format!(
                "{}s",
                format_corner_seconds(best_ms)
            )),
    );

    let mut cards = Vec::with_capacity(4);
    match cell {
        Some(cell) => {
            let (sub, status) = match cell.delta_ms {
                // Positive delta = slower = red (`sub_status < 0` in the
                // Slint cards); the speed cards below keep the opposite
                // sign convention because there positive means faster.
                Some(delta) => (
                    format!("{}s vs best", format_delta_seconds(delta)),
                    -sign_status(delta),
                ),
                None => ("—".to_string(), 0),
            };
            cards.push(DebriefCard {
                label: "CORNER TIME".into(),
                value: format!("{}s", format_corner_seconds(cell.corner_time_ms)).into(),
                sub: sub.into(),
                sub_status: status,
            });
        }
        None => cards.push(DebriefCard {
            label: "CORNER TIME".into(),
            value: "—".into(),
            sub: "no corner detected".into(),
            sub_status: 0,
        }),
    }
    let speed_card = |label: &str, value: Option<f32>, best: Option<f32>| DebriefCard {
        label: label.into(),
        value: value
            .map_or("—".to_string(), |speed| format!("{speed:.0}"))
            .into(),
        sub: match (value, best) {
            (Some(value), Some(best)) => format!("{:+.0} km/h", value - best),
            _ => "—".to_string(),
        }
        .into(),
        sub_status: match (value, best) {
            // Sign of the rounded difference, matching the text beside it.
            (Some(value), Some(best)) => sign_status((value - best).round() as i64),
            _ => 0,
        },
    };
    cards.push(speed_card(
        "MIN SPEED",
        corner.map(|corner| corner.min_speed_kmh),
        best.map(|corner| corner.min_speed_kmh),
    ));
    cards.push(speed_card(
        "EXIT SPEED",
        corner.map(|corner| corner.exit_speed_kmh),
        best.map(|corner| corner.exit_speed_kmh),
    ));
    let apex = match (corner, best) {
        (Some(corner), Some(best)) => {
            let dx = corner.apex_world_pos[0] - best.apex_world_pos[0];
            let dz = corner.apex_world_pos[2] - best.apex_world_pos[2];
            format!("{:.1} m", dx.hypot(dz))
        }
        _ => "—".to_string(),
    };
    cards.push(DebriefCard {
        label: "APEX Δ".into(),
        value: apex.into(),
        sub: if best.is_some() {
            "to best apex".into()
        } else {
            "—".into()
        },
        sub_status: 0,
    });

    let events = match (state.session_lap(lap_number), cell) {
        (Some(lap), Some(cell)) => lap
            .events
            .iter()
            .filter(|event| event.corner_index == cell.corner_index)
            .map(|event| DebriefEvent {
                name: format!("{:?}", event.rule_id).into(),
                summary: event.metric_summary.clone().into(),
                positive: event.rule_id.is_positive(),
            })
            .collect(),
        _ => Vec::new(),
    };

    DetailModel {
        title,
        times,
        lap_label: format!("L{lap_number}"),
        cards,
        events,
    }
}

/// Trace paths and marker fractions for one selected/best corner pair.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceVisuals {
    pub selected_path: String,
    pub best_path: String,
    pub entry_path: String,
    pub apex_path: String,
    pub exit_path: String,
    pub ticks: Vec<String>,
    pub entry_fraction: f32,
    pub apex_fraction: f32,
    pub exit_fraction: f32,
    pub has_trace: bool,
}

impl TraceVisuals {
    fn empty() -> Self {
        Self {
            selected_path: String::new(),
            best_path: String::new(),
            entry_path: String::new(),
            apex_path: String::new(),
            exit_path: String::new(),
            ticks: vec![String::new(); 4],
            entry_fraction: 0.0,
            apex_fraction: 0.0,
            exit_fraction: 0.0,
            has_trace: false,
        }
    }
}

const PLOT_HEIGHT: f32 = 300.0;
const PLOT_LEFT: f32 = 60.0;
const PLOT_SPAN: f32 = 880.0;

fn sample_fraction(samples: &[simhub_coach::coach::types::TelemetrySample], index: usize) -> f32 {
    if samples.len() < 2 {
        return 0.0;
    }
    let first = samples.first().unwrap().timestamp_ms;
    let last = samples.last().unwrap().timestamp_ms;
    if last > first {
        (samples[index].timestamp_ms.saturating_sub(first) as f32) / (last - first) as f32
    } else {
        index as f32 / (samples.len() - 1) as f32
    }
}

fn trace_points(corner: &CornerTrace, speed_min: f32, speed_max: f32) -> Vec<(f32, f32)> {
    corner
        .samples
        .iter()
        .enumerate()
        // Raw shared-memory speeds can be non-finite; never let NaN/inf
        // reach a path string (the range filter in `trace_visuals`
        // already assumes they can occur).
        .filter(|(_, sample)| sample.speed_kmh.is_finite())
        .map(|(index, sample)| {
            let x = PLOT_LEFT + sample_fraction(&corner.samples, index) * PLOT_SPAN;
            let ratio = if speed_max > speed_min {
                ((sample.speed_kmh - speed_min) / (speed_max - speed_min)).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let y = PLOT_HEIGHT - 30.0 - ratio * (PLOT_HEIGHT - 60.0);
            (x, y)
        })
        .collect()
}

fn trace_path(corner: &CornerTrace, speed_min: f32, speed_max: f32) -> String {
    let points = trace_points(corner, speed_min, speed_max);
    if points.len() < 2 {
        return String::new();
    }
    let mut path = String::new();
    for (index, (x, y)) in points.iter().enumerate() {
        let command = if index == 0 { "M" } else { "L" };
        let _ = write!(path, "{command} {x:.1} {y:.1} ");
    }
    path
}

/// The same polyline as separate on-segments (Slint `Path` has no dash
/// rendering), for the dashed best-ever overlay.
fn dashed_trace_path(corner: &CornerTrace, speed_min: f32, speed_max: f32) -> String {
    let points = trace_points(corner, speed_min, speed_max);
    if points.len() < 2 {
        return String::new();
    }
    let (dash, gap) = (20.0_f32, 12.0_f32);
    let period = dash + gap;
    let mut path = String::new();
    let mut travelled = 0.0_f32;
    for window in points.windows(2) {
        let (a, b) = (window[0], window[1]);
        let segment = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if segment <= 0.0 {
            continue;
        }
        // Pieces of this segment that fall inside an "on" window.
        let mut cursor = 0.0_f32;
        while cursor < segment {
            let at = travelled + cursor;
            let phase = at % period;
            let remaining_on = if phase < dash {
                dash - phase
            } else {
                period - phase
            };
            let take = remaining_on.min(segment - cursor);
            if phase < dash {
                let start = point_between(a, b, cursor / segment);
                let end = point_between(a, b, (cursor + take) / segment);
                let _ = write!(
                    path,
                    "M {:.1} {:.1} L {:.1} {:.1} ",
                    start.0, start.1, end.0, end.1
                );
            }
            cursor += take;
        }
        travelled += segment;
    }
    path
}

fn point_between(a: (f32, f32), b: (f32, f32), fraction: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * fraction, a.1 + (b.1 - a.1) * fraction)
}

fn marker_path(fraction: f32) -> String {
    let x = PLOT_LEFT + fraction * PLOT_SPAN;
    let mut path = String::new();
    let mut y = 10.0_f32;
    while y < PLOT_HEIGHT - 14.0 {
        let _ = write!(path, "M {x:.1} {y:.1} L {x:.1} {:.1} ", y + 7.0);
        y += 13.0;
    }
    path
}

/// Builds the selected trace, the best-ever overlay, marker lines at the
/// selected corner's entry (first sample), apex (minimum-speed sample,
/// the segmenter's own definition) and exit (last sample), and four
/// speed-axis tick labels.
pub fn trace_visuals(selected: Option<&CornerTrace>, best: Option<&CornerTrace>) -> TraceVisuals {
    let Some(selected) = selected.filter(|corner| corner.samples.len() >= 2) else {
        return TraceVisuals::empty();
    };
    let best = best.filter(|corner| corner.samples.len() >= 2);

    let mut speeds: Vec<f32> = selected
        .samples
        .iter()
        .filter_map(|sample| sample.speed_kmh.is_finite().then_some(sample.speed_kmh))
        .collect();
    if let Some(best) = best {
        speeds.extend(
            best.samples
                .iter()
                .filter_map(|sample| sample.speed_kmh.is_finite().then_some(sample.speed_kmh)),
        );
    }
    speeds.sort_by(f32::total_cmp);
    let (Some(min), Some(max)) = (speeds.first().copied(), speeds.last().copied()) else {
        return TraceVisuals::empty();
    };
    let pad = (max - min) * 0.05 + 1.0;
    let (lo, hi) = (min - pad, max + pad);
    let ticks = (0..4)
        .map(|step| {
            let value = hi - (hi - lo) * step as f32 / 3.0;
            format!("{:.0}", value)
        })
        .collect();

    let apex_index = selected
        .samples
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.speed_kmh.total_cmp(&b.1.speed_kmh))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let entry_fraction = sample_fraction(&selected.samples, 0);
    let apex_fraction = sample_fraction(&selected.samples, apex_index);
    let exit_fraction = sample_fraction(&selected.samples, selected.samples.len() - 1);

    TraceVisuals {
        selected_path: trace_path(selected, lo, hi),
        best_path: best.map_or_else(String::new, |best| dashed_trace_path(best, lo, hi)),
        entry_path: marker_path(entry_fraction),
        apex_path: marker_path(apex_fraction),
        exit_path: marker_path(exit_fraction),
        ticks,
        entry_fraction,
        apex_fraction,
        exit_fraction,
        has_trace: true,
    }
}

fn sign_status(delta_ms: i64) -> i32 {
    if delta_ms < 0 {
        -1
    } else if delta_ms > 0 {
        1
    } else {
        0
    }
}

/// `1:33.021` for a lap time in milliseconds.
pub fn format_lap_time(ms: u64) -> String {
    let total_seconds = ms / 1_000;
    format!(
        "{}:{:02}.{:03}",
        total_seconds / 60,
        total_seconds % 60,
        ms % 1_000
    )
}

/// `9.82` for a corner time in milliseconds, in seconds.
pub fn format_corner_seconds(ms: u64) -> String {
    format!("{:.2}", ms as f64 / 1_000.0)
}

/// `+0.13` / `-0.03` for a signed delta in milliseconds, in seconds.
pub fn format_delta_seconds(delta_ms: i64) -> String {
    format_signed_seconds(delta_ms, 2)
}

fn format_signed_seconds(delta_ms: i64, decimals: usize) -> String {
    format!("{:+.prec$}", delta_ms as f64 / 1_000.0, prec = decimals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simhub_coach::coach::types::{CoachingEvent, DeliveryMode, RuleId, TelemetrySample};
    use simhub_laplog::demo_lap_history;

    fn demo_state() -> DebriefState {
        let history = demo_lap_history();
        DebriefState::new(DebriefData::from_session(
            history.session_laps,
            Some(history.best_lap),
        ))
    }

    fn many_laps_state(count: u32) -> DebriefState {
        let history = demo_lap_history();
        let mut laps = Vec::new();
        for number in 1..=count {
            let mut lap = history.session_laps[0].clone();
            lap.lap_number = number;
            // Distinct corner time per lap (last sample encodes it):
            // lap n's first corner is 9950 + n*1000 ms, delta 130 + n*1000.
            lap.corners[0].samples.last_mut().unwrap().timestamp_ms += number as u64 * 1000;
            laps.push(lap);
        }
        DebriefState::new(DebriefData::from_session(laps, Some(history.best_lap)))
    }

    fn row_lap_numbers(state: &DebriefState) -> Vec<i32> {
        use slint::Model as _;

        let row = rows(state).into_iter().next().unwrap();
        (0..row.cells.row_count())
            .map(|index| row.cells.row_data(index).unwrap().lap_number)
            .collect()
    }

    fn cell_texts(state: &DebriefState) -> Vec<(String, String, i32)> {
        use slint::Model as _;

        let row = rows(state).into_iter().next().unwrap();
        (0..row.cells.row_count())
            .map(|index| {
                let cell = row.cells.row_data(index).unwrap();
                (
                    cell.text.to_string(),
                    cell.delta_text.to_string(),
                    cell.delta_status,
                )
            })
            .collect()
    }

    #[test]
    fn demo_history_builds_the_window_model() {
        let state = demo_state();
        let data = state.data.as_ref().unwrap();

        assert!(state.has_data());
        assert_eq!(data.comparison.laps.len(), 4);
        assert_eq!(data.comparison.omitted_in_out_laps, 1);
        assert_eq!(state.selected_lap(), Some(7));
        assert_eq!(state.selected_row(), 0);

        let columns = columns(&state);
        assert_eq!(columns.len(), 4);
        let invalid = columns.iter().find(|column| column.invalid).unwrap();
        assert_eq!(invalid.lap_number, 6, "lap 6 is the invalid one");

        let detail = detail_model(&state);
        assert_eq!(detail.events.len(), 3);
        assert_eq!(detail.events[0].name, "OverBrakeOnEntry");
        assert_eq!(
            detail.events[0].summary, "brake released before apex, +0.9 m",
            "the metric summary reaches the event row"
        );
        assert_eq!(detail.events[1].name, "LateApexEffective");
        assert!(!detail.events[0].positive);
        assert!(detail.events[1].positive);

        // The header best time comes from the model's best lap time.
        let best_ms = data.comparison.best_lap_time_ms.unwrap();
        assert_eq!(format_lap_time(best_ms), "1:32.814");

        // Lap 7 corner 0 against the best-ever corner, card by card:
        // 9.91s (+0.09 slower, red), min 93 km/h and exit 133 km/h
        // (both 2 km/h below the best corner), apex 2.1 m from the
        // best apex (the lap's apex is jittered by (1.5, -1.5) m).
        assert_eq!(detail.cards.len(), 4);
        assert_eq!(detail.cards[0].value, "9.91s");
        assert_eq!(detail.cards[0].sub, "+0.09s vs best");
        assert_eq!(detail.cards[0].sub_status, -1, "slower renders red");
        assert_eq!(detail.cards[1].value, "93");
        assert_eq!(detail.cards[1].sub, "-2 km/h");
        assert_eq!(detail.cards[1].sub_status, -1);
        assert_eq!(detail.cards[2].value, "133");
        assert_eq!(detail.cards[2].sub, "-2 km/h");
        assert_eq!(detail.cards[3].value, "2.1 m");
    }

    #[test]
    fn laps_page_five_at_a_time_with_the_best_column_pinned() {
        let mut state = many_laps_state(7);
        assert_eq!(state.page_count(), 2);
        // The initial page contains the default selection (lap 7).
        assert_eq!(state.visible_laps(), (5, 7));
        assert_eq!(columns(&state).len(), 2);
        assert_eq!(row_lap_numbers(&state), vec![6, 7]);
        assert!(rows(&state)[0].has_best, "BEST column data on page 2");
        // Body cells follow the page slice with their own text/deltas:
        // lap 6's first corner is 15.95s, +6.13s to the best corner.
        assert_eq!(
            cell_texts(&state),
            vec![
                ("15.95".to_string(), "+6.13".to_string(), 1),
                ("16.95".to_string(), "+7.13".to_string(), 1),
            ]
        );

        state.page_prev();
        assert_eq!(state.visible_laps(), (0, 5));
        assert_eq!(columns(&state).len(), 5);
        assert_eq!(row_lap_numbers(&state), vec![1, 2, 3, 4, 5]);
        assert!(rows(&state)[0].has_best, "BEST column data on page 1");
        assert_eq!(
            cell_texts(&state)[0],
            ("10.95".to_string(), "+1.13".to_string(), 1),
            "lap 1's first-corner cell on page 1"
        );
        state.page_prev();
        assert_eq!(
            state.visible_laps(),
            (0, 5),
            "paging clamps at the first page"
        );

        state.page_next();
        state.page_next();
        assert_eq!(
            state.visible_laps(),
            (5, 7),
            "paging clamps at the last page"
        );
        assert_eq!(row_lap_numbers(&state), vec![6, 7]);
    }

    #[test]
    fn the_default_selection_is_the_last_valid_lap_and_its_first_corner() {
        let state = demo_state();
        assert_eq!(state.selected_lap(), Some(7));
        assert_eq!(state.selected_row(), 0);
        let selected = columns(&state)
            .iter()
            .filter(|column| column.selected)
            .count();
        assert_eq!(selected, 1);
    }

    #[test]
    fn the_default_selection_skips_an_invalid_last_lap_and_a_missing_first_corner() {
        // Lap 7 invalid: the last *valid* lap (5) wins over the last lap.
        let history = demo_lap_history();
        let mut laps = history.session_laps.clone();
        laps[3].is_valid = false;
        let state = DebriefState::new(DebriefData::from_session(
            laps,
            Some(history.best_lap.clone()),
        ));
        assert_eq!(state.selected_lap(), Some(5));

        // A lap whose only corner lands in row 1: the default corner is
        // its first row *with a cell*, not row 0.
        let mut lap = history.best_lap.clone();
        lap.lap_number = 1;
        lap.corners = vec![history.best_lap.corners[1].clone()];
        let state = DebriefState::new(DebriefData::from_session(vec![lap], Some(history.best_lap)));
        assert_eq!(state.selected_lap(), Some(1));
        assert_eq!(state.selected_row(), 1);
    }

    #[test]
    fn an_invalid_lap_column_is_marked_even_when_it_is_the_only_page() {
        use slint::Model as _;

        let state = demo_state();
        let columns = columns(&state);
        assert_eq!(columns.iter().filter(|c| c.invalid).count(), 1);
        let rows = rows(&state);
        let invalid_column = columns.iter().position(|c| c.invalid).unwrap();
        let cell = rows[0]
            .cells
            .row_data(invalid_column)
            .expect("the marks the invalid lap's cell dimmed");
        assert!(cell.dimmed);
        assert!(!cell.empty);
    }

    #[test]
    fn a_selected_corner_trace_has_entry_apex_and_exit_markers_and_a_best_overlay() {
        let state = demo_state();
        let traces = trace_visuals(state.selected_corner(), state.best_corner());

        assert!(traces.has_trace);
        assert!(traces.selected_path.starts_with("M "));
        assert!(traces.best_path.starts_with("M "), "best-ever overlay path");
        assert!(
            traces.best_path.matches("M ").count() > 1,
            "the best-ever overlay is dashed (separate on-segments), not solid"
        );
        assert_eq!(traces.selected_path.matches("M ").count(), 1);
        assert_ne!(traces.selected_path, traces.best_path);
        // The demo curve's apex sample sits at the temporal midpoint.
        assert_eq!(traces.entry_fraction, 0.0);
        assert_eq!(traces.apex_fraction, 0.5);
        assert_eq!(traces.exit_fraction, 1.0);
        assert!(!traces.entry_path.is_empty());
        assert!(!traces.apex_path.is_empty());
        assert!(!traces.exit_path.is_empty());
        assert!(
            traces.apex_path.contains("500.0"),
            "apex marker at the plot midpoint: {}",
            traces.apex_path
        );
        // Speed range spans both traces (93.2..170 km/h, padded).
        assert_eq!(traces.ticks, vec!["175", "146", "117", "88"]);

        // Swapping the arguments swaps the solid path: the paths follow
        // the corners passed in, not a fixed lap.
        let swapped = trace_visuals(state.best_corner(), state.selected_corner());
        assert_ne!(swapped.selected_path, traces.selected_path);
    }

    #[test]
    fn a_missing_corner_cell_shows_no_trace_and_no_events() {
        let mut state = demo_state();
        // Even an event recorded on lap 5 must not surface for a corner
        // the lap does not have.
        state.data.as_mut().unwrap().laps[1]
            .events
            .push(CoachingEvent {
                rule_id: RuleId::EarlyApex,
                corner_index: 2,
                delivery: DeliveryMode::LapDebrief,
                cue: RuleId::EarlyApex.cue(),
                priority: 10,
                spoken_text: "stray".into(),
                message: "stray".into(),
                metric_summary: "stray".into(),
            });
        // Lap 5 has no third corner (row 2); selecting it must not panic
        // and must present an empty detail rather than another lap's data.
        state.select(2, 5);
        assert_eq!(state.selected_lap(), Some(5));
        assert!(state.selected_corner().is_none());
        let traces = trace_visuals(state.selected_corner(), state.best_corner());
        assert!(!traces.has_trace);
        assert!(traces.selected_path.is_empty());
        let detail = detail_model(&state);
        assert!(detail.events.is_empty());
        assert_eq!(detail.cards[0].value, "—");
    }

    #[test]
    fn events_are_filtered_to_the_selected_lap_and_corner() {
        let mut state = demo_state();
        let mut data = state.data.take().unwrap();
        // An event on lap 7 corner 1 and one on lap 4 corner 0 must not
        // leak into lap 7 corner 0's detail panel.
        let stray = |corner_index: usize| CoachingEvent {
            rule_id: RuleId::EarlyApex,
            corner_index,
            delivery: DeliveryMode::LapDebrief,
            cue: RuleId::EarlyApex.cue(),
            priority: 10,
            spoken_text: "stray".into(),
            message: "stray".into(),
            metric_summary: "stray".into(),
        };
        data.laps[3].events.push(stray(1));
        data.laps[0].events.push(stray(0));
        state.data = Some(data);

        state.select(0, 7);
        let detail = detail_model(&state);
        assert_eq!(detail.events.len(), 3);
        assert!(detail.events.iter().all(|event| event.name != "EarlyApex"));

        state.select(1, 7);
        let detail = detail_model(&state);
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].name, "EarlyApex");
    }

    #[test]
    fn no_laps_means_an_empty_state_model() {
        let mut state = DebriefState::empty();
        assert!(!state.has_data());
        assert_eq!(state.page_count(), 0);
        state.page_next();
        state.page_prev();
        assert_eq!(state.page(), 0, "paging an empty state stays put");
        assert!(columns(&state).is_empty());
        assert!(rows(&state).is_empty());
        assert!(detail_model(&state).cards.is_empty());

        let traces = trace_visuals(None, None);
        assert!(!traces.has_trace);
        assert!(traces.selected_path.is_empty());
    }

    #[test]
    fn formatting_keeps_signs_and_units() {
        assert_eq!(format_lap_time(93_021), "1:33.021");
        assert_eq!(format_corner_seconds(9_820), "9.82");
        assert_eq!(format_delta_seconds(130), "+0.13");
        assert_eq!(format_delta_seconds(-30), "-0.03");
        assert_eq!(format_delta_seconds(0), "+0.00");
    }

    #[test]
    fn the_apex_marker_follows_the_minimum_speed_sample_not_the_midpoint() {
        let mut corner = demo_lap_history().best_lap.corners[0].clone();
        for (index, sample) in corner.samples.iter_mut().enumerate() {
            sample.speed_kmh = if index == 2 { 50.0 } else { 150.0 };
        }

        let traces = trace_visuals(Some(&corner), None);

        assert_eq!(traces.apex_fraction, 0.25);
        assert!(
            traces.entry_path.contains("60.0"),
            "entry marker at the left inset: {}",
            traces.entry_path
        );
        assert!(
            traces.apex_path.contains("280.0"),
            "apex marker at sample 2: {}",
            traces.apex_path
        );
        assert!(
            traces.exit_path.contains("940.0"),
            "exit marker at the right inset: {}",
            traces.exit_path
        );
    }

    #[test]
    fn the_baseline_trace_falls_back_to_a_session_lap_without_a_stored_best() {
        let history = demo_lap_history();
        let state = DebriefState::new(DebriefData::from_session(history.session_laps, None));

        // Fallback baseline is the first valid lap (4); lap 7's apex sits
        // (0.5, -0.5) m from lap 4's, and an overlay still draws.
        assert_eq!(state.selected_lap(), Some(7));
        assert!(state.best_corner().is_some());
        let traces = trace_visuals(state.selected_corner(), state.best_corner());
        assert!(traces.best_path.matches("M ").count() > 1);
        assert_eq!(detail_model(&state).cards[3].value, "0.7 m");
    }

    #[test]
    fn a_session_with_no_valid_lap_selects_the_last_lap() {
        let history = demo_lap_history();
        let laps: Vec<SessionLap> = history
            .session_laps
            .iter()
            .map(|lap| SessionLap {
                is_valid: false,
                ..lap.clone()
            })
            .collect();
        let state = DebriefState::new(DebriefData::from_session(laps, Some(history.best_lap)));
        assert_eq!(state.selected_lap(), Some(7));
    }

    #[test]
    fn a_single_sample_corner_has_no_trace_to_draw() {
        let mut corner = demo_lap_history().best_lap.corners[0].clone();
        corner.samples.truncate(1);
        let traces = trace_visuals(Some(&corner), None);
        assert!(!traces.has_trace);
        assert!(traces.selected_path.is_empty());
    }

    #[test]
    fn sample_fractions_fall_back_to_indices_for_degenerate_timestamps() {
        let make = |timestamp_ms| TelemetrySample {
            timestamp_ms,
            track_id: "monza".into(),
            completed_laps: 0,
            sector_index: 0,
            normalized_pos: 0.0,
            world_pos: [0.0; 3],
            speed_kmh: 100.0,
            gas: 0.0,
            brake: 0.0,
            steer_angle: 0.0,
            wheel_slip: [0.0; 4],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        };
        let samples = vec![make(5), make(5), make(5)];
        assert_eq!(sample_fraction(&samples, 0), 0.0);
        assert_eq!(sample_fraction(&samples, 1), 0.5);
        assert_eq!(sample_fraction(&samples, 2), 1.0);
    }
}
