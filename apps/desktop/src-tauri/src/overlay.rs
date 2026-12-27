//! The overlay window: when it shows, where, and when it takes the mouse.
//!
//! The overlay is one transparent window of this app laid exactly over the
//! part of the game's window the game draws in. It follows that window when
//! it moves or changes size, and shows only while the game's window is the
//! one in front: never over another program, never on an empty desktop. Its
//! page draws a few widgets and leaves the rest see-through.
//!
//! The mouse passes through it to the game, except while Alt is held and the
//! cursor is on a widget: then the overlay takes the mouse so the widget can
//! be dragged. It never takes the keyboard focus, and showing or moving it
//! never activates it.
//!
//! The same loop reads the watched keys while the game is in front (see
//! `nte_engine::WATCHED_KEYS`) and hands them to the engine for the record
//! of fights. A mouse button that drags a widget is not handed on: the game
//! never got that click.
//!
//! Nothing is drawn inside the game, and the game's window is only looked
//! at: its place is asked of Windows, nothing about it is changed.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use nte_engine::{input, window_place, Engine, ScreenRect, WindowId, WindowPlace, WATCHED_KEYS};
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::OVERLAY_WINDOW;

/// How often the keys and the game's window are read.
pub const TICK: Duration = Duration::from_millis(4);

/// How often the game's window is looked for among all windows, which is
/// the costly part; where a known window is, is asked every tick.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Bits of the key mask that are mouse buttons: the first two watched keys.
const MOUSE_BUTTONS: u32 = 0b11;
const LEFT_BUTTON: u32 = 0b01;

/// What the overlay loop knows.
pub struct OverlayState {
    /// The overlay's setting: show it over the game.
    pub enabled: bool,
    /// The game's window as last found, and when it was last looked for.
    window: Option<WindowId>,
    looked: Option<Instant>,
    /// Where the overlay window was last put; `None` while it is hidden.
    placed: Option<ScreenRect>,
    /// Whether the overlay takes the mouse, as last applied to the window.
    takes_mouse: Option<bool>,
    /// Where the page's widgets are, relative to the overlay's top-left
    /// corner, in physical pixels.
    regions: Vec<ScreenRect>,
    pointer: Pointer,
}

impl OverlayState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            window: None,
            looked: None,
            placed: None,
            takes_mouse: None,
            regions: Vec::new(),
            pointer: Pointer::default(),
        }
    }

    /// The overlay is over the game right now.
    pub fn shown(&self) -> bool {
        self.placed.is_some()
    }

    /// Widgets can be dragged right now: the overlay shows and Alt is held.
    pub fn movable(&self) -> bool {
        self.placed.is_some() && self.pointer.alt
    }

    /// The page says where its widgets are: rectangles `[x, y, width,
    /// height]` in its own pixels, `scale` physical pixels each.
    pub fn set_regions(&mut self, regions: &[[f64; 4]], scale: f64) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        self.regions = regions
            .iter()
            .filter(|region| region.iter().all(|value| value.is_finite()))
            .map(|&[x, y, width, height]| ScreenRect {
                x: (x * scale).floor() as i32,
                y: (y * scale).floor() as i32,
                width: (width * scale).ceil().max(0.0) as u32,
                height: (height * scale).ceil().max(0.0) as u32,
            })
            .collect();
    }
}

/// The part of the state that follows the mouse.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Pointer {
    alt: bool,
    button: bool,
    /// The button went down on a widget with Alt held, and is still down.
    grabbed: bool,
}

/// One look at the desktop.
#[derive(Debug, Clone, Copy)]
struct Seen {
    enabled: bool,
    place: Option<WindowPlace>,
    alt: bool,
    button: bool,
    cursor: Option<(i32, i32)>,
}

/// What the overlay window should be like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Want {
    /// Where it goes; `None` to hide it.
    rect: Option<ScreenRect>,
    takes_mouse: bool,
}

/// Decide where the overlay goes and whether it takes the mouse.
fn decide(pointer: &mut Pointer, regions: &[ScreenRect], seen: Seen) -> Want {
    let rect = seen
        .place
        .filter(|place| {
            seen.enabled
                && place.foreground
                && !place.minimized
                && place.client.width > 0
                && place.client.height > 0
        })
        .map(|place| place.client);
    let over = match (rect, seen.cursor) {
        (Some(rect), Some((x, y))) => regions
            .iter()
            .any(|region| region.contains(x - rect.x, y - rect.y)),
        _ => false,
    };
    let alt = rect.is_some() && seen.alt;
    let pressed = seen.button && !pointer.button;
    pointer.grabbed = alt && seen.button && (pointer.grabbed || (pressed && over));
    pointer.alt = alt;
    pointer.button = seen.button;
    Want {
        rect,
        takes_mouse: alt && (over || pointer.grabbed),
    }
}

/// The overlay window as Windows names it.
#[cfg(windows)]
fn window_id(overlay: &WebviewWindow) -> Option<WindowId> {
    overlay.hwnd().ok().map(|handle| handle.0 as WindowId)
}

#[cfg(not(windows))]
fn window_id(_overlay: &WebviewWindow) -> Option<WindowId> {
    None
}

/// Put the overlay window at `rect`, above other windows, or hide it.
/// `hidden` says it is hidden now. Nothing here activates it: the game
/// keeps the keyboard.
#[cfg(windows)]
fn place(window: WindowId, rect: Option<ScreenRect>, hidden: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    };
    // SAFETY: `window` is this app's own overlay window, alive as long as the
    // app; the calls take a window handle and plain numbers.
    unsafe {
        match rect {
            Some(rect) => {
                // In place before it shows, so it never flashes elsewhere.
                SetWindowPos(
                    window as HWND,
                    HWND_TOPMOST,
                    rect.x,
                    rect.y,
                    rect.width as i32,
                    rect.height as i32,
                    SWP_NOACTIVATE,
                );
                if hidden {
                    ShowWindow(window as HWND, SW_SHOWNOACTIVATE);
                }
            }
            None => {
                ShowWindow(window as HWND, SW_HIDE);
            }
        }
    }
}

#[cfg(not(windows))]
fn place(_window: WindowId, _rect: Option<ScreenRect>, _hidden: bool) {}

/// One turn of the overlay loop: read the keys, follow the game's window.
pub fn tick(app: &AppHandle, engine: &Engine, state: &Mutex<OverlayState>) {
    let Some(overlay) = app.get_webview_window(OVERLAY_WINDOW) else {
        return;
    };
    let Some(own) = window_id(&overlay) else {
        return;
    };
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());

    let due = state
        .looked
        .is_none_or(|looked| looked.elapsed() >= LOOK_EVERY);
    if due {
        state.looked = Some(Instant::now());
        state.window = engine.game_window();
    }
    let found = state.window.and_then(|window| window_place(window, &[own]));
    if found.is_none() {
        // Closed since it was found: look again at the next turn that is due.
        state.window = None;
    }

    // Keys are read only while the game is in front; Windows is not asked
    // what is typed into anything else.
    let in_front = found.is_some_and(|place| place.foreground && !place.minimized);
    let codes: Vec<u16> = WATCHED_KEYS.iter().map(|key| key.vk).collect();
    let mask = if in_front {
        input::keys_down(&codes)
    } else {
        0
    };
    let seen = Seen {
        enabled: state.enabled,
        place: found,
        alt: in_front && input::key_down(input::VK_ALT),
        button: mask & LEFT_BUTTON != 0,
        cursor: input::cursor(),
    };
    let regions = std::mem::take(&mut state.regions);
    let want = decide(&mut state.pointer, &regions, seen);
    state.regions = regions;

    // A click the overlay takes never reaches the game.
    let for_game = if want.takes_mouse {
        mask & !MOUSE_BUTTONS
    } else {
        mask
    };
    engine.offer_keys(nte_engine::now_us(), for_game);

    if want.rect != state.placed {
        place(own, want.rect, state.placed.is_none());
        match (state.placed, want.rect) {
            (None, Some(_)) => tracing::info!("the game is in front: overlay shown"),
            (Some(_), None) => tracing::info!("overlay hidden"),
            _ => {}
        }
        state.placed = want.rect;
    }
    if state.takes_mouse != Some(want.takes_mouse) {
        match overlay.set_ignore_cursor_events(!want.takes_mouse) {
            Ok(()) => state.takes_mouse = Some(want.takes_mouse),
            Err(e) => tracing::warn!("could not update the overlay window: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: ScreenRect = ScreenRect {
        x: 2560,
        y: 60,
        width: 1920,
        height: 1080,
    };
    /// A widget 300 by 100 at (40, 200) of the overlay.
    const WIDGET: ScreenRect = ScreenRect {
        x: 40,
        y: 200,
        width: 300,
        height: 100,
    };
    const ON_WIDGET: Option<(i32, i32)> = Some((2560 + 50, 60 + 210));
    const OFF_WIDGET: Option<(i32, i32)> = Some((2560 + 900, 60 + 500));

    fn seen(alt: bool, button: bool, cursor: Option<(i32, i32)>) -> Seen {
        Seen {
            enabled: true,
            place: Some(WindowPlace {
                client: GAME,
                foreground: true,
                minimized: false,
            }),
            alt,
            button,
            cursor,
        }
    }

    #[test]
    fn it_covers_the_game_only_while_the_game_is_in_front() {
        let mut pointer = Pointer::default();
        let shown = decide(&mut pointer, &[WIDGET], seen(false, false, OFF_WIDGET));
        assert_eq!(shown.rect, Some(GAME));
        assert!(!shown.takes_mouse);

        let mut behind = seen(false, false, OFF_WIDGET);
        behind.place = behind.place.map(|place| WindowPlace {
            foreground: false,
            ..place
        });
        assert_eq!(decide(&mut pointer, &[WIDGET], behind).rect, None);

        let mut minimized = seen(false, false, OFF_WIDGET);
        minimized.place = minimized.place.map(|place| WindowPlace {
            minimized: true,
            ..place
        });
        assert_eq!(decide(&mut pointer, &[WIDGET], minimized).rect, None);

        let mut gone = seen(false, false, OFF_WIDGET);
        gone.place = None;
        assert_eq!(decide(&mut pointer, &[WIDGET], gone).rect, None);

        let mut off = seen(true, false, ON_WIDGET);
        off.enabled = false;
        let hidden = decide(&mut pointer, &[WIDGET], off);
        assert_eq!(hidden.rect, None);
        // Hidden: it takes no mouse, Alt or not.
        assert!(!hidden.takes_mouse);
        assert!(!pointer.alt);
    }

    #[test]
    fn it_takes_the_mouse_only_with_alt_on_a_widget() {
        let mut pointer = Pointer::default();
        let look = |pointer: &mut Pointer, alt, button, cursor| {
            decide(pointer, &[WIDGET], seen(alt, button, cursor)).takes_mouse
        };
        assert!(!look(&mut pointer, false, false, ON_WIDGET));
        assert!(!look(&mut pointer, true, false, OFF_WIDGET));
        assert!(look(&mut pointer, true, false, ON_WIDGET));
        // The edge of a widget: its left and top are in, right and bottom out.
        assert!(look(&mut pointer, true, false, Some((2560 + 40, 60 + 200))));
        assert!(!look(
            &mut pointer,
            true,
            false,
            Some((2560 + 340, 60 + 200))
        ));
        // A click on the game with Alt held goes to the game.
        assert!(!look(&mut pointer, true, true, OFF_WIDGET));
    }

    #[test]
    fn a_drag_keeps_the_mouse_until_the_button_or_alt_is_let_go() {
        let mut pointer = Pointer::default();
        let look = |pointer: &mut Pointer, alt, button, cursor| {
            decide(pointer, &[WIDGET], seen(alt, button, cursor)).takes_mouse
        };
        assert!(look(&mut pointer, true, false, ON_WIDGET));
        assert!(look(&mut pointer, true, true, ON_WIDGET));
        assert!(pointer.grabbed);
        // The cursor runs ahead of the widget while it is dragged.
        assert!(look(&mut pointer, true, true, OFF_WIDGET));
        assert!(!look(&mut pointer, true, false, OFF_WIDGET));
        assert!(!pointer.grabbed);

        // A button that went down beside a widget does not grab one it is
        // then moved onto, though the overlay takes the mouse there.
        assert!(!look(&mut pointer, true, true, OFF_WIDGET));
        assert!(look(&mut pointer, true, true, ON_WIDGET));
        assert!(!pointer.grabbed);
        assert!(!look(&mut pointer, true, false, OFF_WIDGET));

        // Letting go of Alt ends a drag at once.
        assert!(look(&mut pointer, true, true, ON_WIDGET));
        assert!(pointer.grabbed);
        assert!(!look(&mut pointer, false, true, OFF_WIDGET));
        assert!(!pointer.grabbed);
    }

    #[test]
    fn the_pages_rectangles_become_physical_pixels() {
        let mut state = OverlayState::new(true);
        state.set_regions(&[[10.0, 20.5, 100.0, 40.2], [f64::NAN, 0.0, 1.0, 1.0]], 1.5);
        assert_eq!(
            state.regions,
            [ScreenRect {
                x: 15,
                y: 30,
                width: 150,
                height: 61,
            }]
        );
        // Not shown yet: nothing can be dragged.
        assert!(!state.movable());
    }
}
