//! One loop per telemetry source. Each runs until its feed is stopped,
//! reconnecting on its own when the game is not ready yet or goes away.

#[cfg(any(windows, test))]
use crate::CoachMode;
use crate::Feed;
use simhub_convert as convert;
use simhub_model::DisplayUpdate;
use simhub_telemetry::shm::SharedMemoryPage;
#[cfg(windows)]
use simhub_telemetry::{ac, acc, iracing};
use simhub_telemetry::{acrally, dirt2, ets, forza, msfs};
use std::io;
use std::time::Duration;

/// How often a shared memory page is read. The C# readers polled at 10 ms.
const SHARED_MEMORY_POLL: Duration = Duration::from_millis(10);

/// How long a UDP receive waits before checking whether to stop.
const UDP_TIMEOUT: Duration = Duration::from_millis(250);

/// Pause between attempts to reach a game that is running but not ready.
const RETRY_DELAY: Duration = Duration::from_secs(1);

#[cfg(any(windows, test))]
fn configure_acc_coach<B: simhub_coach::coach::audio::AudioBackend>(
    mut coach: simhub_coach::CoachEngine<B>,
    feed: &Feed,
) -> simhub_coach::CoachEngine<B> {
    coach.set_mode(feed.coach_mode());
    coach
}

#[cfg(any(windows, test))]
struct AccConnection {
    coach: simhub_coach::CoachEngine,
}

#[cfg(any(windows, test))]
impl AccConnection {
    fn new(feed: &Feed) -> Self {
        Self {
            coach: configure_acc_coach(simhub_coach::CoachEngine::muted(), feed),
        }
    }
}

/// Logs the first failed attempt and every hundredth after it, like the C#
/// providers, so a game sitting in its menus does not flood the log.
struct Misses {
    count: u32,
}

impl Misses {
    fn new() -> Self {
        Self { count: 0 }
    }

    fn missed(&mut self, feed: &Feed, what: &str, error: &dyn std::fmt::Display) {
        self.count += 1;
        let name = feed.game().description;
        if self.count == 1 {
            log::warn!("[{name}] {what} not available yet - retrying while the game runs: {error}");
        } else if self.count.is_multiple_of(100) {
            log::debug!("[{name}] still no {what} after {} attempts", self.count);
        }
    }

    fn connected(&mut self, feed: &Feed, what: &str) {
        let name = feed.game().description;
        if self.count > 0 {
            log::info!(
                "[{name}] Connected to {what} after {} missed attempts",
                self.count
            );
        } else {
            log::info!("[{name}] Connected to {what}");
        }
        self.count = 0;
    }
}

// ------------------------------------------------------------ shared memory

/// Reads a set of pages every [`SHARED_MEMORY_POLL`] and converts a frame
/// whenever any byte changed. Comparing bytes covers both the packet id the
/// Assetto pages bump each frame and the SCS map, which has none.
fn shared_memory(
    feed: &Feed,
    pages: &[(&str, usize)],
    mut convert: impl FnMut(&[Vec<u8>]) -> Option<DisplayUpdate>,
) {
    let mut misses = Misses::new();

    while !feed.stopped() {
        let opened: io::Result<Vec<SharedMemoryPage>> = pages
            .iter()
            .map(|(name, len)| SharedMemoryPage::open(name, *len))
            .collect();
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                misses.missed(feed, "shared memory", &error);
                feed.sleep(RETRY_DELAY);
                continue;
            }
        };
        misses.connected(feed, "shared memory");

        let mut current: Vec<Vec<u8>> = vec![Vec::new(); opened.len()];
        let mut last: Vec<Vec<u8>> = Vec::new();
        while !feed.stopped() {
            for (page, buffer) in opened.iter().zip(current.iter_mut()) {
                page.copy_into(buffer);
            }
            if current != last {
                if let Some(update) = convert(&current) {
                    feed.send(update);
                }
                last.clone_from(&current);
            }
            std::thread::sleep(SHARED_MEMORY_POLL);
        }
    }
}

pub fn ets(feed: &Feed) {
    let mut converter = convert::ets::EtsConverter::new();
    shared_memory(feed, &[(ets::MAP_NAME, ets::MAP_SIZE)], |pages| {
        ets::decode(&pages[0]).map(|telemetry| converter.convert(&telemetry))
    });
}

pub fn acrally(feed: &Feed) {
    let mut converter = convert::acrally::AcRallyConverter::new();
    shared_memory(
        feed,
        &[
            (acrally::PHYSICS_PAGE, acrally::PHYSICS_SIZE),
            (acrally::GRAPHICS_PAGE, acrally::GRAPHICS_SIZE),
            (acrally::STATIC_PAGE, acrally::STATIC_SIZE),
        ],
        |pages| {
            acrally::decode(&pages[0], &pages[1], &pages[2])
                .map(|telemetry| converter.convert(&telemetry))
        },
    );
}

// ------------------------------------------------------------ UDP

/// Receives datagrams until stopped. The socket is bound once per selection;
/// a port already in use is retried, since another app may release it.
fn udp<S>(
    feed: &Feed,
    bind: impl Fn() -> io::Result<S>,
    set_timeout: impl Fn(&S) -> io::Result<()>,
    mut receive: impl FnMut(&mut S) -> io::Result<Option<DisplayUpdate>>,
) {
    let mut misses = Misses::new();

    while !feed.stopped() {
        let mut source = match bind().and_then(|source| set_timeout(&source).map(|()| source)) {
            Ok(source) => source,
            Err(error) => {
                misses.missed(feed, "UDP port", &error);
                feed.sleep(RETRY_DELAY);
                continue;
            }
        };
        misses.connected(feed, "UDP port");

        while !feed.stopped() {
            match receive(&mut source) {
                Ok(Some(update)) => feed.send(update),
                Ok(None) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => {
                    log::warn!("[{}] UDP receive failed: {error}", feed.game().description);
                    break;
                }
            }
        }
    }
}

pub fn dirt2(feed: &Feed) {
    udp(
        feed,
        dirt2::Dirt2Source::bind,
        |source| source.set_read_timeout(Some(UDP_TIMEOUT)),
        |source| {
            Ok(source
                .recv()?
                .map(|telemetry| convert::dirt2::convert(&telemetry)))
        },
    );
}

pub fn forza(feed: &Feed) {
    udp(
        feed,
        forza::ForzaSource::bind,
        |source| source.set_read_timeout(Some(UDP_TIMEOUT)),
        |source| {
            Ok(source
                .recv()?
                .map(|telemetry| convert::forza::convert(&telemetry)))
        },
    );
}

// ------------------------------------------------------------ SimConnect

/// SimConnect is drained without blocking, about once per screen frame.
const SIMCONNECT_POLL: Duration = Duration::from_millis(16);

pub fn msfs(feed: &Feed) {
    let mut misses = Misses::new();

    while !feed.stopped() {
        let mut source = match msfs::MsfsSource::connect() {
            Ok(source) => source,
            Err(error) => {
                misses.missed(feed, "SimConnect", &error);
                feed.sleep(RETRY_DELAY);
                continue;
            }
        };
        misses.connected(feed, "SimConnect");

        let mut exceptions = 0;
        while !feed.stopped() {
            match source.poll() {
                Ok(Some(telemetry)) => feed.send(convert::msfs::convert(&telemetry)),
                Ok(None) => std::thread::sleep(SIMCONNECT_POLL),
                Err(error) => {
                    log::warn!(
                        "[{}] SimConnect connection lost: {error}",
                        feed.game().description
                    );
                    break;
                }
            }
            if source.exception_count() != exceptions {
                exceptions = source.exception_count();
                log::warn!(
                    "[{}] SimConnect exception: {:?}",
                    feed.game().description,
                    source.last_exception()
                );
            }
        }
    }
}

// ------------------------------------------------------------ simetry

/// Off Windows, simetry's shared-memory pages do not exist, so these feeds
/// stay in the not-running retry loop, like a game that never starts. The
/// byte decoders still build and test on Linux for development.
#[cfg(not(windows))]
fn unavailable(feed: &Feed, what: &str) {
    let mut misses = Misses::new();
    let error = io::Error::new(
        io::ErrorKind::Unsupported,
        "simetry shared memory is Windows-only",
    );
    while !feed.stopped() {
        misses.missed(feed, what, &error);
        feed.sleep(RETRY_DELAY);
    }
}

#[cfg(not(windows))]
pub fn ac(feed: &Feed) {
    unavailable(feed, "shared memory");
}

#[cfg(not(windows))]
pub fn acc(feed: &Feed) {
    unavailable(feed, "shared memory");
}

#[cfg(not(windows))]
pub fn iracing(feed: &Feed) {
    unavailable(feed, "iRacing SDK");
}

/// Runs an async feed on a runtime of this thread, ending it when the feed is
/// stopped. simetry's clients await between reads, so dropping the future at
/// that point is a clean stop.
#[cfg(windows)]
fn run_async<F: Future<Output = ()>>(feed: &Feed, work: F) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!(
                "[{}] Cannot start the feed: {error}",
                feed.game().description
            );
            return;
        }
    };

    runtime.block_on(async {
        let stopped = async {
            while !feed.stopped() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            () = stopped => {}
            () = work => {}
        }
    });
}

#[cfg(windows)]
pub fn ac(feed: &Feed) {
    use simetry::assetto_corsa::Client;
    run_async(feed, async {
        loop {
            let mut client = Client::connect(RETRY_DELAY).await;
            log::info!("[{}] Connected to shared memory", feed.game().description);
            while let Some(state) = client.next_sim_state().await {
                feed.send(convert::ac::convert(&ac::simetry_source::telemetry_from(
                    &state,
                )));
            }
            log::info!("[{}] Shared memory disconnected", feed.game().description);
        }
    });
}

#[cfg(windows)]
pub fn acc(feed: &Feed) {
    use simetry::assetto_corsa_competizione::Client;
    run_async(feed, async {
        loop {
            let mut client = Client::connect(RETRY_DELAY).await;
            let AccConnection { mut coach } = AccConnection::new(feed);
            let started = std::time::Instant::now();
            let mut last_lap: Option<i32> = None;
            log::info!("[{}] Connected to shared memory", feed.game().description);
            while let Some(state) = client.next_sim_state().await {
                let telemetry = acc::simetry_source::telemetry_from(&state);
                feed.send(convert::acc::convert(&telemetry));

                let now_ms = started.elapsed().as_millis() as u64;
                let sample = simhub_convert::acc_coach::to_coach_sample(&telemetry, now_ms);

                if let Some(prev) = last_lap {
                    if telemetry.current_lap > prev {
                        let corners = coach.take_completed_corners();
                        coach.finish_lap(
                            &telemetry.track_id,
                            telemetry.current_lap as u32,
                            &corners,
                        );
                        for event in coach.take_debrief() {
                            log::info!(
                                "[{}] coach debrief corner {} {:?}: {} ({})",
                                feed.game().description,
                                event.corner_index + 1,
                                event.rule_id,
                                event.message,
                                event.metric_summary
                            );
                        }
                    }
                }
                last_lap = Some(telemetry.current_lap);

                for event in coach.push_sample(sample) {
                    log::debug!(
                        "[{}] coach {:?} corner {}: {} ({})",
                        feed.game().description,
                        event.rule_id,
                        event.corner_index + 1,
                        event.message,
                        event.metric_summary
                    );
                }
                if let Err(error) = coach.pump_audio() {
                    log::warn!("[{}] coach audio failed: {error}", feed.game().description);
                }
            }
            log::info!("[{}] Shared memory disconnected", feed.game().description);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use simhub_coach::coach::audio::AudioBackend;
    use simhub_coach::coach::types::{CoachingEvent, EarconCue, RuleId, TelemetrySample};

    #[derive(Default)]
    struct RecordingBackend {
        played: Vec<EarconCue>,
    }

    impl AudioBackend for RecordingBackend {
        fn play_clip(&mut self, cue: EarconCue) -> Result<(), String> {
            self.played.push(cue);
            Ok(())
        }
    }

    fn recording_acc_coach<B: AudioBackend>(
        coach: simhub_coach::CoachEngine<B>,
        feed: &Feed,
    ) -> simhub_coach::CoachEngine<B> {
        configure_acc_coach(coach, feed)
    }

    fn acc_feed(mode: CoachMode) -> Feed {
        let sink: crate::Sink = std::sync::Arc::new(|_| {});
        let display = crate::GameDisplay::new(&crate::GAMES[4], sink, mode);
        display.feed(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
            false,
        )))
    }

    fn sample(
        lap: u32,
        t: u64,
        pos: f32,
        speed: f32,
        brake: f32,
        steer: f32,
        gas: f32,
    ) -> TelemetrySample {
        TelemetrySample {
            timestamp_ms: t,
            track_id: "monza".into(),
            completed_laps: lap,
            sector_index: 1,
            normalized_pos: pos,
            world_pos: [pos * 100.0, 0.0, 0.0],
            speed_kmh: speed,
            gas,
            brake,
            steer_angle: steer,
            wheel_slip: [0.0; 4],
            pitch: 0.0,
            is_in_pit: false,
            is_valid_lap: true,
            has_yellow_flag: false,
        }
    }

    fn drive_corner(
        engine: &mut simhub_coach::CoachEngine<RecordingBackend>,
        lap: u32,
        pos_offset: f32,
        brake_release_early: bool,
    ) -> Vec<CoachingEvent> {
        let mut events = Vec::new();
        for i in 0..15 {
            let t = lap as u64 * 10_000 + i * 16;
            events.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + i as f32 * 0.01,
                180.0,
                0.0,
                0.0,
                0.8,
            )));
        }
        for i in 0..6 {
            let t = lap as u64 * 10_000 + 240 + i * 16;
            events.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + 0.15 + i as f32 * 0.005,
                175.0 - i as f32 * 4.0,
                0.85,
                0.02,
                0.0,
            )));
        }
        for i in 0..12 {
            let t = lap as u64 * 10_000 + 340 + i * 16;
            let brake = if brake_release_early {
                0.0
            } else {
                (0.55 - i as f32 * 0.05).max(0.0)
            };
            events.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + 0.18 + i as f32 * 0.01,
                150.0 - i as f32 * 5.0,
                brake,
                0.35,
                0.0,
            )));
        }
        for i in 0..15 {
            let t = lap as u64 * 10_000 + 600 + i * 16;
            events.extend(engine.push_sample(sample(
                lap,
                t,
                pos_offset + 0.30 + i as f32 * 0.01,
                110.0 + i as f32 * 5.0,
                0.0,
                0.02,
                0.9,
            )));
        }
        events
    }

    fn drive_live_and_debrief_events(
        engine: &mut simhub_coach::CoachEngine<RecordingBackend>,
    ) -> Vec<CoachingEvent> {
        let mut events = drive_corner(engine, 1, 0.0, true);
        events.extend(drive_corner(engine, 1, 0.55, false));
        events
    }

    #[test]
    fn acc_coach_receives_the_selected_mode_from_its_feed_after_reconnect() {
        for mode in [
            CoachMode::Muted,
            CoachMode::DebriefOnly,
            CoachMode::LiveAndDebrief,
        ] {
            let feed = acc_feed(mode);
            let first_connection = AccConnection::new(&feed);
            let after_reconnect = AccConnection::new(&feed);

            assert_eq!(first_connection.coach.mode(), mode);
            assert_eq!(after_reconnect.coach.mode(), mode);
        }
    }

    #[test]
    fn a_non_acc_feed_forwards_updates_identically_for_each_coach_mode() {
        for mode in [
            CoachMode::Muted,
            CoachMode::DebriefOnly,
            CoachMode::LiveAndDebrief,
        ] {
            let updates = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let received = std::sync::Arc::clone(&updates);
            let sink: crate::Sink =
                std::sync::Arc::new(move |update| received.lock().unwrap().push(update));
            let display = crate::GameDisplay::new(&crate::GAMES[7], sink, mode);
            let feed = display.feed(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                false,
            )));
            feed.send(DisplayUpdate::None);

            assert_eq!(*updates.lock().unwrap(), [DisplayUpdate::None]);
        }
    }

    #[test]
    fn muted_mode_keeps_live_events_for_logging_without_audio_or_debrief() {
        let feed = acc_feed(CoachMode::Muted);
        let mut coach = recording_acc_coach(
            simhub_coach::CoachEngine::with_backend(RecordingBackend::default()),
            &feed,
        );
        let events = drive_live_and_debrief_events(&mut coach);

        assert!(
            events
                .iter()
                .any(|event| event.rule_id == RuleId::EarlyReleaseNoTrail)
        );
        assert!(
            events
                .iter()
                .any(|event| event.rule_id == RuleId::CleanTrailBrake)
        );
        assert!(coach.audio().is_empty());
        assert!(coach.debrief_events().is_empty());
        assert!(coach.pump_audio().unwrap().is_none());
    }

    #[test]
    fn debrief_only_collects_debrief_events_without_live_audio() {
        let feed = acc_feed(CoachMode::DebriefOnly);
        let mut coach = recording_acc_coach(
            simhub_coach::CoachEngine::with_backend(RecordingBackend::default()),
            &feed,
        );
        let events = drive_live_and_debrief_events(&mut coach);

        assert!(
            events
                .iter()
                .any(|event| event.rule_id == RuleId::EarlyReleaseNoTrail)
        );
        assert!(
            coach
                .debrief_events()
                .iter()
                .any(|event| event.rule_id == RuleId::CleanTrailBrake)
        );
        assert!(coach.audio().is_empty());
    }

    #[test]
    fn live_and_debrief_mode_queues_live_audio_and_collects_debrief_events() {
        let feed = acc_feed(CoachMode::LiveAndDebrief);
        let mut coach = recording_acc_coach(
            simhub_coach::CoachEngine::with_backend(RecordingBackend::default()),
            &feed,
        );
        let events = drive_live_and_debrief_events(&mut coach);

        assert!(
            events
                .iter()
                .any(|event| event.rule_id == RuleId::EarlyReleaseNoTrail)
        );
        assert!(
            coach
                .debrief_events()
                .iter()
                .any(|event| event.rule_id == RuleId::CleanTrailBrake)
        );
        assert!(!coach.audio().is_empty());
        while coach.pump_audio().unwrap().is_some() {}
        assert!(!coach.audio_mut().backend_mut().played.is_empty());
    }
}

#[cfg(windows)]
pub fn iracing(feed: &Feed) {
    run_async(feed, async {
        let mut converter = convert::iracing::IRacingConverter::new();
        loop {
            let mut client = iracing::simetry_source::Client::connect(RETRY_DELAY).await;
            log::info!("[{}] Connected to the iRacing SDK", feed.game().description);
            while let Some(state) = client.next_sim_state().await {
                let sample = iracing::simetry_source::sample_from(&state);
                feed.send(converter.convert(&sample));
            }
            log::info!("[{}] iRacing SDK disconnected", feed.game().description);
        }
    });
}
