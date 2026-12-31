//! The engine's public API.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use nte_capture::pcap::{PcapError, PcapReader};
use nte_capture::{parse_ipv4, CaptureError};
use nte_protocol::scan;
use nte_store::{SessionRow, Store, StoreError};

use crate::auto::{Action, Auto, AutoCaptureStatus, Look};
use crate::clock;
use crate::combat_log::{CombatLog, CombatLogView};
use crate::drift::DriftReport;
use crate::fights::{self, Cleaned, FightDetail, FightList, RereadReport};
use crate::location;
use crate::model::{Mode, PacketDetail, PollResult, Status};
use crate::names::Names;
use crate::overlay::OverlaySettings;
use crate::pull_cache::{self, Snapshots};
use crate::pulls::{
    game_boards, history_from_boards, mark_rolls_before_history, read_history_events,
    read_pull_history, GameBoard, PullHistory, PullRules, PULL_RULES,
};
use crate::recorder::{self, RecorderStatus, RECORD_FIGHTS_SETTING};
use crate::ring::Ring;
use crate::sample;
use crate::share::{self, Shared};
use crate::state::{self, Inner};

/// Key of the "capture while the game runs" setting in the database.
const AUTO_CAPTURE_SETTING: &str = "auto_capture";

/// Shortest unprefixed text run shown in packet details.
const ASCII_RUN_MIN: usize = 6;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Holds `companion.sqlite` and the `captures/` folder.
    pub data_dir: PathBuf,
    /// Executable names whose traffic is kept when filtering.
    pub process_names: Vec<String>,
    /// Capture on this address instead of the default route's interface.
    pub local_ip: Option<Ipv4Addr>,
    /// Limits for the in-memory packet ring.
    pub ring_packets: usize,
    pub ring_bytes: usize,
}

impl EngineConfig {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            process_names: vec![crate::DEFAULT_GAME_PROCESS.to_owned()],
            local_ip: None,
            ring_packets: 200_000,
            ring_bytes: 192 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LiveOptions {
    /// Keep every packet on the interface instead of only the game's.
    /// Useful for debugging the capture itself; it records unrelated traffic.
    pub capture_all: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("a capture is already running; stop it first")]
    Busy,
    #[error("no capture session with id {0}")]
    UnknownSession(i64),
    #[error("no stored fight with id {0}")]
    UnknownFight(i64),
    #[error("the record of fight {id} cannot be read: {reason}")]
    UnreadableFight { id: i64, reason: String },
    #[error(transparent)]
    Capture(#[from] CaptureError),
    #[error(transparent)]
    Pcap(#[from] PcapError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("{0}")]
    Video(String),
    #[error("the names file {path} is not valid: {reason}")]
    Names { path: String, reason: String },
}

/// What a capture thread reports when it ends.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub packets: u64,
    /// Payload bytes kept.
    pub bytes: u64,
    /// Set when the capture ended on its own.
    pub error: Option<String>,
    /// Every pull-history message seen made it into the database, so the
    /// capture file need not be read again for them.
    pub pulls_saved: bool,
}

struct Worker {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Outcome>,
    session_id: i64,
}

pub struct Engine {
    config: EngineConfig,
    store: Arc<Store>,
    shared: Arc<Mutex<Inner>>,
    /// Lock order: `auto`, then `worker`, then `shared`; never the reverse.
    worker: Mutex<Option<Worker>>,
    /// Automatic capture: the setting (kept in the database too) and where
    /// its rules stand.
    auto: Mutex<(bool, Auto)>,
    /// Captures not to read again for pull history while this engine lives:
    /// ones still being recorded (read once, in case their recorder died)
    /// and ones whose file could not be read.
    pulls_skipped: Mutex<HashSet<i64>>,
    /// "Record fights": the setting, kept in the database too. The capture
    /// thread reads it each time a fight starts.
    record_fights: Arc<AtomicBool>,
    /// The record of fights the overlay shows: fed by the capture thread,
    /// and with key presses by whoever reads the keyboard.
    combat_log: Arc<Mutex<CombatLog>>,
    /// The fight logs of older builds were taken in, by this engine. Held
    /// while that is done, so it is done once.
    fight_logs_read: Mutex<bool>,
    /// When old videos were last cleaned up by [`Engine::clean_videos_when_due`].
    videos_cleaned: Mutex<Option<Instant>>,
}

/// The database's file name in the data directory.
pub(crate) const DATABASE: &str = "companion.sqlite";

/// The setting that holds how many days a fight's video is kept: `0` keeps
/// every video.
const KEEP_DAYS_SETTING: &str = "videos.keep_days";
/// How long a fight's video is kept until the setting says otherwise.
pub const DEFAULT_KEEP_DAYS: u32 = 7;
/// How often a running app looks for videos to delete.
const CLEAN_VIDEOS_EVERY: Duration = Duration::from_secs(3_600);

impl Engine {
    pub fn new(config: EngineConfig) -> Result<Self, EngineError> {
        fs::create_dir_all(&config.data_dir)?;
        let store = Store::open(&config.data_dir.join(DATABASE))?;
        let ring = Ring::new(config.ring_packets, config.ring_bytes);
        let auto_capture = store.setting(AUTO_CAPTURE_SETTING)?.as_deref() == Some("1");
        let record_fights = Arc::new(AtomicBool::new(
            store.setting(RECORD_FIGHTS_SETTING)?.as_deref() == Some("1"),
        ));
        // A names file that cannot be read is reported where names matter
        // most, on the Pulls page; the overlay makes do with the built-in ones.
        let names = Names::load(&config.data_dir).unwrap_or_else(|_| Names::builtin());
        let combat_log = CombatLog::new(names);
        Ok(Self {
            config,
            store: Arc::new(store),
            shared: Arc::new(Mutex::new(Inner::new(ring))),
            worker: Mutex::new(None),
            auto: Mutex::new((auto_capture, Auto::default())),
            pulls_skipped: Mutex::new(HashSet::new()),
            record_fights,
            combat_log: Arc::new(Mutex::new(combat_log)),
            fight_logs_read: Mutex::new(false),
            videos_cleaned: Mutex::new(None),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.config.data_dir
    }

    pub fn process_names(&self) -> &[String] {
        &self.config.process_names
    }

    /// Where fight recordings and the fight log go.
    fn recordings_dir(&self) -> PathBuf {
        self.config.data_dir.join("recordings")
    }

    /// The "record fights" setting and what it needs.
    pub fn recorder_status(&self) -> RecorderStatus {
        let (videos, video_bytes) = fights::video_usage(&self.recordings_dir());
        RecorderStatus {
            enabled: self.record_fights.load(Ordering::Relaxed),
            ffmpeg: recorder::find_ffmpeg().map(|path| path.to_string_lossy().into_owned()),
            directory: self.recordings_dir().to_string_lossy().into_owned(),
            keep_days: self.video_keep_days(),
            videos,
            video_bytes,
        }
    }

    /// How many days a fight's video is kept before the clean-up deletes it;
    /// `None` keeps every video. A setting that cannot be read keeps them.
    pub fn video_keep_days(&self) -> Option<u32> {
        match self.store.setting(KEEP_DAYS_SETTING) {
            Ok(None) => Some(DEFAULT_KEEP_DAYS),
            Ok(Some(text)) => text.parse().ok().filter(|days| *days > 0),
            Err(_) => None,
        }
    }

    /// Choose how long videos are kept. Nothing is deleted here: the next
    /// clean-up applies it.
    pub fn set_video_keep_days(&self, days: Option<u32>) -> Result<RecorderStatus, EngineError> {
        self.store
            .set_setting(KEEP_DAYS_SETTING, &days.unwrap_or(0).to_string())?;
        Ok(self.recorder_status())
    }

    /// Delete the fight videos older than the setting allows, except those
    /// of locked fights; see [`fights::clean_videos`].
    pub fn clean_videos(&self) -> Result<Cleaned, EngineError> {
        match self.video_keep_days() {
            Some(days) => {
                fights::clean_videos(&self.store, &self.recordings_dir(), days, SystemTime::now())
            }
            None => Ok(Cleaned::default()),
        }
    }

    /// [`Engine::clean_videos`], the first time it is called and then once an
    /// hour. For the app to call from a loop it runs anyway; the command
    /// line never deletes videos.
    pub fn clean_videos_when_due(&self) {
        {
            let mut last = self
                .videos_cleaned
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|at| at.elapsed() < CLEAN_VIDEOS_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }
        match self.clean_videos() {
            Ok(cleaned) if cleaned.videos > 0 => tracing::info!(
                videos = cleaned.videos,
                bytes = cleaned.bytes,
                "old fight videos deleted"
            ),
            Ok(_) => {}
            Err(error) => tracing::warn!("could not clean up old fight videos: {error}"),
        }
    }

    /// Lock a fight, so its video is kept, or unlock it. An error means that
    /// nothing was changed: a fight that cannot be read is refused first.
    pub fn set_fight_locked(&self, id: i64, locked: bool) -> Result<FightDetail, EngineError> {
        self.fight(id)?;
        fights::set_locked(&self.store, id, locked)?;
        self.fight(id)
    }

    /// Switch "record fights" on or off. The choice is kept in the database,
    /// and applies from the next fight of a running capture.
    pub fn set_record_fights(&self, enabled: bool) -> Result<RecorderStatus, EngineError> {
        self.store
            .set_setting(RECORD_FIGHTS_SETTING, if enabled { "1" } else { "0" })?;
        self.record_fights.store(enabled, Ordering::Relaxed);
        Ok(self.recorder_status())
    }

    /// The overlay's settings: on, and click-through, until changed.
    pub fn overlay_settings(&self) -> OverlaySettings {
        OverlaySettings::load(&self.store)
    }

    /// Keep the overlay's settings for the next time the app starts.
    pub fn set_overlay_settings(&self, settings: OverlaySettings) -> Result<(), EngineError> {
        settings.save(&self.store)
    }

    fn lock_combat_log(&self) -> MutexGuard<'_, CombatLog> {
        self.combat_log.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Which of [`crate::WATCHED_KEYS`] are down now, as a bit per key.
    /// Offer an empty mask whenever the game is not in front.
    pub fn offer_keys(&self, now_us: i64, mask: u32) {
        self.lock_combat_log().keys(now_us, mask);
    }

    /// Whether the game draws its own interface, as seen on screen; see
    /// [`CombatLog::interface`].
    pub fn offer_interface(&self, at_us: i64, shown: bool) {
        self.lock_combat_log().interface(at_us, shown);
    }

    /// What the overlay shows of the fights: keys, and the latest fights.
    pub fn combat_log(&self) -> CombatLogView {
        self.lock_combat_log().view()
    }

    /// Take in the fight logs older builds wrote to the recordings folder,
    /// once; and give the fights an older build stored the end of their
    /// rate's clock, once (see [`fights::complete_rates`]).
    fn import_fight_logs(&self) -> Result<(), EngineError> {
        let mut read = self
            .fight_logs_read
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !*read {
            let added = fights::import(&self.store, &self.recordings_dir())?;
            if added > 0 {
                tracing::info!(added, "fight logs of an older build taken in");
            }
            let completed = fights::complete_rates(&self.store)?;
            if completed > 0 {
                tracing::info!(completed, "stored fights got the end of their rate's clock");
            }
            *read = true;
        }
        Ok(())
    }

    /// The latest `limit` stored fights, newest first, or `None` when
    /// nothing changed since the list whose revision is `known`. A fight is
    /// stored a few seconds after its end.
    pub fn fights(
        &self,
        limit: usize,
        known: Option<&str>,
    ) -> Result<Option<FightList>, EngineError> {
        self.import_fight_logs()?;
        fights::list(&self.store, limit, known)
    }

    /// One stored fight with its whole timeline.
    pub fn fight(&self, id: i64) -> Result<FightDetail, EngineError> {
        fights::detail(
            &self.store,
            &self.recordings_dir(),
            self.video_keep_days(),
            id,
        )
    }

    /// The video a stored fight is on, when there is one.
    pub fn fight_video(&self, id: i64) -> Result<Option<PathBuf>, EngineError> {
        fights::video(&self.store, &self.recordings_dir(), id)
    }

    /// Make a fight's video ready to send: an MP4, and a small copy next to
    /// it; see [`crate::share`]. Takes as long as the video does when the
    /// copy is not there yet.
    pub fn share_fight_video(&self, id: i64) -> Result<Shared, EngineError> {
        let video = self.fight_video(id)?.ok_or_else(|| {
            EngineError::Video(
                "this fight's video is not in the recordings folder any more".to_owned(),
            )
        })?;
        // The recorder turns its file into an MP4 itself when it is done.
        let recording = self.status().recording;
        if recording.is_some_and(|name| {
            Some(share::stem(&name)) == video.file_stem().and_then(|stem| stem.to_str())
        }) {
            return Err(EngineError::Video(
                "this video is still being recorded".to_owned(),
            ));
        }
        let ffmpeg = recorder::find_ffmpeg()
            .ok_or_else(|| EngineError::Video("ffmpeg was not found on PATH".to_owned()))?;
        share::share_video(&ffmpeg, &video).map_err(EngineError::Video)
    }

    /// Read a stored fight's hits and skill calls again from its capture, or
    /// every fight's with `None`; see [`crate::fights`].
    pub fn reread_fights(&self, id: Option<i64>) -> Result<RereadReport, EngineError> {
        self.import_fight_logs()?;
        let names = Names::load(&self.config.data_dir)?;
        fights::reread(&self.store, &names, id)
    }

    /// The game's window, or `None` while the game has none. Found by
    /// listing windows; the game's process is not opened.
    pub fn game_window(&self) -> Option<nte_capture::window::WindowId> {
        #[cfg(windows)]
        {
            let pids = nte_capture::process::pids_by_name(&self.config.process_names).ok()?;
            nte_capture::window::find_window(&pids, recorder::GAME_WINDOW_CLASS)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// The monitor the game's window is on, or `None` while the game has no
    /// window. Found by listing windows; the game's process is not opened.
    pub fn game_monitor(&self) -> Option<nte_capture::window::ScreenRect> {
        #[cfg(windows)]
        {
            let pids = nte_capture::process::pids_by_name(&self.config.process_names).ok()?;
            if pids.is_empty() {
                return None;
            }
            nte_capture::window::monitor_of_window(&pids, recorder::GAME_WINDOW_CLASS)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    fn lock_worker(&self) -> MutexGuard<'_, Option<Worker>> {
        self.worker.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lock the worker slot, first cleaning up a capture thread that ended on its own.
    fn idle_or_running_slot(&self) -> MutexGuard<'_, Option<Worker>> {
        let mut slot = self.lock_worker();
        if let Some(finished) = slot.take_if(|worker| worker.handle.is_finished()) {
            self.finalize(finished);
        }
        slot
    }

    /// Stop the thread (if still running), close its session and return to idle.
    fn finalize(&self, worker: Worker) {
        worker.stop.store(true, Ordering::Relaxed);
        let outcome = worker.handle.join().unwrap_or_else(|_| Outcome {
            error: Some("the capture thread panicked".to_owned()),
            ..Outcome::default()
        });
        if let Err(e) = self.store.finish_session(
            worker.session_id,
            clock::now_us(),
            outcome.packets,
            outcome.bytes,
        ) {
            tracing::error!(
                "could not record the end of session {}: {e}",
                worker.session_id
            );
        }
        if outcome.pulls_saved {
            if let Err(e) = self.store.mark_pulls_imported(worker.session_id) {
                tracing::warn!("could not mark session {} read: {e}", worker.session_id);
            }
        }
        let mut inner = state::lock(&self.shared);
        inner.mode = Mode::Idle;
        if let Some(error) = outcome.error {
            tracing::warn!("capture stopped: {error}");
            inner.last_error = Some(error);
        }
    }

    pub fn status(&self) -> Status {
        drop(self.idle_or_running_slot());
        state::lock(&self.shared).status()
    }

    /// The stored drift reports, the one seen last first: where the game's
    /// traffic did not match what Kantei knows. See [`crate::drift`].
    pub fn drift_reports(&self) -> Result<Vec<DriftReport>, EngineError> {
        Ok(self
            .store
            .drift_reports()?
            .into_iter()
            .map(DriftReport::from)
            .collect())
    }

    /// Store drift reports read from a capture file, as a live capture
    /// stores its own.
    pub fn keep_drift(&self, reports: &[DriftReport]) -> Result<(), EngineError> {
        let rows: Vec<nte_store::NewDrift> = reports
            .iter()
            .map(|report| nte_store::NewDrift {
                kind: report.kind.clone(),
                key: report.key.clone(),
                kantei_version: report.kantei_version.clone(),
                game_data_version: report.game_data_version.clone(),
                game_version: report.game_version.clone(),
                expected: report.expected.clone(),
                came: report.came.clone(),
                count: report.count,
                first_seen_us: report.first_seen_us,
                last_seen_us: report.last_seen_us,
                session_id: report.session_id,
                sample: report.sample.clone(),
            })
            .collect();
        Ok(self.store.record_drift(&rows)?)
    }

    /// Start capturing from the network. Needs administrator rights.
    #[cfg(windows)]
    pub fn start_live(&self, options: LiveOptions) -> Result<Status, EngineError> {
        use nte_capture::live::{default_local_ipv4, RawSocketCapture};
        use nte_capture::pcap::PcapWriter;
        use nte_capture::process::ProcessFilter;

        let mut slot = self.idle_or_running_slot();
        if slot.is_some() {
            return Err(EngineError::Busy);
        }

        let local_ip = match self.config.local_ip {
            Some(ip) => ip,
            None => default_local_ipv4().map_err(CaptureError::NoLocalAddress)?,
        };
        let capture = RawSocketCapture::open(local_ip)?;

        let started_at_us = clock::now_us();
        let directory = self.config.data_dir.join("captures");
        fs::create_dir_all(&directory)?;
        let path = directory.join(format!("nte-{}.pcap", clock::file_stamp(started_at_us)));
        let writer = PcapWriter::new(io::BufWriter::new(File::create(&path)?))?;
        let source = path.to_string_lossy().into_owned();
        let session_id = self.store.create_session(started_at_us, &source)?;

        // The app may have been restarted while the game runs: take up the
        // location the last capture of this game process ended with.
        let carried = nte_capture::process::pids_by_name(&self.config.process_names)
            .ok()
            .and_then(|pids| location::recall(&self.store, &pids));

        {
            let mut inner = state::lock(&self.shared);
            inner.reset();
            inner.location = carried.clone();
            inner.mode = Mode::Live;
            inner.session_id = Some(session_id);
            inner.source = Some(source);
            inner.local_ip = Some(local_ip);
            inner.filtering = !options.capture_all;
            inner.started_at_us = Some(started_at_us);
        }

        let filter =
            (!options.capture_all).then(|| ProcessFilter::new(self.config.process_names.clone()));
        let stop = Arc::new(AtomicBool::new(false));
        let spawned = std::thread::Builder::new()
            .name("nte-capture".to_owned())
            .spawn({
                let shared = Arc::clone(&self.shared);
                let stop = Arc::clone(&stop);
                let store = Arc::clone(&self.store);
                let recorder = recorder::FightRecorder::new(
                    Arc::clone(&self.record_fights),
                    self.recordings_dir(),
                    Box::new(recorder::FfmpegScreen::new(
                        self.config.process_names.clone(),
                    )),
                );
                let names = Names::load(&self.config.data_dir).unwrap_or_else(|error| {
                    tracing::warn!(%error, "names.json of the data folder not read: built-in names");
                    Names::builtin()
                });
                let check_framing = filter.is_some();
                let readers = crate::worker::Readers {
                    store,
                    session_id,
                    recorder,
                    carried,
                    log: Arc::clone(&self.combat_log),
                    names,
                    check_framing,
                };
                move || crate::worker::run(capture, writer, shared, stop, filter, readers)
            });
        let handle = match spawned {
            Ok(handle) => handle,
            Err(e) => {
                let _ = self.store.finish_session(session_id, clock::now_us(), 0, 0);
                state::lock(&self.shared).mode = Mode::Idle;
                return Err(e.into());
            }
        };
        *slot = Some(Worker {
            stop,
            handle,
            session_id,
        });
        tracing::info!(%local_ip, session_id, "live capture started");
        Ok(state::lock(&self.shared).status())
    }

    /// Start capturing from the network (not available on this platform).
    #[cfg(not(windows))]
    pub fn start_live(&self, _options: LiveOptions) -> Result<Status, EngineError> {
        Err(CaptureError::Unsupported.into())
    }

    /// Stop the live capture, if any. Loaded packets stay available.
    pub fn stop(&self) -> Status {
        let mut slot = self.lock_worker();
        if let Some(worker) = slot.take() {
            self.finalize(worker);
        }
        state::lock(&self.shared).status()
    }

    /// Stop for good: the capture ends and automatic capture starts no other.
    /// For use when the app is closing.
    pub fn shut_down(&self) -> Status {
        self.lock_auto().1.closing = true;
        self.stop()
    }

    fn lock_auto(&self) -> MutexGuard<'_, (bool, Auto)> {
        self.auto.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether "capture while the game runs" is switched on.
    pub fn auto_capture_enabled(&self) -> bool {
        self.lock_auto().0
    }

    /// Switch "capture while the game runs" on or off. The choice is kept in
    /// the database, so it holds the next time the app starts.
    pub fn set_auto_capture(&self, enabled: bool) -> Result<AutoCaptureStatus, EngineError> {
        self.store
            .set_setting(AUTO_CAPTURE_SETTING, if enabled { "1" } else { "0" })?;
        self.lock_auto().0 = enabled;
        Ok(self.auto_tick())
    }

    /// Look at the machine and apply the automatic-capture rules: start a
    /// capture when the game appears, stop it when the game is gone (see
    /// [`crate::auto`]). A live capture, automatic or not, is also kept on the
    /// network connection in use (see [`crate::follow`]). Meant to be called every couple of seconds; cheap
    /// when there is nothing to do.
    pub fn auto_tick(&self) -> AutoCaptureStatus {
        let mut guard = self.lock_auto();
        let (enabled, auto) = &mut *guard;
        #[cfg(windows)]
        if !auto.closing {
            if let Some((from, to)) = self.follow_network() {
                auto.moved(from, to);
            }
        }
        let mut look = self.look(*enabled);
        match auto.decide(look) {
            Action::Nothing => {}
            Action::Start => match self.start_live(LiveOptions::default()) {
                Ok(status) => {
                    if let Some(session) = status.session_id {
                        auto.started(session);
                    }
                    tracing::info!("the game is running: capture started automatically");
                }
                // The user started one in the same moment; theirs stands.
                Err(EngineError::Busy) => {}
                Err(e) => {
                    tracing::warn!("automatic capture could not start: {e}");
                    auto.start_failed(look.now_us, e.to_string());
                }
            },
            Action::Stop => {
                self.stop();
                tracing::info!("the game has exited: automatic capture stopped");
            }
        }
        look = self.look(*enabled);
        auto.status(look)
    }

    /// When the live capture has gone quiet because connections now leave from
    /// another address, end it and start one there. Returns the sessions the
    /// capture moved from and to.
    #[cfg(windows)]
    fn follow_network(&self) -> Option<(i64, i64)> {
        use nte_capture::live::{default_local_ipv4, RawSocketCapture};

        if self.config.local_ip.is_some() {
            return None;
        }
        let (from, on, filtering, started_at_us, last_packet_us) = {
            let inner = state::lock(&self.shared);
            if inner.mode != Mode::Live {
                return None;
            }
            (
                inner.session_id?,
                inner.local_ip?,
                inner.filtering,
                inner.started_at_us?,
                inner.stats.last_ts_us,
            )
        };
        let to_ip = crate::follow::Listening {
            now_us: clock::now_us(),
            started_at_us,
            last_packet_us,
            on,
            route: default_local_ipv4().ok(),
        }
        .moved_to()?;
        // Give nothing up before the new address is known to work.
        if let Err(e) = RawSocketCapture::open(to_ip) {
            tracing::debug!("cannot capture on {to_ip} yet: {e}");
            return None;
        }
        // The user may have stopped the capture in the same moment.
        let worker = self
            .lock_worker()
            .take_if(|worker| worker.session_id == from)?;
        tracing::info!(from = %on, to = %to_ip, "the network connection changed: moving the capture");
        self.finalize(worker);
        match self.start_live(LiveOptions {
            capture_all: !filtering,
        }) {
            Ok(status) => status.session_id.map(|to| (from, to)),
            Err(e) => {
                tracing::warn!("the capture could not move to {to_ip}: {e}");
                state::lock(&self.shared).last_error =
                    Some(format!("the network changed and the capture stopped: {e}"));
                None
            }
        }
    }

    fn look(&self, enabled: bool) -> Look {
        let status = self.status();
        let live = status.mode == Mode::Live;
        Look {
            now_us: clock::now_us(),
            enabled,
            can_capture: crate::is_elevated(),
            // Looking costs a process listing; skip it while the setting is off.
            game_running: enabled && self.game_running(),
            live_session: status.session_id.filter(|_| live),
            ended_with_error: !live && status.last_error.is_some(),
        }
    }

    #[cfg(windows)]
    fn game_running(&self) -> bool {
        nte_capture::process::pids_by_name(&self.config.process_names)
            .is_ok_and(|pids| !pids.is_empty())
    }

    #[cfg(not(windows))]
    fn game_running(&self) -> bool {
        false
    }

    /// Replace the loaded packets with the contents of a pcap file.
    pub fn open_capture(&self, path: &Path) -> Result<Status, EngineError> {
        let mut reader = PcapReader::new(BufReader::new(File::open(path)?))?;
        let linktype = reader.linktype();
        let mut frames = Vec::new();
        while let Some(record) = reader.next_record()? {
            if let Some(frame) = record.ip_frame(linktype) {
                frames.push((record.ts_us, frame.to_vec()));
            }
        }
        self.load_frames(&frames, path.to_string_lossy().into_owned())
    }

    /// Replace the loaded packets with a recorded session.
    pub fn open_session(&self, id: i64) -> Result<Status, EngineError> {
        let session = self
            .store
            .session(id)?
            .ok_or(EngineError::UnknownSession(id))?;
        self.open_capture(Path::new(&session.pcap_path))
    }

    /// Replace the loaded packets with built-in synthetic data (see [`sample`]).
    pub fn load_sample(&self) -> Result<Status, EngineError> {
        self.load_frames(&sample::frames(), sample::SOURCE_NAME.to_owned())
    }

    fn load_frames(
        &self,
        frames: &[(i64, Vec<u8>)],
        source: String,
    ) -> Result<Status, EngineError> {
        // Holding the slot keeps a live capture from starting mid-load.
        let slot = self.idle_or_running_slot();
        if slot.is_some() {
            return Err(EngineError::Busy);
        }

        let datagrams: Vec<_> = frames
            .iter()
            .filter_map(|(ts_us, frame)| parse_ipv4(frame).ok().map(|d| (*ts_us, d)))
            .collect();
        let local_ip = infer_local_ip(datagrams.iter().map(|(_, d)| (*d.src.ip(), *d.dst.ip())));

        {
            let mut inner = state::lock(&self.shared);
            inner.reset();
            inner.source = Some(source);
            inner.local_ip = local_ip;
            inner.started_at_us = datagrams.first().map(|(ts_us, _)| *ts_us);
        }
        let local_ip = local_ip.unwrap_or(Ipv4Addr::UNSPECIFIED);
        for (ts_us, datagram) in &datagrams {
            state::ingest(&self.shared, *ts_us, datagram, local_ip);
        }
        Ok(state::lock(&self.shared).status())
    }

    /// Current status and statistics plus up to `limit` packets newer than `after`.
    /// Pass `after: None` to start from the oldest packet in memory.
    pub fn poll(&self, after: Option<u64>, limit: usize) -> PollResult {
        drop(self.idle_or_running_slot());
        let inner = state::lock(&self.shared);
        let now_second = clock::now_us().div_euclid(1_000_000);
        let end_second = match inner.mode {
            Mode::Live => now_second,
            Mode::Idle => inner.stats.last_second().unwrap_or(now_second),
        };
        let (packets, has_more) = inner.ring.since(after, limit);
        PollResult {
            epoch: inner.epoch,
            status: inner.status(),
            stats: inner.stats.snapshot(end_second),
            packets,
            first_id: inner.ring.first_id(),
            last_id: inner.ring.last_id(),
            has_more,
        }
    }

    /// Full contents of one packet still held in memory.
    pub fn packet(&self, id: u64) -> Option<PacketDetail> {
        let (summary, payload) = {
            let inner = state::lock(&self.shared);
            let stored = inner.ring.get(id)?;
            (stored.summary.clone(), stored.payload.clone())
        };
        let mut payload_hex = String::with_capacity(payload.len() * 2);
        for byte in payload.iter() {
            let _ = write!(payload_hex, "{byte:02x}");
        }
        Some(PacketDetail {
            summary,
            payload_hex,
            fstrings: scan::find_fstrings(&payload),
            ascii_runs: scan::find_ascii_runs(&payload, ASCII_RUN_MIN),
        })
    }

    /// Recorded capture sessions, newest first.
    pub fn sessions(&self) -> Result<Vec<SessionRow>, EngineError> {
        Ok(self.store.sessions()?)
    }

    /// Copy the pull history of captures not read yet into the database.
    ///
    /// A live capture stores its pages itself as they arrive; this covers
    /// captures recorded before that existed, captures whose recorder died,
    /// and ones being recorded by another process right now.
    fn import_pending_pulls(&self) -> Result<(), EngineError> {
        let own_live = {
            let inner = state::lock(&self.shared);
            (inner.mode == Mode::Live)
                .then_some(inner.session_id)
                .flatten()
        };
        for session in self.store.sessions_awaiting_pull_import()? {
            if Some(session.id) == own_live {
                continue;
            }
            let finished = session.ended_at_us.is_some();
            let mut skipped = self.pulls_skipped.lock().unwrap_or_else(|e| e.into_inner());
            if skipped.contains(&session.id) {
                continue;
            }
            match read_history_events(Path::new(&session.pcap_path)) {
                Ok(events) => {
                    if !events.is_empty() {
                        // One capture, one set of snapshots.
                        let mut snapshots = Snapshots::default();
                        pull_cache::store_events(&self.store, &mut snapshots, events)?;
                    }
                    if finished {
                        self.store.mark_pulls_imported(session.id)?;
                    } else {
                        // Still being written, or abandoned: once is enough.
                        skipped.insert(session.id);
                    }
                }
                Err(error) => {
                    // A capture whose file was moved or damaged is not fatal.
                    tracing::debug!("no pull history from {}: {error}", session.pcap_path);
                    skipped.insert(session.id);
                }
            }
        }
        Ok(())
    }

    /// Read every recorded capture again for pull history, oldest first.
    /// For use after the app learns to read more from the same traffic.
    pub fn rescan_pulls(&self) -> Result<(), EngineError> {
        self.store.reset_pull_imports()?;
        self.pulls_skipped
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.import_pending_pulls()
    }

    /// Pull history, with the pity counts derived from it.
    ///
    /// With `session: None` this is the history stored across all captures
    /// (reading in any capture not seen yet first). With a session id it is
    /// the pages of that one capture, as they were.
    pub fn pull_report(&self, session: Option<i64>) -> Result<PullReport, EngineError> {
        let names = Names::load(&self.config.data_dir)?;
        let Some(id) = session else {
            self.import_pending_pulls()?;
            let boards = self.store.pull_boards()?;
            let game_boards = game_boards(self.store.board_states()?, &boards);
            let mut history = history_from_boards(boards, &names);
            mark_rolls_before_history(&mut history.summaries, &game_boards);
            return Ok(PullReport {
                session_id: None,
                source: None,
                captured_at_us: None,
                game_boards,
                history,
                rules: PULL_RULES,
            });
        };
        let session = self
            .store
            .session(id)?
            .ok_or(EngineError::UnknownSession(id))?;
        Ok(PullReport {
            session_id: Some(session.id),
            history: read_pull_history(Path::new(&session.pcap_path), &names)?,
            source: Some(session.pcap_path),
            captured_at_us: Some(session.started_at_us),
            game_boards: Vec::new(),
            rules: PULL_RULES,
        })
    }
}

/// Pull history together with where it was read from.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PullReport {
    /// The one capture the history was read from; `None` for the history
    /// stored across captures.
    pub session_id: Option<i64>,
    /// Path of that capture's pcap file.
    pub source: Option<String>,
    /// When that capture started, microseconds since the Unix epoch.
    pub captured_at_us: Option<i64>,
    pub history: PullHistory,
    /// The game's own counters per kind of board, from the latest login a
    /// capture saw. Empty for the pages of one capture.
    pub game_boards: Vec<GameBoard>,
    pub rules: PullRules,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Guess which address is "this machine" in a recorded capture: the one that
/// takes part in the most packets. Ties go to non-public addresses.
pub(crate) fn infer_local_ip(
    pairs: impl Iterator<Item = (Ipv4Addr, Ipv4Addr)>,
) -> Option<Ipv4Addr> {
    let mut counts: HashMap<Ipv4Addr, usize> = HashMap::new();
    for (src, dst) in pairs {
        *counts.entry(src).or_default() += 1;
        if dst != src {
            *counts.entry(dst).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(ip, count)| {
            let local_looking = ip.is_private() || ip.is_loopback() || ip.is_link_local();
            (*count, local_looking, std::cmp::Reverse(*ip))
        })
        .map(|(ip, _)| ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nte_capture::{Direction, Transport};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("nte-engine-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn engine(dir: &TempDir) -> Engine {
        Engine::new(EngineConfig::new(dir.0.clone())).unwrap()
    }

    #[test]
    fn auto_capture_setting_is_kept_and_starts_nothing_without_the_game() {
        use crate::auto::AutoState;

        let dir = TempDir::new("auto");
        let mut config = EngineConfig::new(dir.0.clone());
        // Never the real game: this test must not start a capture.
        config.process_names = vec!["definitely-not-running.exe".to_owned()];
        {
            let engine = Engine::new(config.clone()).unwrap();
            assert_eq!(engine.auto_tick().state, AutoState::Off);
            let status = engine.set_auto_capture(true).unwrap();
            let expected = if crate::is_elevated() {
                AutoState::WaitingForGame
            } else {
                AutoState::NeedsAdmin
            };
            assert_eq!((status.enabled, status.state), (true, expected));
            assert_eq!(engine.status().mode, Mode::Idle);
        }
        let engine = Engine::new(config).unwrap();
        assert!(engine.auto_capture_enabled());
        assert!(!engine.set_auto_capture(false).unwrap().enabled);
        assert_eq!(engine.shut_down().mode, Mode::Idle);
    }

    #[test]
    fn starts_idle_and_empty() {
        let dir = TempDir::new("idle");
        let engine = engine(&dir);
        let poll = engine.poll(None, 100);
        assert_eq!(poll.status.mode, Mode::Idle);
        assert_eq!(poll.epoch, 0);
        assert!(poll.packets.is_empty());
        assert_eq!((poll.first_id, poll.last_id), (None, None));
        assert!(engine.sessions().unwrap().is_empty());
        assert!(engine.packet(1).is_none());
        assert_eq!(engine.stop().mode, Mode::Idle);
    }

    #[test]
    fn sample_loads_and_pages() {
        let dir = TempDir::new("sample");
        let engine = engine(&dir);
        let status = engine.load_sample().unwrap();
        assert_eq!(status.source.as_deref(), Some(sample::SOURCE_NAME));
        assert_eq!(status.local_ip.as_deref(), Some("192.168.1.50"));

        let mut after = None;
        let mut seen = Vec::new();
        loop {
            let poll = engine.poll(after, 500);
            assert_eq!(poll.epoch, 1);
            seen.extend(poll.packets);
            after = seen.last().map(|p: &crate::PacketSummary| p.id);
            if !poll.has_more {
                break;
            }
        }
        assert_eq!(seen.len(), sample::frames().len());
        assert!(seen.windows(2).all(|pair| pair[1].id == pair[0].id + 1));
        assert!(seen.iter().any(|p| p.direction == Direction::Outbound));
        assert!(seen.iter().any(|p| p.transport == Transport::Tcp));

        let request = seen
            .iter()
            .find(|p| p.label.is_some())
            .expect("sample contains a recognized request");
        assert_eq!(request.direction, Direction::Outbound);
        assert_eq!(request.remote, "203.0.113.10:20001");

        let with_string = seen
            .iter()
            .find(|p| p.strings.iter().any(|s| s == "CardPool_NewRole"))
            .expect("sample contains a bit-shifted string");
        let detail = engine.packet(with_string.id).unwrap();
        assert_eq!(detail.payload_hex.len(), with_string.len as usize * 2);
        assert!(detail.fstrings.iter().any(|f| f.text == "CardPool_NewRole"));

        let stats = engine.poll(after, 0).stats;
        assert_eq!(stats.packets_in + stats.packets_out, seen.len() as u64);
        assert_eq!(stats.series.len(), 60);
        assert!(stats.series.iter().any(|bucket| bucket.packets_in > 0));
        assert!(stats.flow_count >= 2);
    }

    #[test]
    fn pcap_round_trip_matches_sample() {
        let dir = TempDir::new("pcap");
        let engine = engine(&dir);
        let path = dir.0.join("sample.pcap");
        let written = sample::write_pcap(&path, &[]).unwrap();

        engine.load_sample().unwrap();
        let from_memory = engine.poll(None, usize::MAX).packets;
        engine.open_capture(&path).unwrap();
        let reloaded = engine.poll(None, usize::MAX);
        assert_eq!(reloaded.epoch, 2);
        assert_eq!(reloaded.packets.len(), written);
        assert_eq!(reloaded.packets, from_memory);
        assert_eq!(reloaded.status.source.as_deref(), path.to_str());
    }

    #[test]
    fn bad_inputs_are_errors() {
        let dir = TempDir::new("errors");
        let engine = engine(&dir);
        assert!(matches!(
            engine.open_session(42),
            Err(EngineError::UnknownSession(42))
        ));
        assert!(matches!(
            engine.open_capture(&dir.0.join("missing.pcap")),
            Err(EngineError::Io(_))
        ));
        let garbage = dir.0.join("garbage.pcap");
        fs::write(&garbage, [0x42u8; 64]).unwrap();
        assert!(matches!(
            engine.open_capture(&garbage),
            Err(EngineError::Pcap(_))
        ));
        // A failed load leaves the engine untouched.
        assert_eq!(engine.poll(None, 1).epoch, 0);
    }

    /// A capture file of the history screen being opened: the entry count
    /// (one), then the only page, holding one S-rank character.
    fn write_pull_capture(path: &Path) {
        use std::net::SocketAddrV4;

        use nte_capture::packet::build_udp_ipv4;
        use nte_capture::pcap::PcapWriter;
        use nte_protocol::boards::{synth_board_states, BoardState};
        use nte_protocol::known::{synth_pull_count_reply, synth_pull_count_request};
        use nte_protocol::pulls::{synth_pull_page, PullPage, PullRecord};

        let page = PullPage {
            page: Some(1),
            selector: Some(8),
            records: vec![PullRecord {
                roll: 4,
                reward: "1078".to_owned(),
                items: vec!["1078".to_owned()],
                pool: "CardPool_Character".to_owned(),
                banner: "Lottery_Exe".to_owned(),
                ticks: 621_355_968_000_000_000 + 1_798_128_939_105 * 10_000,
            }],
        };
        let board = |name: &str, pool: &str, since_top, total_rolls| BoardState {
            board: name.to_owned(),
            map_type: "EMonopolyMapType::EMMT_Base_Map".to_owned(),
            map_id: "38".to_owned(),
            side_path: "EMonopolySidePathType::EMSPT_None".to_owned(),
            pool: pool.to_owned(),
            rolls_since_top: since_top,
            total_rolls,
            gift_progress: total_rolls % 10,
            total_rolls_again: total_rolls,
            flag: 0,
            unknown: 281,
        };
        let login = [
            board("Lottery_Permanent", "CardPool_NewRole", 40, 529),
            board("Lottery_Nanali", "CardPool_Character", 0, 3046),
        ];
        let server = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 10), 30_000);
        let client = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 50), 51_000);
        let frames = [
            build_udp_ipv4(server, client, &synth_board_states(&login, 6)),
            build_udp_ipv4(client, server, &synth_pull_count_request(8)),
            build_udp_ipv4(server, client, &synth_pull_count_reply(8, 1)),
            build_udp_ipv4(server, client, &synth_pull_page(&page, 3)),
        ];
        let mut writer = PcapWriter::new(File::create(path).unwrap()).unwrap();
        for (index, frame) in frames.iter().enumerate() {
            writer.write_packet(1_000 + index as i64, frame).unwrap();
        }
        writer.flush().unwrap();
    }

    #[test]
    fn pull_report_stores_the_history_found_in_captures() {
        let dir = TempDir::new("pulls");
        let engine = engine(&dir);
        let empty = engine.pull_report(None).unwrap();
        assert_eq!(empty.session_id, None);
        assert!(empty.history.entries.is_empty());

        let with_pulls = dir.0.join("pulls.pcap");
        write_pull_capture(&with_pulls);
        let without = dir.0.join("sample.pcap");
        sample::write_pcap(&without, &[]).unwrap();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        let old = engine.store.create_session(1, &path(&with_pulls)).unwrap();
        engine.store.finish_session(old, 2, 3, 300).unwrap();
        let newer = engine.store.create_session(3, &path(&without)).unwrap();
        // A capture whose file is gone is skipped, not an error.
        let moved = engine
            .store
            .create_session(4, &path(&dir.0.join("moved.pcap")))
            .unwrap();
        engine.store.finish_session(moved, 5, 0, 0).unwrap();

        let report = engine.pull_report(None).unwrap();
        assert_eq!((report.session_id, report.source.as_deref()), (None, None));
        assert_eq!(report.rules.guarantee, 90);
        assert_eq!(report.history.entries.len(), 1);
        let entry = &report.history.entries[0];
        assert_eq!(entry.name.as_deref(), Some("Nitsa"));
        assert_eq!(entry.banner_name.as_deref(), Some("Offline Equations"));
        assert_eq!(
            (entry.page, entry.slot, entry.gap_before),
            (Some(1), 1, false)
        );
        let summary = &report.history.summaries[0];
        // The page was short and the game counts one page: this is everything.
        assert_eq!((summary.in_game_pages, summary.last_page), (Some(1), None));
        assert_eq!(summary.synced_at_us, Some(1_003));
        // The counters sent at login: the limited boards first, matched to
        // the stored history by the pool its entries name.
        let game: Vec<_> = report
            .game_boards
            .iter()
            .map(|board| {
                (
                    board.label.as_str(),
                    board.selector,
                    board.rolls_since_s,
                    board.rolls_since_points_gift,
                    board.total_rolls,
                    board.seen_at_us,
                )
            })
            .collect();
        assert_eq!(
            game,
            [
                ("Limited boards", Some(8), 0, 6, 3046, 1_000),
                ("Permanent board", None, 40, 9, 529, 1_000),
            ]
        );
        assert_eq!(
            (summary.rolls_since_s, summary.rolls_since_s_open),
            (0, false)
        );
        assert_eq!(summary.s_characters[0].rolls, 1);
        // The game counts 3046 rolls and the history holds one, so that
        // stretch began before the history does.
        assert!(summary.s_characters[0].open);

        // A finished capture is read once; an unfinished one stays listed in
        // case its recorder is still writing.
        let waiting: Vec<i64> = engine
            .store
            .sessions_awaiting_pull_import()
            .unwrap()
            .iter()
            .map(|session| session.id)
            .collect();
        assert_eq!(waiting, [newer, moved]);

        // Reading every capture again adds nothing to what is stored.
        engine.rescan_pulls().unwrap();
        let again = engine.pull_report(None).unwrap();
        assert_eq!(again.history.entries, report.history.entries);
        assert_eq!(again.history.summaries, report.history.summaries);
        assert_eq!(again.game_boards, report.game_boards);

        // The stored history outlives the capture file and the engine.
        fs::remove_file(&with_pulls).unwrap();
        let reopened = Engine::new(EngineConfig::new(dir.0.clone())).unwrap();
        let stored = reopened.pull_report(None).unwrap();
        assert_eq!(stored.history.entries, report.history.entries);

        let chosen = engine.pull_report(Some(newer)).unwrap();
        assert_eq!(chosen.session_id, Some(newer));
        assert_eq!(chosen.captured_at_us, Some(3));
        assert!(chosen.game_boards.is_empty());
        assert!(chosen.history.entries.is_empty());
        assert!(matches!(
            engine.pull_report(Some(99)),
            Err(EngineError::UnknownSession(99))
        ));
    }

    #[test]
    fn infers_the_local_address() {
        let local = Ipv4Addr::new(192, 168, 1, 50);
        let a = Ipv4Addr::new(203, 0, 113, 1);
        let b = Ipv4Addr::new(203, 0, 113, 2);
        assert_eq!(
            infer_local_ip([(local, a), (b, local), (local, b)].into_iter()),
            Some(local)
        );
        // One flow only: both ends appear equally often, prefer the private one.
        assert_eq!(
            infer_local_ip([(a, local), (local, a)].into_iter()),
            Some(local)
        );
        assert_eq!(infer_local_ip(std::iter::empty()), None);
    }

    /// Opening a raw socket needs administrator rights; without them the engine
    /// must refuse cleanly and stay idle.
    #[cfg(windows)]
    #[test]
    fn live_capture_requires_elevation_or_runs() {
        let dir = TempDir::new("live");
        let engine = engine(&dir);
        match engine.start_live(LiveOptions::default()) {
            Ok(status) => {
                assert!(crate::is_elevated());
                assert_eq!(status.mode, Mode::Live);
                assert!(matches!(
                    engine.start_live(LiveOptions::default()),
                    Err(EngineError::Busy)
                ));
                assert!(matches!(engine.load_sample(), Err(EngineError::Busy)));
                assert_eq!(engine.stop().mode, Mode::Idle);
                let sessions = engine.sessions().unwrap();
                assert_eq!(sessions.len(), 1);
                assert!(sessions[0].ended_at_us.is_some());
                assert!(Path::new(&sessions[0].pcap_path).exists());
            }
            Err(EngineError::Capture(CaptureError::NotElevated)) => {
                assert!(!crate::is_elevated());
                assert_eq!(engine.status().mode, Mode::Idle);
                assert!(engine.sessions().unwrap().is_empty());
            }
            // Machines without an IPv4 route (some CI sandboxes) cannot capture at all.
            Err(EngineError::Capture(CaptureError::NoLocalAddress(_))) => {}
            Err(other) => panic!("unexpected error: {other}"),
        }
    }
}
