//! Which keys are down, and where the mouse is.
//!
//! This asks Windows for the state of named keys (`GetAsyncKeyState`) and
//! for the cursor's place. No hook is installed and nothing is opened in
//! any other process; text typed is never seen, only whether the keys asked
//! about are down. Windows answers only for windows this process may read
//! input of: next to an elevated game, the app has to be elevated too.

/// Windows virtual-key code of either Alt key.
pub const VK_ALT: u16 = 0x12;

/// Whether the key with virtual-key code `vk` is down now.
#[cfg(windows)]
pub fn key_down(vk: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // SAFETY: takes a key code and returns its state; no pointers involved.
    let state = unsafe { GetAsyncKeyState(i32::from(vk)) };
    // The top bit says the key is down now.
    state < 0
}

/// Which of `vks` are down now: bit `n` of the result is `vks[n]`. At most
/// 32 keys.
#[cfg(windows)]
pub fn keys_down(vks: &[u16]) -> u32 {
    vks.iter()
        .take(32)
        .enumerate()
        .filter(|&(_, &vk)| key_down(vk))
        .fold(0, |mask, (index, _)| mask | (1 << index))
}

/// Where the mouse cursor is on the desktop, in physical pixels.
#[cfg(windows)]
pub fn cursor() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: `point` is a valid out pointer.
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

#[cfg(not(windows))]
pub fn key_down(_vk: u16) -> bool {
    false
}

#[cfg(not(windows))]
pub fn keys_down(_vks: &[u16]) -> u32 {
    0
}

#[cfg(not(windows))]
pub fn cursor() -> Option<(i32, i32)> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn asking_about_no_key_gives_an_empty_mask() {
        assert_eq!(keys_down(&[]), 0);
        // 0xFF is not a key: never down.
        assert_eq!(keys_down(&[0xFF]), 0);
        assert!(!key_down(0xFF));
    }
}
