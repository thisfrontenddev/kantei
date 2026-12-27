//! Where a process shows its window.
//!
//! Used to point the fight recorder at the monitor the game is on. This asks
//! Windows about windows, by process id; it opens nothing in the game's
//! process.

/// A rectangle of the desktop, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The monitor that shows the visible window of class `class` owned by one of
/// the processes `pids`, or `None` when there is no such window.
#[cfg(windows)]
pub fn monitor_of_window(pids: &[u32], class: &str) -> Option<ScreenRect> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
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

    let mut search = Search {
        pids,
        class: class.encode_utf16().collect(),
        found: None,
    };
    // SAFETY: `visit` matches the callback type, and `search` lives until
    // EnumWindows returns. Its result is not an error here: stopping the
    // enumeration early makes it report failure.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search<'_> as LPARAM) };
    let window = search.found?;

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

/// Not available on this platform.
#[cfg(not(windows))]
pub fn monitor_of_window(_pids: &[u32], _class: &str) -> Option<ScreenRect> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn no_window_means_no_monitor() {
        assert_eq!(monitor_of_window(&[], "UnrealWindow"), None);
        // This test process has no window of that class.
        assert_eq!(
            monitor_of_window(&[std::process::id()], "NoSuchWindowClass"),
            None
        );
    }
}
