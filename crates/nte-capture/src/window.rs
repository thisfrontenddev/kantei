//! Where a process shows its window.
//!
//! Used to point the fight recorder at the monitor the game is on, and to
//! keep the overlay on the game's window. This asks Windows about windows,
//! by process id; it opens nothing in the game's process and changes
//! nothing about its window.

/// A rectangle of the desktop, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl ScreenRect {
    /// Whether the two share any point.
    pub fn overlaps(&self, other: &ScreenRect) -> bool {
        self.x < other.x + other.width as i32
            && other.x < self.x + self.width as i32
            && self.y < other.y + other.height as i32
            && other.y < self.y + self.height as i32
    }

    /// Whether the point is inside.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && x < self.x + self.width as i32
            && y < self.y + self.height as i32
    }
}

/// A window, as Windows names it. Not a pointer to anything in this process.
pub type WindowId = isize;

/// Where a window is and whether the user is looking at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPlace {
    /// The part of the window the game draws in, without title bar or
    /// borders.
    pub client: ScreenRect,
    /// It is the window the user works in.
    pub foreground: bool,
    pub minimized: bool,
}

/// The visible window of class `class` owned by one of the processes
/// `pids`, or `None` when there is no such window.
#[cfg(windows)]
pub fn find_window(pids: &[u32], class: &str) -> Option<WindowId> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Search<'a> {
        pids: &'a [u32],
        class: Vec<u16>,
        found: Option<HWND>,
    }

    unsafe extern "system" fn visit(window: HWND, parameter: LPARAM) -> BOOL {
        // SAFETY: `parameter` is the `Search` passed to EnumWindows below,
        // which outlives the enumeration and is not touched meanwhile.
        let search = unsafe { &mut *(parameter as *mut Search<'_>) };
        let mut pid = 0u32;
        // SAFETY: `window` comes from EnumWindows; `pid` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        // SAFETY: as above.
        if !search.pids.contains(&pid) || unsafe { IsWindowVisible(window) } == 0 {
            return 1;
        }
        let mut name = [0u16; 128];
        // SAFETY: the buffer is valid for the length given.
        let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
        if length > 0 && name[..length as usize] == search.class[..] {
            search.found = Some(window);
            return 0;
        }
        1
    }

    if pids.is_empty() {
        return None;
    }
    let mut search = Search {
        pids,
        class: class.encode_utf16().collect(),
        found: None,
    };
    // SAFETY: `visit` matches the callback type, and `search` lives until
    // EnumWindows returns. Its result is not an error here: stopping the
    // enumeration early makes it report failure.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search<'_> as LPARAM) };
    search.found.map(|window| window as WindowId)
}

/// Where `window` is now, or `None` when it is gone. The window counts as
/// in front when it, or one of `also_front`, is the foreground window: an
/// overlay drawn over it is not somewhere else.
#[cfg(windows)]
pub fn window_place(window: WindowId, also_front: &[WindowId]) -> Option<WindowPlace> {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetForegroundWindow, IsIconic, IsWindow, IsWindowVisible,
    };

    let handle = window as HWND;
    // SAFETY: these take a window handle and report about it; a stale handle
    // makes them fail, which is checked.
    unsafe {
        if IsWindow(handle) == 0 || IsWindowVisible(handle) == 0 {
            return None;
        }
        let minimized = IsIconic(handle) != 0;
        let mut area = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut corner = POINT { x: 0, y: 0 };
        if GetClientRect(handle, &mut area) == 0 || ClientToScreen(handle, &mut corner) == 0 {
            return None;
        }
        let front = GetForegroundWindow() as WindowId;
        Some(WindowPlace {
            client: ScreenRect {
                x: corner.x,
                y: corner.y,
                width: (area.right - area.left).max(0) as u32,
                height: (area.bottom - area.top).max(0) as u32,
            },
            foreground: front == window || also_front.contains(&front),
            minimized,
        })
    }
}

/// The monitor that shows the visible window of class `class` owned by one of
/// the processes `pids`, or `None` when there is no such window.
#[cfg(windows)]
pub fn monitor_of_window(pids: &[u32], class: &str) -> Option<ScreenRect> {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };

    let window = find_window(pids, class)? as HWND;
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dwFlags: 0,
    };
    // SAFETY: `window` was just enumerated; `info` is valid and sized.
    let known = unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
    };
    let area = info.rcMonitor;
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    (known != 0 && width > 0 && height > 0).then_some(ScreenRect {
        x: area.left,
        y: area.top,
        width: width as u32,
        height: height as u32,
    })
}

/// The window right above `window` in the stacking order, hidden ones
/// included, or `None` when it is the topmost of all.
#[cfg(windows)]
pub fn window_above(window: WindowId) -> Option<WindowId> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindow, GW_HWNDPREV};
    // SAFETY: takes a window handle and reports about it; a stale handle
    // gives null.
    let above = unsafe { GetWindow(window as HWND, GW_HWNDPREV) };
    (!above.is_null()).then_some(above as WindowId)
}

/// Whether `window` is kept above ordinary windows ("always on top").
#[cfg(windows)]
pub fn is_topmost(window: WindowId) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GWL_EXSTYLE, WS_EX_TOPMOST};
    // SAFETY: as above.
    let style = unsafe { GetWindowLongW(window as HWND, GWL_EXSTYLE) } as u32;
    style & WS_EX_TOPMOST != 0
}

/// The top-level window shown at a point of the screen. Windows that let
/// the mouse through are not counted.
#[cfg(windows)]
pub fn window_at(x: i32, y: i32) -> Option<WindowId> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, WindowFromPoint, GA_ROOT};
    // SAFETY: both take plain values and report a handle or null.
    let root = unsafe {
        let hit = WindowFromPoint(POINT { x, y });
        if hit.is_null() {
            return None;
        }
        GetAncestor(hit, GA_ROOT)
    };
    (!root.is_null()).then_some(root as WindowId)
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn window_above(_window: WindowId) -> Option<WindowId> {
    None
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn is_topmost(_window: WindowId) -> bool {
    false
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn window_at(_x: i32, _y: i32) -> Option<WindowId> {
    None
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn find_window(_pids: &[u32], _class: &str) -> Option<WindowId> {
    None
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn window_place(_window: WindowId, _also_front: &[WindowId]) -> Option<WindowPlace> {
    None
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn monitor_of_window(_pids: &[u32], _class: &str) -> Option<ScreenRect> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_holds_its_left_and_top_edges_only() {
        let area = ScreenRect {
            x: 100,
            y: 50,
            width: 20,
            height: 10,
        };
        assert!(area.contains(100, 50));
        assert!(area.contains(119, 59));
        assert!(!area.contains(120, 59));
        assert!(!area.contains(119, 60));
        assert!(!area.contains(99, 55));
    }

    #[cfg(windows)]
    #[test]
    fn no_window_means_no_monitor() {
        assert_eq!(monitor_of_window(&[], "UnrealWindow"), None);
        assert_eq!(find_window(&[], "UnrealWindow"), None);
        // This test process has no window of that class.
        assert_eq!(
            monitor_of_window(&[std::process::id()], "NoSuchWindowClass"),
            None
        );
        // Not a window.
        assert_eq!(window_place(0, &[]), None);
    }
}
