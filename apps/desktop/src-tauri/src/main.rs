//! Desktop shell: a main window for analysis and a transparent, click-through
//! overlay window laid over the game's window.
//!
//! The overlay is an ordinary top-level window owned by this process. Nothing
//! is injected into the game, so it only shows over borderless / windowed mode.

// Hide the console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_log;
mod autostart;
mod commands;
mod elevation;
mod instance;
mod overlay;
mod test_mode;
#[cfg(test)]
mod wire_types;

use std::path::PathBuf;
use std::time::Duration;

use nte_engine::{Engine, EngineConfig};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewWindowBuilder, WindowEvent};

use commands::AppState;

pub const MAIN_WINDOW: &str = "main";
pub const OVERLAY_WINDOW: &str = "overlay";

/// How often the app looks for the game, for the automatic-capture rules.
const AUTO_CAPTURE_EVERY: Duration = Duration::from_secs(2);

/// How long a copy restarted as administrator waits for its starter to leave.
const RELAUNCH_PATIENCE: Duration = Duration::from_secs(10);

/// Bring the main window back from the notification area.
fn show_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    let shown = window
        .show()
        .and_then(|()| window.unminimize())
        .and_then(|()| window.set_focus());
    if let Err(e) = shown {
        tracing::warn!("could not show the main window: {e}");
    }
}

/// Open the test app's only window, in front or behind all others.
///
/// It is made here and not from the configuration, so that its storage goes
/// to the test folder. Behind, it has to be visible from the start: a window
/// shown later takes the keyboard, whatever it was told.
fn open_test_window(
    app: &tauri::App,
    folder: &std::path::Path,
    behind: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW)
        .cloned()
        .ok_or("the configuration has no main window")?;
    config.title = format!("Kantei test: {}", folder.display());
    config.visible = true;
    config.focus = !behind;
    config.always_on_bottom = behind;
    let window = WebviewWindowBuilder::from_config(app, &config)?
        .data_directory(folder.join(test_mode::WEB_VIEW))
        .build()?;
    if behind {
        // From here on a click brings it up like any other window.
        window.set_always_on_bottom(false)?;
    }
    Ok(())
}

/// The notification-area icon: the way back to the window while it is hidden,
/// and the way to quit while automatic capture keeps the app running.
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Kantei", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Kantei")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn main() {
    let has_flag = |flag: &str| std::env::args().skip(1).any(|argument| argument == flag);
    // Started by the sign-in task: stay in the notification area.
    let background = has_flag(autostart::BACKGROUND_FLAG);
    let patience = if has_flag(elevation::RELAUNCHED_FLAG) {
        RELAUNCH_PATIENCE
    } else {
        Duration::ZERO
    };
    // Whoever starts a test app waits for its exit code, not for a message in
    // the way of a game.
    let behind = has_flag(test_mode::BEHIND_FLAG);
    let tester = behind || has_flag(test_mode::FLAG);
    let refuse = |text: &str, code: i32| {
        if tester {
            eprintln!("{text}");
        } else {
            instance::tell(text);
        }
        std::process::exit(code);
    };
    let test: Option<PathBuf> = match test_mode::folder(std::env::args_os().skip(1)) {
        Ok(folder) => folder,
        Err(e) => refuse(&e, test_mode::EXIT_REFUSED),
    };
    let lock = test.as_deref().map(test_mode::mutex_name);
    if !instance::claim(lock.as_deref(), patience) {
        if test.is_some() {
            refuse(
                "A test Kantei already has this folder open.",
                test_mode::EXIT_OPEN,
            );
        } else if !background {
            instance::tell_already_running();
        }
        return;
    }

    // Only now: the log in a data folder is the one copy's that has the
    // folder open. The installed app's goes to the folder under its own name
    // from the first start, before the old name's data is copied into it.
    let log_folder = match &test {
        Some(folder) => Some(folder.clone()),
        None => nte_engine::own_data_dir(),
    };
    app_log::start(log_folder.as_deref());

    // Before any window opens: the interface's storage is copied too. If it
    // fails the app goes on with the old folder and tries again next time.
    if test.is_none() {
        if let Err(e) = nte_engine::take_over_old_data() {
            tracing::error!("could not copy the data of NTE Companion: {e}");
        }
    }

    let mut context = tauri::generate_context!();
    if test.is_some() {
        let config = context.config_mut();
        config.identifier = test_mode::IDENTIFIER.to_owned();
        // `open_test_window` makes the only one. No overlay: it would lie over
        // the installed app's.
        for window in &mut config.app.windows {
            window.create = false;
        }
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            if let Some(folder) = test {
                tracing::info!("test app, data directory: {}", folder.display());
                let engine = Engine::new(EngineConfig::new(folder.clone()))?;
                // Automatic capture may be switched on in a copy of the real
                // data. An engine that is shut down starts none.
                engine.shut_down();
                app.manage(AppState::new(engine, true));
                open_test_window(app, &folder, behind)?;
                // None of the loops below: they capture, delete old videos,
                // and read the keys and the screen.
                return Ok(());
            }
            let data_dir = match nte_engine::default_data_dir() {
                Some(dir) => dir,
                None => app.path().app_data_dir()?,
            };
            tracing::info!("data directory: {}", data_dir.display());
            let engine = Engine::new(EngineConfig::new(data_dir))?;
            app.manage(AppState::new(engine, false));
            build_tray(app)?;
            if !background {
                show_main(app.handle());
            }

            // Look for the game every couple of seconds for as long as the
            // app runs, to capture automatically (the engine holds the rules).
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("nte-auto-capture".to_owned())
                .spawn(move || loop {
                    if let Some(state) = handle.try_state::<AppState>() {
                        state.engine.auto_tick();
                        // Old fight videos go here too: at the start, then
                        // once an hour.
                        state.engine.clean_videos_when_due();
                    }
                    std::thread::sleep(AUTO_CAPTURE_EVERY);
                })?;

            // Keep the overlay on the game's window and read the watched
            // keys, many times a second: a key press is timed by this loop.
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("nte-overlay".to_owned())
                .spawn(move || loop {
                    if let Some(state) = handle.try_state::<AppState>() {
                        overlay::tick(&handle, &state.engine, &state.overlay);
                    }
                    std::thread::sleep(overlay::TICK);
                })?;

            // Hide the overlay while the game hides its own interface.
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("nte-hud".to_owned())
                .spawn(move || loop {
                    if let Some(state) = handle.try_state::<AppState>() {
                        overlay::watch_hud(&handle, &state.engine, &state.overlay);
                    }
                    std::thread::sleep(overlay::HUD_EVERY);
                })?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // The overlay has no close button. Closing the main window quits
            // the app, unless automatic capture is on: then the app has to
            // keep running to see the game start, and goes to the
            // notification area instead.
            if window.label() != MAIN_WINDOW {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let stay = app
                    .try_state::<AppState>()
                    .is_some_and(|state| !state.test && state.engine.auto_capture_enabled());
                if stay {
                    api.prevent_close();
                    if let Err(e) = window.hide() {
                        tracing::warn!("could not hide the main window: {e}");
                    }
                } else {
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_auto_capture,
            commands::set_record_fights,
            commands::set_autostart,
            commands::start_capture,
            commands::stop_capture,
            commands::poll,
            commands::packet,
            commands::sessions,
            commands::open_session,
            commands::open_capture_file,
            commands::load_sample,
            commands::pull_report,
            commands::fights,
            commands::fight,
            commands::reread_fights,
            commands::open_fight_video,
            commands::show_fight_video,
            commands::set_fight_locked,
            commands::set_video_keep_days,
            commands::set_overlay,
            commands::overlay_state,
            commands::set_overlay_regions,
            commands::relaunch_elevated,
            commands::quit,
        ])
        .build(context)
        .expect("failed to start the application");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Stop the capture thread so the pcap file is flushed and the
            // session closed, and keep automatic capture from starting another.
            if let Some(state) = handle.try_state::<AppState>() {
                state.engine.shut_down();
            }
        }
    });
}
