//! Restarting the app with administrator rights.

use std::io;

/// Passed to the elevated copy: wait for the copy that started it to leave
/// before deciding another one is already running.
pub const RELAUNCHED_FLAG: &str = "--relaunched";

/// Launch another copy of this executable through the "runas" verb. Windows
/// asks the user to approve it; declining returns an error and changes nothing.
#[cfg(windows)]
pub fn relaunch_as_admin() -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let executable: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain(Some(0)).collect();
    let arguments: Vec<u16> = RELAUNCHED_FLAG.encode_utf16().chain(Some(0)).collect();

    // SAFETY: the strings are NUL-terminated UTF-16 that outlive the call; the
    // remaining pointer arguments are optional and passed as null.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            executable.as_ptr(),
            arguments.as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute reports success with a value greater than 32.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
pub fn relaunch_as_admin() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "relaunching with elevated rights is only implemented on Windows",
    ))
}
