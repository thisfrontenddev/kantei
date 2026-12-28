//! One copy of the app at a time.
//!
//! With the app starting at sign-in and staying in the notification area, a
//! second copy started by hand would record the same traffic twice. The first
//! copy holds a named mutex for as long as it lives; a later copy sees it and
//! leaves. This works between an elevated copy and an ordinary one too: the
//! ordinary one is refused access to the mutex, which says the same thing.
//!
//! The app also holds the mutex of its old name, NTE Companion, so the two
//! never run together: they would record the same traffic, and the old one
//! could still be writing the data the new one takes over.

use std::time::Duration;

/// This app's mutex, and the one it had as NTE Companion.
#[cfg(windows)]
const MUTEXES: [&str; 2] = [
    "Local\\dev.kantei.desktop.running",
    "Local\\dev.ntecompanion.desktop.running",
];

/// Try to become the one running copy, or the one test app on its folder when
/// `test` names that lock (see [`crate::test_mode`]), waiting up to `patience` for an older
/// copy to leave (it does when the app restarts itself as administrator).
/// Returns `false` when another copy keeps running.
#[cfg(windows)]
pub fn claim(test: Option<&str>, patience: Duration) -> bool {
    let deadline = std::time::Instant::now() + patience;
    match test {
        Some(name) => claim_mutex(name, deadline),
        None => MUTEXES.iter().all(|name| claim_mutex(name, deadline)),
    }
}

#[cfg(windows)]
fn claim_mutex(name: &str, deadline: std::time::Instant) -> bool {
    use std::ptr;
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    loop {
        // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; the
        // security attributes are optional and passed as null.
        let (handle, error) = unsafe {
            let handle = CreateMutexW(ptr::null(), 0, name.as_ptr());
            (handle, GetLastError())
        };
        if !handle.is_null() && error != ERROR_ALREADY_EXISTS {
            // Never closed: the mutex must last as long as the process.
            return true;
        }
        let taken = !handle.is_null() || error == ERROR_ACCESS_DENIED;
        if !handle.is_null() {
            // SAFETY: the handle was just returned by CreateMutexW.
            unsafe { CloseHandle(handle) };
        }
        if !taken {
            // The check itself failed. Running twice is better than not at all.
            tracing::warn!("could not check for another running copy (error {error})");
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(not(windows))]
pub fn claim(_test: Option<&str>, _patience: Duration) -> bool {
    true
}

/// Tell the user why nothing opened.
pub fn tell_already_running() {
    tell("Kantei is already running.\n\nOpen it from its icon in the notification area, next to the clock.");
}

/// Show a message in a window of its own: there is no other one yet.
#[cfg(windows)]
pub fn tell(text: &str) {
    use std::ptr;

    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    let text = wide(text);
    let title = wide("Kantei");
    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

#[cfg(not(windows))]
pub fn tell(text: &str) {
    eprintln!("{text}");
}
