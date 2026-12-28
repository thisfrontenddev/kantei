//! The overlay window: when it shows, where, and how its widgets are moved.
//!
//! The overlay is one transparent window of this app laid exactly over the
//! part of the game's window the game draws in. Its page draws a few
//! widgets and leaves the rest see-through.
//!
//! **Where it sits.** It is kept right above the game's window in the
//! stacking order, not above everything: a window in front of the game
//! covers the overlay as it covers the game, and working in another window
//! beside the game leaves the overlay where it is. It hides when the game
//! is minimised or gone, and while the game hides its own interface (an
//! ultimate's cinematic, a cutscene, a full-screen menu): see
//! [`watch_hud`].
//!
//! **The mouse.** The overlay never takes it: every click goes through to
//! what is below, always, and the overlay cannot become the window in
//! front. Widgets are moved by holding Alt and dragging them, which this
//! loop follows from the outside, by asking Windows where the cursor is
//! and whether the left button is down. The page is told how far the
//! widget moved. The click itself still reaches the game, as any click on
//! the overlay does.
//!
//! **Keys.** The same loop reads the watched keys while the game is in
//! front (see `nte_engine::WATCHED_KEYS`) and hands them to the engine for
//! the record of fights. With Alt held the game shows its cursor, so a
//! mouse button then is not an attack and is not handed on.
//!
//! Nothing is drawn inside the game, and the game's window is only looked
//! at: its place and its position in the stacking order are asked of
//! Windows, nothing about it is changed.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use nte_engine::{
    chat_icon_area, chat_icon_shows, input, is_topmost, screen, window_above, window_at,
    window_place, Engine, HudWatch, ScreenRect, WindowId, WindowPlace, WATCHED_KEYS,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewWindow};
use ts_rs::TS;

use crate::OVERLAY_WINDOW;

/// How often the keys and the game's window are read.
pub const TICK: Duration = Duration::from_millis(4);

/// How often the game's interface is looked for on screen.
pub const HUD_EVERY: Duration = Duration::from_millis(66);

/// The interface counts as hidden at the third look that misses it, so it
/// went away about two looks earlier: twice the wait above and the screen
/// read, which takes a frame.
const HIDE_LAG_US: i64 = 170_000;

/// How often the game's window is looked for among all windows, which is
/// the costly part; where a known window is, is asked every tick.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Bits of the key mask that are mouse buttons: the first two watched keys.
const MOUSE_BUTTONS: u32 = 0b11;
const LEFT_BUTTON: u32 = 0b01;
const VK_LEFT_BUTTON: u16 = 0x01;

/// A widget being dragged: which one, by its place in the page's list, and
/// how far the cursor has moved since it was grabbed, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "OverlayDrag")]
pub struct Drag {
    pub widget: usize,
    pub dx: i32,
    pub dy: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Grab {
    widget: usize,
    from: (i32, i32),
    now: (i32, i32),
}

/// What the overlay loop knows.
pub struct OverlayState {
    /// The overlay's setting: show it over the game.
    pub enabled: bool,
    /// The game's window as last found, and when it was last looked for.
    window: Option<WindowId>,
    looked: Option<Instant>,
    /// The game's window and its picture while the overlay could show over
    /// it: what the interface is looked for in.
    game: Option<(WindowId, ScreenRect)>,
    /// Where the overlay window was last put; `None` while it is hidden.
    placed: Option<ScreenRect>,
    /// The window was told to let the mouse through. Told once.
    click_through: bool,
    /// Where the page's widgets are, relative to the overlay's top-left
    /// corner, in physical pixels. One per widget, in the page's order; a
    /// widget that is not drawn has no size.
    regions: Vec<ScreenRect>,
    pointer: Pointer,
    hud: HudWatch,
    hud_shown: bool,
    /// The interface was there and is hidden; see `HudWatch::gone`.
    hud_gone: bool,
}

impl OverlayState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            window: None,
            looked: None,
            game: None,
            placed: None,
            click_through: false,
            regions: Vec::new(),
            pointer: Pointer::default(),
            hud: HudWatch::default(),
            hud_shown: false,
            hud_gone: false,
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

    /// The widget being dragged, and how far.
    pub fn drag(&self) -> Option<Drag> {
        self.pointer.grab.map(|grab| Drag {
            widget: grab.widget,
            dx: grab.now.0 - grab.from.0,
            dy: grab.now.1 - grab.from.1,
        })
    }

    /// The page says where its widgets are: rectangles `[x, y, width,
    /// height]` in its own pixels, `scale` physical pixels each, one per
    /// widget in the page's order.
    pub fn set_regions(&mut self, regions: &[[f64; 4]], scale: f64) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        self.regions = regions
            .iter()
            .map(|region| {
                let [x, y, width, height] = if region.iter().all(|value| value.is_finite()) {
                    *region
                } else {
                    [0.0; 4]
                };
                ScreenRect {
                    x: (x * scale).floor() as i32,
                    y: (y * scale).floor() as i32,
                    width: (width * scale).ceil().max(0.0) as u32,
                    height: (height * scale).ceil().max(0.0) as u32,
                }
            })
            .collect();
    }
}

/// The part of the state that follows the mouse.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Pointer {
    alt: bool,
    button: bool,
    grab: Option<Grab>,
}

/// One look at the desktop.
#[derive(Debug, Clone, Copy)]
struct Seen {
    enabled: bool,
    place: Option<WindowPlace>,
    /// The game is drawing its own interface.
    hud: bool,
    alt: bool,
    button: bool,
    cursor: Option<(i32, i32)>,
    /// What is under the cursor is the game, not a window in front of it.
    on_game: bool,
}

/// Decide where the overlay goes (`None` hides it) and follow a drag.
fn decide(pointer: &mut Pointer, regions: &[ScreenRect], seen: Seen) -> Option<ScreenRect> {
    let picture = seen
        .place
        .filter(|place| {
            seen.enabled && !place.minimized && place.client.width > 0 && place.client.height > 0
        })
        .map(|place| place.client);
    let alt = picture.is_some() && seen.alt;
    let pressed = seen.button && !pointer.button;
    pointer.grab = match (pointer.grab, picture, seen.cursor) {
        (Some(grab), Some(_), cursor) if alt && seen.button => Some(Grab {
            now: cursor.unwrap_or(grab.now),
            ..grab
        }),
        (None, Some(picture), Some((x, y))) if alt && pressed && seen.on_game => regions
            .iter()
            .rposition(|region| region.contains(x - picture.x, y - picture.y))
            .map(|widget| Grab {
                widget,
                from: (x, y),
                now: (x, y),
            }),
        _ => None,
    };
    pointer.alt = alt;
    pointer.button = seen.button;
    // With Alt held it shows whatever the game does with its interface: a
    // way to get at the widgets if the interface is ever misjudged.
    picture.filter(|_| seen.hud || alt)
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

/// Put the overlay window at `rect`, right above the game's window, or
/// hide it. `hidden` says it is hidden now, `moved` that `rect` is new.
/// Nothing here activates it: the game keeps the keyboard.
#[cfg(windows)]
fn place(
    own: WindowId,
    game: Option<WindowId>,
    rect: Option<ScreenRect>,
    hidden: bool,
    moved: bool,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    };
    let (Some(game), Some(rect)) = (game, rect) else {
        if !hidden {
            // SAFETY: `own` is this app's own overlay window, alive as long
            // as the app.
            unsafe { ShowWindow(own as HWND, SW_HIDE) };
        }
        return;
    };
    let above = window_above(game);
    let in_order = above == Some(own);
    if in_order && !moved && !hidden {
        return;
    }
    let game_on_top = is_topmost(game);
    // SAFETY: as above; the calls take window handles and plain numbers,
    // and only this app's own window is moved.
    unsafe {
        if !game_on_top && is_topmost(own) {
            SetWindowPos(
                own as HWND,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        // Below what is right above the game is right above the game.
        let (after, order) = match above {
            _ if in_order => (std::ptr::null_mut(), SWP_NOZORDER),
            Some(above) => (above as HWND, 0),
            None if game_on_top => (HWND_TOPMOST, 0),
            None => (HWND_TOP, 0),
        };
        // In place before it shows, so it never flashes elsewhere.
        SetWindowPos(
            own as HWND,
            after,
            rect.x,
            rect.y,
            rect.width as i32,
            rect.height as i32,
            SWP_NOACTIVATE | order,
        );
        if hidden {
            ShowWindow(own as HWND, SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(not(windows))]
fn place(
    _own: WindowId,
    _game: Option<WindowId>,
    _rect: Option<ScreenRect>,
    _hidden: bool,
    _moved: bool,
) {
}

/// Why the overlay is not shown, for the log.
fn why_hidden(state: &OverlayState, found: Option<WindowPlace>) -> &'static str {
    match found {
        _ if !state.enabled => "it is switched off",
        None => "the game has no window",
        Some(place) if place.minimized => "the game is minimised",
        Some(_) if !state.hud_shown => "the game hides its interface",
        Some(_) => "the game's window has no size",
    }
}

/// One turn of the overlay loop: read the keys, follow the game's window
/// and a drag.
pub fn tick(app: &AppHandle, engine: &Engine, state: &Mutex<OverlayState>) {
    let Some(overlay) = app.get_webview_window(OVERLAY_WINDOW) else {
        return;
    };
    let Some(own) = window_id(&overlay) else {
        return;
    };
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    if !state.click_through {
        match overlay.set_ignore_cursor_events(true) {
            Ok(()) => state.click_through = true,
            Err(e) => tracing::warn!("could not make the overlay click-through: {e}"),
        }
    }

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
    let showable = found.filter(|place| state.enabled && !place.minimized);
    state.game = state.window.zip(showable.map(|place| place.client));

    // Keys are read only while the game is in front; Windows is not asked
    // what is typed into anything else.
    let in_front = found.is_some_and(|place| place.foreground && !place.minimized);
    let codes: Vec<u16> = WATCHED_KEYS.iter().map(|key| key.vk).collect();
    let mask = if in_front {
        input::keys_down(&codes)
    } else {
        0
    };
    // Alt, and with it the cursor and the left button, are read while the
    // overlay could show, in front or not: that is how a widget is moved.
    let alt = showable.is_some() && input::key_down(input::VK_ALT);
    let button = if in_front {
        mask & LEFT_BUTTON != 0
    } else {
        alt && input::key_down(VK_LEFT_BUTTON)
    };
    let cursor = if alt { input::cursor() } else { None };
    let pressed = alt && button && !state.pointer.button;
    let on_game = pressed
        && cursor
            .and_then(|(x, y)| window_at(x, y))
            .is_some_and(|under| Some(under) == state.window || under == own);
    let seen = Seen {
        enabled: state.enabled,
        place: found,
        hud: state.hud_shown,
        alt,
        button,
        cursor,
        on_game,
    };
    let regions = std::mem::take(&mut state.regions);
    let want = decide(&mut state.pointer, &regions, seen);
    state.regions = regions;

    let for_game = if alt { mask & !MOUSE_BUTTONS } else { mask };
    engine.offer_keys(nte_engine::now_us(), for_game);

    place(
        own,
        state.window,
        want,
        state.placed.is_none(),
        want != state.placed,
    );
    match (state.placed, want) {
        (None, Some(_)) => tracing::info!("overlay shown over the game"),
        (Some(_), None) => tracing::info!("overlay hidden: {}", why_hidden(&state, found)),
        _ => {}
    }
    state.placed = want;
}

/// One look at whether the game is drawing its own interface, so the
/// overlay can hide with it. Reads a small rectangle of the screen where
/// the game's chat bubble is; see `nte_engine::chat_icon_shows`.
pub fn watch_hud(app: &AppHandle, engine: &Engine, state: &Mutex<OverlayState>) {
    let own = app
        .get_webview_window(OVERLAY_WINDOW)
        .and_then(|overlay| window_id(&overlay));
    let (game, picture, regions) = {
        let state = state.lock().unwrap_or_else(|e| e.into_inner());
        let Some((game, picture)) = state.game else {
            return;
        };
        // While the overlay is hidden none of its widgets is drawn.
        let regions = if state.shown() {
            state.regions.clone()
        } else {
            Vec::new()
        };
        (game, picture, regions)
    };
    let found = chat_icon_area(&picture).and_then(|area| {
        // A widget of the overlay, or another window, is drawn there: what
        // the game shows cannot be told.
        let covered = regions.iter().any(|region| {
            region.width > 0
                && region.height > 0
                && ScreenRect {
                    x: region.x + picture.x,
                    y: region.y + picture.y,
                    ..*region
                }
                .overlaps(&area)
        });
        let under = window_at(
            area.x + area.width as i32 / 2,
            area.y + area.height as i32 / 2,
        );
        if covered || !(under == Some(game) || (under.is_some() && under == own)) {
            return None;
        }
        screen::pixels(area).map(|pixels| chat_icon_shows(&picture, &pixels))
    });
    let gone = {
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        let shown = state.hud.look(&picture, found);
        if shown != state.hud_shown {
            state.hud_shown = shown;
            tracing::debug!(shown, "the game's interface");
        }
        let gone = state.hud.gone();
        if gone == state.hud_gone {
            return;
        }
        state.hud_gone = gone;
        gone
    };
    // For the fight in progress: a cinematic does not count for damage per
    // second. A hide is noticed a few looks after it happened.
    let now = nte_engine::now_us();
    let at = if gone { now - HIDE_LAG_US } else { now };
    engine.offer_interface(at, !gone);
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
    /// Two widgets of the overlay; the second has no size (not drawn), the
    /// third lies partly over the first.
    const WIDGETS: [ScreenRect; 3] = [
        ScreenRect {
            x: 40,
            y: 200,
            width: 300,
            height: 100,
        },
        ScreenRect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
        ScreenRect {
            x: 300,
            y: 250,
            width: 200,
            height: 100,
        },
    ];
    const ON_FIRST: Option<(i32, i32)> = Some((2560 + 50, 60 + 210));
    const ON_BOTH: Option<(i32, i32)> = Some((2560 + 320, 60 + 260));
    const OFF_WIDGETS: Option<(i32, i32)> = Some((2560 + 900, 60 + 500));

    fn seen(alt: bool, button: bool, cursor: Option<(i32, i32)>) -> Seen {
        Seen {
            enabled: true,
            place: Some(WindowPlace {
                client: GAME,
                foreground: true,
                minimized: false,
            }),
            hud: true,
            alt,
            button,
            cursor,
            on_game: true,
        }
    }

    #[test]
    fn it_covers_the_game_in_front_or_not() {
        let mut pointer = Pointer::default();
        let quiet = seen(false, false, None);
        assert_eq!(decide(&mut pointer, &WIDGETS, quiet), Some(GAME));

        // Another window is the one worked in: the overlay stays. Whether
        // that window covers it is the stacking order's business.
        let mut behind = quiet;
        behind.place = behind.place.map(|place| WindowPlace {
            foreground: false,
            ..place
        });
        assert_eq!(decide(&mut pointer, &WIDGETS, behind), Some(GAME));

        let mut minimized = quiet;
        minimized.place = minimized.place.map(|place| WindowPlace {
            minimized: true,
            ..place
        });
        assert_eq!(decide(&mut pointer, &WIDGETS, minimized), None);

        let mut gone = quiet;
        gone.place = None;
        assert_eq!(decide(&mut pointer, &WIDGETS, gone), None);

        let mut off = seen(true, false, ON_FIRST);
        off.enabled = false;
        assert_eq!(decide(&mut pointer, &WIDGETS, off), None);
        assert!(!pointer.alt);
    }

    #[test]
    fn it_hides_with_the_games_interface_unless_alt_is_held() {
        let mut pointer = Pointer::default();
        let mut cinematic = seen(false, false, None);
        cinematic.hud = false;
        assert_eq!(decide(&mut pointer, &WIDGETS, cinematic), None);
        cinematic.alt = true;
        assert_eq!(decide(&mut pointer, &WIDGETS, cinematic), Some(GAME));
        assert!(pointer.alt);
    }

    #[test]
    fn alt_and_a_press_on_a_widget_drag_it() {
        let mut pointer = Pointer::default();
        let mut look = |alt, button, cursor| {
            decide(&mut pointer, &WIDGETS, seen(alt, button, cursor));
            pointer.grab.map(|grab| {
                (
                    grab.widget,
                    grab.now.0 - grab.from.0,
                    grab.now.1 - grab.from.1,
                )
            })
        };
        // Hovering with Alt grabs nothing; neither does a press without it.
        assert_eq!(look(true, false, ON_FIRST), None);
        assert_eq!(look(false, true, ON_FIRST), None);
        assert_eq!(look(false, false, ON_FIRST), None);
        // The press: the widget under the cursor, not moved yet.
        assert_eq!(look(true, true, ON_FIRST), Some((0, 0, 0)));
        // The cursor moves, off the widget too: the drag follows it.
        assert_eq!(
            look(true, true, Some((2560 + 150, 60 + 190))),
            Some((0, 100, -20))
        );
        assert_eq!(look(true, true, OFF_WIDGETS), Some((0, 850, 290)));
        // A turn without a cursor reading keeps the last one.
        assert_eq!(look(true, true, None), Some((0, 850, 290)));
        // Letting the button go ends it.
        assert_eq!(look(true, false, OFF_WIDGETS), None);

        // A press beside the widgets grabs nothing, also when the cursor
        // then moves onto one with the button still down.
        assert_eq!(look(true, true, OFF_WIDGETS), None);
        assert_eq!(look(true, true, ON_FIRST), None);
        assert_eq!(look(true, false, ON_FIRST), None);

        // Where two widgets overlap, the later one is on top.
        assert_eq!(look(true, true, ON_BOTH), Some((2, 0, 0)));
        // Letting go of Alt ends a drag at once.
        assert_eq!(look(false, true, ON_BOTH), None);
        assert_eq!(look(false, false, ON_BOTH), None);
    }

    #[test]
    fn a_press_on_a_window_in_front_of_the_game_drags_nothing() {
        let mut pointer = Pointer::default();
        let mut covered = seen(true, true, ON_FIRST);
        covered.on_game = false;
        decide(&mut pointer, &WIDGETS, covered);
        assert_eq!(pointer.grab, None);
    }

    #[test]
    fn the_pages_rectangles_become_physical_pixels_and_keep_their_order() {
        let mut state = OverlayState::new(true);
        state.set_regions(&[[f64::NAN, 0.0, 1.0, 1.0], [10.0, 20.5, 100.0, 40.2]], 1.5);
        assert_eq!(
            state.regions,
            [
                ScreenRect {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                },
                ScreenRect {
                    x: 15,
                    y: 30,
                    width: 150,
                    height: 61,
                }
            ]
        );
        // Not shown yet: nothing can be dragged.
        assert!(!state.movable());
        assert_eq!(state.drag(), None);
    }
}
