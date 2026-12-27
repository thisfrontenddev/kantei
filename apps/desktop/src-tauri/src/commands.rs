//! Commands callable from the web UI. Mirror any change in
//! `apps/desktop/src/lib/backend.ts`.
//!
//! All commands are marked `async` so they run on Tauri's thread pool instead
//! of the main (window event) thread.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nte_engine::{
    diagnose, AutoCaptureStatus, Diagnostics, Engine, LiveOptions, OverlaySettings, PacketDetail,
    PollResult, PullReport, RecorderStatus, SessionRow, Status,
};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::autostart::{self, AutostartStatus};
use crate::elevation;
use crate::overlay::{self, OverlayState};

/// Most packets returned by one `poll` call.
const MAX_POLL_PACKETS: usize = 5_000;

/// How long a look at the startup task is reused. Looking runs a Windows
/// tool, and the UI asks for app information every few seconds.
const AUTOSTART_FRESH_FOR: Duration = Duration::from_secs(60);

pub struct AppState {
    pub engine: Engine,
    /// The last look at the startup task, and when it was taken.
    pub autostart: Mutex<Option<(Instant, AutostartStatus)>>,
    /// What was last done with the overlay window.
    pub overlay: Mutex<OverlayState>,
}

impl AppState {
    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            autostart: Mutex::new(None),
            overlay: Mutex::new(OverlayState::default()),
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
        }
    }
}

type CommandResult<T> = Result<T, String>;

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize)]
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

/// Create or remove the task that starts the app at sign-in. Needs
/// administrator rights.
#[tauri::command(async)]
pub fn set_autostart(state: State<'_, AppState>, enabled: bool) -> CommandResult<AppInfo> {
    let result = autostart::set(enabled);
    state.forget_autostart();
    result?;
    Ok(state.info())
}

#[tauri::command(async)]
pub fn start_capture(state: State<'_, AppState>, capture_all: bool) -> CommandResult<Status> {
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

#[tauri::command(async)]
pub fn load_sample(state: State<'_, AppState>) -> CommandResult<Status> {
    state.engine.load_sample().map_err(message)
}

/// Switch the overlay on or off. It shows while it is on and the game has a
/// window. When `click_through` is set, the mouse passes straight through it
/// to the game. The choice is kept for the next time the app starts.
#[tauri::command(async)]
pub fn set_overlay(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: bool,
    click_through: bool,
) -> CommandResult<AppInfo> {
    let mut settings = state.engine.overlay_settings();
    settings.enabled = visible;
    settings.click_through = click_through;
    state
        .engine
        .set_overlay_settings(settings)
        .map_err(message)?;
    overlay::sync(&app, &state.engine, &state.overlay);
    Ok(state.info())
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
    elevation::relaunch_as_admin().map_err(message)?;
    state.engine.shut_down();
    app.exit(0);
    Ok(())
}
