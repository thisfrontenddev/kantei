//! The overlay window: when it shows, and where.
//!
//! The overlay is on by default. It shows while its setting is on and the
//! game has a window, and hides when the game is gone, so it never sits on an
//! empty desktop. It goes to the top centre of the monitor the game is on,
//! which the game leaves free (minimap top left, menu icons top right), or
//! to where the user last dragged it.
//!
//! It is an ordinary always-on-top window of this app that cannot take the
//! keyboard focus. Nothing is drawn inside the game.

use std::sync::Mutex;

use nte_engine::{Engine, OverlaySettings, ScreenRect};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewWindow};

use crate::OVERLAY_WINDOW;

/// Gap between the overlay and the top of the screen, in logical pixels.
const TOP_MARGIN: f64 = 10.0;

/// What the app last did with the overlay window.
#[derive(Default)]
pub struct OverlayState {
    shown: bool,
    /// The mouse passes through it. Applied to the window when it changes.
    click_through: Option<bool>,
    /// Where the user dragged it to, not saved yet.
    dragged_to: Option<(i32, i32)>,
}

/// Top-left corner for an overlay of `size` on `monitor`: the place the user
/// chose if the overlay still fits on the monitor there, else top centre.
fn spot(
    monitor: ScreenRect,
    size: (u32, u32),
    chosen: Option<(i32, i32)>,
    margin: i32,
) -> (i32, i32) {
    let (width, height) = (size.0 as i32, size.1 as i32);
    let right = monitor.x + monitor.width as i32 - width;
    let bottom = monitor.y + monitor.height as i32 - height;
    match chosen {
        Some((x, y)) if (monitor.x..=right).contains(&x) && (monitor.y..=bottom).contains(&y) => {
            (x, y)
        }
        _ => (
            monitor.x + (monitor.width as i32 - width) / 2,
            monitor.y + margin,
        ),
    }
}

fn show(
    overlay: &WebviewWindow,
    settings: OverlaySettings,
    monitor: ScreenRect,
) -> tauri::Result<()> {
    let size = overlay.outer_size()?;
    let margin = (TOP_MARGIN * overlay.scale_factor()?) as i32;
    let (x, y) = spot(
        monitor,
        (size.width, size.height),
        settings.position,
        margin,
    );
    overlay.set_position(PhysicalPosition::new(x, y))?;
    overlay.set_always_on_top(true)?;
    overlay.show()
}

/// Bring the overlay window in line with its settings and with whether the
/// game has a window. Called every couple of seconds and after a change of
/// settings; does nothing when all is as it should be.
pub fn sync(app: &AppHandle, engine: &Engine, state: &Mutex<OverlayState>) {
    let Some(overlay) = app.get_webview_window(OVERLAY_WINDOW) else {
        return;
    };
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    let mut settings = engine.overlay_settings();

    if let Some(position) = state.dragged_to.take() {
        if settings.position != Some(position) {
            settings.position = Some(position);
            if let Err(e) = engine.set_overlay_settings(settings) {
                tracing::warn!("could not keep the overlay's position: {e}");
            }
        }
    }

    let mut step = || -> tauri::Result<()> {
        if state.click_through != Some(settings.click_through) {
            overlay.set_ignore_cursor_events(settings.click_through)?;
            state.click_through = Some(settings.click_through);
        }
        let monitor = if settings.enabled {
            engine.game_monitor()
        } else {
            None
        };
        match monitor {
            Some(monitor) if !state.shown => {
                show(&overlay, settings, monitor)?;
                state.shown = true;
                tracing::info!("the game has a window: overlay shown");
            }
            // Another window may have gone on top since.
            Some(_) => overlay.set_always_on_top(true)?,
            None if state.shown => {
                overlay.hide()?;
                state.shown = false;
                tracing::info!("overlay hidden");
            }
            None => {}
        }
        Ok(())
    };
    if let Err(e) = step() {
        tracing::warn!("could not update the overlay window: {e}");
    }
}

/// The overlay window moved. Kept only when the user can have dragged it:
/// while it shows and takes the mouse.
pub fn moved(state: &Mutex<OverlayState>, x: i32, y: i32) {
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    if state.shown && state.click_through == Some(false) {
        state.dragged_to = Some((x, y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: ScreenRect = ScreenRect {
        x: 0,
        y: 0,
        width: 2560,
        height: 1440,
    };
    const SECOND: ScreenRect = ScreenRect {
        x: 2560,
        y: 60,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn the_default_place_is_top_centre_of_the_games_monitor() {
        assert_eq!(spot(MAIN, (320, 62), None, 10), (1120, 10));
        assert_eq!(spot(SECOND, (320, 62), None, 10), (2560 + 800, 70));
    }

    #[test]
    fn a_chosen_place_is_kept_while_it_is_on_the_games_monitor() {
        assert_eq!(spot(MAIN, (320, 62), Some((40, 900)), 10), (40, 900));
        // The far corner still fits.
        assert_eq!(spot(MAIN, (320, 62), Some((2240, 1378)), 10), (2240, 1378));
        // Chosen on the other monitor, or hanging off an edge: back to the default.
        assert_eq!(spot(MAIN, (320, 62), Some((2600, 100)), 10), (1120, 10));
        assert_eq!(spot(MAIN, (320, 62), Some((2300, 10)), 10), (1120, 10));
        assert_eq!(spot(MAIN, (320, 62), Some((-5, 10)), 10), (1120, 10));
        assert_eq!(spot(SECOND, (320, 62), Some((2600, 100)), 10), (2600, 100));
    }

    #[test]
    fn a_move_counts_only_when_the_user_can_drag() {
        let state = Mutex::new(OverlayState::default());
        // Hidden, or placed by the app before it shows.
        moved(&state, 5, 5);
        assert_eq!(state.lock().unwrap().dragged_to, None);
        // Showing, but the mouse passes through.
        state.lock().unwrap().shown = true;
        state.lock().unwrap().click_through = Some(true);
        moved(&state, 5, 5);
        assert_eq!(state.lock().unwrap().dragged_to, None);
        // Showing and taking the mouse.
        state.lock().unwrap().click_through = Some(false);
        moved(&state, 300, 80);
        assert_eq!(state.lock().unwrap().dragged_to, Some((300, 80)));
    }
}
