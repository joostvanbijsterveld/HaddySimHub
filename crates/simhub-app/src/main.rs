//! HaddySimHub: detects the running simulator and shows its dashboard.

mod logging;

use clap::{Parser, ValueEnum};
use simhub_core::DashboardKind;
use simhub_core::lifecycle::{DisplaysRunner, RunningProcesses, Selection};
use simhub_core::live::LiveDashboard;
use simhub_games::{CoachMode, GAMES, Game, GameDisplay, Sink};
use simhub_ui::{DashboardHandle, DashboardUi};
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};

/// How often the running processes are checked, as the C# runner did.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Command-line options. Parsed before anything else runs, so `--help` and a
/// mistyped option never stop another instance or reach the network.
#[derive(Parser)]
#[command(name = "HaddySimHub", version = simhub_update::current_version(), about)]
struct Options {
    /// Skip the startup update check.
    #[arg(long)]
    no_update: bool,

    /// Show a dashboard filled with sample data instead of reading a game.
    #[arg(long, value_name = "DASHBOARD")]
    demo: Option<Demo>,

    /// ACC coaching mode for this run.
    #[arg(long, value_enum, default_value = "muted")]
    coach_mode: CoachModeArg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum CoachModeArg {
    Muted,
    Debrief,
    Live,
}

impl From<CoachModeArg> for CoachMode {
    fn from(mode: CoachModeArg) -> Self {
        match mode {
            CoachModeArg::Muted => Self::Muted,
            CoachModeArg::Debrief => Self::DebriefOnly,
            CoachModeArg::Live => Self::LiveAndDebrief,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Demo {
    Race,
    Rally,
    Truck,
    Flight,
}

impl From<Demo> for DashboardKind {
    fn from(demo: Demo) -> Self {
        match demo {
            Demo::Race => Self::Race,
            Demo::Rally => Self::Rally,
            Demo::Truck => Self::Truck,
            Demo::Flight => Self::Flight,
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    dispatch_startup(Options::parse(), run_demo, run_live)
}

fn dispatch_startup<R>(
    options: Options,
    run_demo: impl FnOnce(Demo) -> R,
    run_live: impl FnOnce(bool, CoachMode) -> R,
) -> R {
    if let Some(demo) = options.demo {
        run_demo(demo)
    } else {
        run_live(options.no_update, options.coach_mode.into())
    }
}

fn run_demo(demo: Demo) -> Result<(), Box<dyn Error>> {
    if let Some(data) = demo_debrief(demo) {
        return simhub_ui::run_with_debrief(simhub_core::demo_dashboard(DashboardKind::Race), data);
    }
    simhub_ui::run(simhub_core::demo_dashboard(demo.into()))
}

fn run_live(no_update: bool, coach_mode: CoachMode) -> Result<(), Box<dyn Error>> {
    let _logger = logging::setup()?;
    log::info!("HaddySimHub {}", simhub_update::current_version());

    simhub_update::stop_other_instances();
    if !no_update {
        simhub_update::update_at_startup();
    }

    let ui = DashboardUi::new()?;
    let handle = ui.handle();

    let stop = Arc::new(AtomicBool::new(false));
    let runner = {
        let stop = Arc::clone(&stop);
        let handle = handle.clone();
        std::thread::Builder::new()
            .name("displays-runner".into())
            .spawn(move || run_displays(&handle, &stop, coach_mode))?
    };

    ui.run()?;

    log::info!("Window closed. Exiting application...");
    stop.store(true, Ordering::Relaxed);
    if runner.join().is_err() {
        log::error!("The displays runner panicked");
    }
    Ok(())
}

/// The debrief data behind the `D` key: only the race demo carries
/// synthetic laps; every other mode opens the debrief's empty state.
fn demo_debrief(demo: Demo) -> Option<simhub_ui::debrief::DebriefData> {
    if !matches!(demo, Demo::Race) {
        return None;
    }
    let history = simhub_laplog::demo_lap_history();
    Some(simhub_ui::debrief::DebriefData::from_session(
        history.session_laps,
        Some(history.best_lap),
    ))
}

/// Keeps exactly one game feeding the dashboard as games come and go.
fn run_displays(handle: &DashboardHandle, stop: &AtomicBool, coach_mode: CoachMode) {
    let dashboard = Arc::new(Mutex::new(LiveDashboard::new()));
    let displays = game_displays(coach_mode, |game| {
        sink(handle, &dashboard, game.description)
    });
    let mut runner = DisplaysRunner::new(displays);
    let mut system = System::new();

    while !stop.load(Ordering::Relaxed) {
        system.refresh_processes(ProcessesToUpdate::All, true);
        let running = RunningProcesses::new(
            system
                .processes()
                .values()
                .map(|process| process.name().to_string_lossy().into_owned()),
        );

        if runner.tick(&running) == Selection::Idle {
            lock(&dashboard).snapshot(&simhub_model::DisplayUpdate::None);
            handle.show(None, "");
        }

        let mut waited = Duration::ZERO;
        while waited < POLL_INTERVAL && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            waited += Duration::from_millis(100);
        }
    }

    runner.shutdown();
}

fn game_displays(
    coach_mode: CoachMode,
    mut make_sink: impl FnMut(&'static Game) -> Sink,
) -> Vec<GameDisplay> {
    GAMES
        .iter()
        .map(|game| GameDisplay::new(game, make_sink(game), coach_mode))
        .collect()
}

/// Where one game's updates go: through the shared dashboard state, which keeps
/// the race trace between frames, to the window.
fn sink(handle: &DashboardHandle, dashboard: &Arc<Mutex<LiveDashboard>>, status: &str) -> Sink {
    let handle = handle.clone();
    let dashboard = Arc::clone(dashboard);
    let status = status.to_owned();
    Arc::new(move |update| {
        if log::log_enabled!(log::Level::Trace) {
            log::trace!("{update:?}");
        }
        let snapshot = lock(&dashboard).snapshot(&update);
        handle.show(snapshot, &status);
    })
}

fn lock(dashboard: &Mutex<LiveDashboard>) -> std::sync::MutexGuard<'_, LiveDashboard> {
    dashboard
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_well_formed() {
        Options::command().debug_assert();
    }

    #[test]
    fn an_unknown_option_is_rejected_rather_than_ignored() {
        assert!(Options::try_parse_from(["HaddySimHub", "--capture", "x"]).is_err());
    }

    #[test]
    fn only_the_race_demo_supplies_debrief_data() {
        let data = demo_debrief(Demo::Race).expect("the race demo carries synthetic laps");
        assert_eq!(data.comparison().laps.len(), 4);
        assert_eq!(data.comparison().omitted_in_out_laps, 1);
        assert_eq!(data.laps().len(), 4);
        assert!(data.best_lap().is_some());

        for demo in [Demo::Rally, Demo::Truck, Demo::Flight] {
            assert!(
                demo_debrief(demo).is_none(),
                "non-race demos open the debrief empty state"
            );
        }
    }

    #[test]
    fn options_parse() {
        let options = Options::try_parse_from(["HaddySimHub", "--no-update"]).unwrap();
        let mut selected_mode = None;
        dispatch_startup(
            options,
            |_| panic!("a live run should not take the demo path"),
            |no_update, mode| {
                assert!(no_update);
                selected_mode = Some(mode);
            },
        );
        assert_eq!(selected_mode, Some(CoachMode::Muted));

        let demo = Options::try_parse_from(["HaddySimHub", "--demo", "truck"]).unwrap();
        assert!(matches!(demo.demo, Some(Demo::Truck)));
    }

    #[test]
    fn every_coach_mode_spelling_maps_to_the_engine_mode() {
        for (spelling, expected) in [
            ("muted", CoachMode::Muted),
            ("debrief", CoachMode::DebriefOnly),
            ("live", CoachMode::LiveAndDebrief),
        ] {
            let options =
                Options::try_parse_from(["HaddySimHub", "--coach-mode", spelling]).unwrap();
            let mut selected_mode = None;
            dispatch_startup(
                options,
                |_| panic!("a live run should not take the demo path"),
                |no_update, mode| {
                    let displays = game_displays(mode, |_| Arc::new(|_| {}));
                    let display_modes: Vec<_> =
                        displays.iter().map(GameDisplay::coach_mode).collect();
                    selected_mode = Some((no_update, mode, display_modes));
                },
            );
            assert_eq!(
                selected_mode,
                Some((false, expected, vec![expected; GAMES.len()]))
            );
        }
    }

    #[test]
    fn an_unknown_coach_mode_is_rejected_by_clap() {
        let error = Options::try_parse_from(["HaddySimHub", "--coach-mode", "quiet"])
            .err()
            .expect("Clap rejects an unsupported coach mode");

        assert_eq!(error.kind(), clap::error::ErrorKind::InvalidValue);
        assert!(error.to_string().contains("invalid value"));
    }

    #[test]
    fn the_demo_option_still_accepts_a_coach_mode() {
        let options =
            Options::try_parse_from(["HaddySimHub", "--demo", "truck", "--coach-mode", "live"])
                .unwrap();

        let mut demo_selected = false;
        let mut live_selected = false;
        dispatch_startup(
            options,
            |demo| demo_selected = matches!(demo, Demo::Truck),
            |_, _| live_selected = true,
        );

        assert!(demo_selected);
        assert!(!live_selected);
    }
}
