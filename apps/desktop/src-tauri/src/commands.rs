//! Commands callable from the web UI. Mirror any change in
//! `apps/desktop/src/lib/backend.ts`.
//!
//! All commands are marked `async` so they run on Tauri's thread pool instead
//! of the main (window event) thread.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nte_engine::{
    diagnose, AutoCaptureStatus, CombatLogView, Diagnostics, DriftReport, Engine, FightDetail,
    FightList, LiveOptions, OverlaySettings, PacketDetail, PollResult, PullReport, RecorderStatus,
    RereadReport, SessionRow, Status,
};
use serde::Serialize;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::autostart::{self, AutostartStatus};
use crate::elevation;
use crate::overlay::{Drag, OverlayState};
use crate::test_mode;

/// Most packets returned by one `poll` call.
const MAX_POLL_PACKETS: usize = 5_000;

/// How long a look at the startup task is reused. Looking runs a Windows
/// tool, and the UI asks for app information every few seconds.
const AUTOSTART_FRESH_FOR: Duration = Duration::from_secs(60);

pub struct AppState {
    pub engine: Engine,
    /// The last look at the startup task, and when it was taken.
    pub autostart: Mutex<Option<(Instant, AutostartStatus)>>,
    /// What the overlay loop knows: see `overlay::tick`.
    pub overlay: Mutex<OverlayState>,
    /// This is the test app: see [`test_mode`].
    pub test: bool,
}

impl AppState {
    pub fn new(engine: Engine, test: bool) -> Self {
        let overlay = OverlayState::new(engine.overlay_settings().enabled);
        Self {
            engine,
            autostart: Mutex::new(None),
            overlay: Mutex::new(overlay),
            test,
        }
    }

    /// For the commands that reach outside the data folder.
    fn not_in_test(&self) -> CommandResult<()> {
        if self.test {
            Err(test_mode::REFUSED.to_owned())
        } else {
            Ok(())
        }
    }

    fn autostart(&self) -> AutostartStatus {
        let mut cached = self.autostart.lock().unwrap_or_else(|e| e.into_inner());
        match &*cached {
            Some((taken, status)) if taken.elapsed() < AUTOSTART_FRESH_FOR => status.clone(),
            _ => {
                let status = autostart::status();
                *cached = Some((Instant::now(), status.clone()));
                status
            }
        }
    }

    fn forget_autostart(&self) {
        *self.autostart.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn info(&self) -> AppInfo {
        AppInfo {
            version: env!("CARGO_PKG_VERSION"),
            data_dir: self.engine.data_dir().to_string_lossy().into_owned(),
            diagnostics: diagnose(self.engine.process_names()),
            auto_capture: self.engine.auto_tick(),
            autostart: self.autostart(),
            recorder: self.engine.recorder_status(),
            overlay: self.engine.overlay_settings(),
            drift: self
                .engine
                .drift_reports()
                .map_err(|error| tracing::warn!("could not read the drift reports: {error}"))
                .ok(),
        }
    }
}

type CommandResult<T> = Result<T, String>;

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    data_dir: String,
    diagnostics: Diagnostics,
    /// "Capture while the game runs": the setting and where it stands.
    auto_capture: AutoCaptureStatus,
    /// "Start with Windows": whether the startup task exists.
    autostart: AutostartStatus,
    /// "Record fights": the setting and what it needs.
    recorder: RecorderStatus,
    /// The overlay's settings.
    overlay: OverlaySettings,
    /// Where the game's traffic did not match what Kantei knows, the
    /// report seen last first. `None` when the database could not be read;
    /// the log says why.
    drift: Option<Vec<DriftReport>>,
}

#[tauri::command(async)]
pub fn app_info(state: State<'_, AppState>) -> CommandResult<AppInfo> {
    Ok(state.info())
}

/// Switch "capture while the game runs" on or off.
#[tauri::command(async)]
pub fn set_auto_capture(state: State<'_, AppState>, enabled: bool) -> CommandResult<AppInfo> {
    state.engine.set_auto_capture(enabled).map_err(message)?;
    Ok(state.info())
}

/// Switch "record fights" on or off.
#[tauri::command(async)]
pub fn set_record_fights(state: State<'_, AppState>, enabled: bool) -> CommandResult<AppInfo> {
    state.engine.set_record_fights(enabled).map_err(message)?;
    Ok(state.info())
}

/// Choose how many days a fight's video is kept; `None` keeps every video.
#[tauri::command(async)]
pub fn set_video_keep_days(
    state: State<'_, AppState>,
    days: Option<u32>,
) -> CommandResult<AppInfo> {
    state.engine.set_video_keep_days(days).map_err(message)?;
    Ok(state.info())
}

/// Lock a fight, so the clean-up keeps its video, or unlock it.
#[tauri::command(async)]
pub fn set_fight_locked(
    state: State<'_, AppState>,
    id: i64,
    locked: bool,
) -> CommandResult<FightDetail> {
    state.engine.set_fight_locked(id, locked).map_err(message)
}

/// Create or remove the task that starts the app at sign-in. Needs
/// administrator rights.
#[tauri::command(async)]
pub fn set_autostart(state: State<'_, AppState>, enabled: bool) -> CommandResult<AppInfo> {
    state.not_in_test()?;
    let result = autostart::set(enabled);
    state.forget_autostart();
    result?;
    Ok(state.info())
}

#[tauri::command(async)]
pub fn start_capture(state: State<'_, AppState>, capture_all: bool) -> CommandResult<Status> {
    state.not_in_test()?;
    state
        .engine
        .start_live(LiveOptions { capture_all })
        .map_err(message)
}

#[tauri::command(async)]
pub fn stop_capture(state: State<'_, AppState>) -> CommandResult<Status> {
    Ok(state.engine.stop())
}

#[tauri::command(async)]
pub fn poll(
    state: State<'_, AppState>,
    after: Option<u64>,
    limit: usize,
) -> CommandResult<PollResult> {
    Ok(state.engine.poll(after, limit.min(MAX_POLL_PACKETS)))
}

#[tauri::command(async)]
pub fn packet(state: State<'_, AppState>, id: u64) -> CommandResult<Option<PacketDetail>> {
    Ok(state.engine.packet(id))
}

#[tauri::command(async)]
pub fn sessions(state: State<'_, AppState>) -> CommandResult<Vec<SessionRow>> {
    state.engine.sessions().map_err(message)
}

#[tauri::command(async)]
pub fn open_session(state: State<'_, AppState>, id: i64) -> CommandResult<Status> {
    state.engine.open_session(id).map_err(message)
}

#[tauri::command(async)]
pub fn open_capture_file(state: State<'_, AppState>, path: String) -> CommandResult<Status> {
    state.engine.open_capture(Path::new(&path)).map_err(message)
}

/// Pull history from one recorded capture, or from the newest capture that
/// holds any when `session` is not given.
#[tauri::command(async)]
pub fn pull_report(state: State<'_, AppState>, session: Option<i64>) -> CommandResult<PullReport> {
    state.engine.pull_report(session).map_err(message)
}

/// The latest stored fights, newest first; null when nothing changed since
/// the list whose revision is `known`.
#[tauri::command(async)]
pub fn fights(
    state: State<'_, AppState>,
    limit: usize,
    known: Option<String>,
) -> CommandResult<Option<FightList>> {
    state
        .engine
        .fights(limit, known.as_deref())
        .map_err(message)
}

/// One stored fight with its whole timeline.
#[tauri::command(async)]
pub fn fight(state: State<'_, AppState>, id: i64) -> CommandResult<FightDetail> {
    state.engine.fight(id).map_err(message)
}

/// Read a stored fight's hits again from its capture, or every fight's.
#[tauri::command(async)]
pub fn reread_fights(state: State<'_, AppState>, id: Option<i64>) -> CommandResult<RereadReport> {
    state.engine.reread_fights(id).map_err(message)
}

/// Where a fight's video is, while the file is still there.
fn fight_video(state: &State<'_, AppState>, id: i64) -> CommandResult<std::path::PathBuf> {
    state
        .engine
        .fight_video(id)
        .map_err(message)?
        .ok_or_else(|| "this fight's video is not in the recordings folder any more".to_string())
}

/// Open a fight's video in the program Windows opens such files with.
#[tauri::command(async)]
pub fn open_fight_video(state: State<'_, AppState>, id: i64) -> CommandResult<()> {
    // Asking Explorer, not the player: the app runs as administrator, and a
    // player it started itself would too.
    std::process::Command::new("explorer.exe")
        .arg(fight_video(&state, id)?)
        .spawn()
        .map(drop)
        .map_err(|error| format!("could not open the video: {error}"))
}

/// What "Show in Explorer" did with a fight's video.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ShownVideo {
    /// File name of the small copy to send, when there is one.
    small: Option<String>,
    small_bytes: u64,
    /// The small copy was made now, not found.
    made: bool,
    /// Why there is no small copy; the video itself is shown then.
    problem: Option<String>,
}

/// Show a fight's video in its folder, to send it from there: the small
/// copy is made first when it is not there yet (as long as the video takes
/// to play, at most) and is the file selected.
#[tauri::command(async)]
pub fn show_fight_video(state: State<'_, AppState>, id: i64) -> CommandResult<ShownVideo> {
    let (select, shown) = match state.engine.share_fight_video(id) {
        Ok(shared) => {
            let name = shared
                .small
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            let shown = ShownVideo {
                small: name,
                small_bytes: shared.small_bytes,
                made: shared.made,
                problem: None,
            };
            (shared.small, shown)
        }
        // No copy: the video itself can still be shown.
        Err(error) => {
            let shown = ShownVideo {
                small: None,
                small_bytes: 0,
                made: false,
                problem: Some(error.to_string()),
            };
            (fight_video(&state, id)?, shown)
        }
    };
    // The path goes in an argument of its own: Explorer reads what follows
    // the comma, quotes included.
    std::process::Command::new("explorer.exe")
        .arg("/select,")
        .arg(select)
        .spawn()
        .map_err(|error| format!("could not show the video in Explorer: {error}"))?;
    Ok(shown)
}

#[tauri::command(async)]
pub fn load_sample(state: State<'_, AppState>) -> CommandResult<Status> {
    state.engine.load_sample().map_err(message)
}

/// Switch the overlay on or off. While on, it shows over the game's window
/// whenever that window is in front. The choice is kept for the next time
/// the app starts.
#[tauri::command(async)]
pub fn set_overlay(state: State<'_, AppState>, visible: bool) -> CommandResult<AppInfo> {
    state
        .engine
        .set_overlay_settings(OverlaySettings { enabled: visible })
        .map_err(message)?;
    state
        .overlay
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .enabled = visible;
    Ok(state.info())
}

/// Everything the overlay page draws.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "OverlayState")]
pub struct OverlayView {
    status: Status,
    log: CombatLogView,
    /// The overlay is over the game right now.
    shown: bool,
    /// Alt is held over the game: widgets can be dragged.
    movable: bool,
    /// The widget being dragged, and how far.
    drag: Option<Drag>,
    /// Now, on the clock the log's times are on.
    now_us: i64,
}

/// What the overlay page draws, asked many times a second.
#[tauri::command(async)]
pub fn overlay_state(state: State<'_, AppState>) -> CommandResult<OverlayView> {
    let (shown, movable, drag) = {
        let overlay = state.overlay.lock().unwrap_or_else(|e| e.into_inner());
        (overlay.shown(), overlay.movable(), overlay.drag())
    };
    Ok(OverlayView {
        status: state.engine.status(),
        log: state.engine.combat_log(),
        shown,
        movable,
        drag,
        now_us: nte_engine::now_us(),
    })
}

/// The overlay page says where its widgets are, so a press on one with Alt
/// held drags it: one rectangle `[x, y, width, height]` per widget, in the
/// page's own order and pixels, each `scale` physical pixels.
#[tauri::command(async)]
pub fn set_overlay_regions(
    state: State<'_, AppState>,
    regions: Vec<[f64; 4]>,
    scale: f64,
) -> CommandResult<()> {
    state
        .overlay
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_regions(&regions, scale);
    Ok(())
}

/// Leave the app for good. The window's close button only hides it while
/// automatic capture is on.
#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

/// Start an elevated copy of the app (Windows shows its UAC prompt) and quit this one.
#[tauri::command]
pub fn relaunch_elevated(app: AppHandle, state: State<'_, AppState>) -> CommandResult<()> {
    state.not_in_test()?;
    elevation::relaunch_as_admin().map_err(message)?;
    state.engine.shut_down();
    app.exit(0);
    Ok(())
}
