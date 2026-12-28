//! The test app: this same program, on a folder of test data, next to the
//! installed one.
//!
//! `kantei --test-data <folder>` opens the database in that folder instead
//! of the installed app's. The folder may hold a copy of the real data (see
//! `scripts/refresh-test-data.ps1`), made-up data, or nothing. While in this
//! mode the app:
//!
//! - refuses a folder that leads into an installed app's data, so nothing it
//!   writes or deletes can land there;
//! - holds a lock of its own, one per folder, and leaves the installed app's
//!   alone;
//! - keeps the interface's storage in that folder too;
//! - never captures, by itself or when asked, and never records a video;
//! - reads no keys and no screen, and has no overlay. Whether the game runs
//!   is still looked up in the process list, for the header;
//! - deletes no videos, and does not touch the task that starts Kantei at
//!   sign-in;
//! - has no icon in the notification area: closing its window ends it.
//!
//! The flag and the folder are one argument on purpose: a wrong or missing
//! folder is an error, never a start on the real data. So is any argument the
//! app does not know: it may be this flag, misspelt.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf, Prefix};

use crate::autostart::BACKGROUND_FLAG;
use crate::elevation::RELAUNCHED_FLAG;

/// Followed by the folder to use.
pub const FLAG: &str = "--test-data";

/// Show the window behind all others and leave the keyboard where it is, to
/// not disturb a game being played.
pub const BEHIND_FLAG: &str = "--behind";

/// What the test app is called where the installed one is [`INSTALLED`].
pub const IDENTIFIER: &str = "dev.kantei.test";

/// Exit code when the arguments or the folder are refused.
pub const EXIT_REFUSED: i32 = 2;
/// Exit code when another test app has the folder open.
pub const EXIT_OPEN: i32 = 3;

/// The interface's storage, in the folder of test data. One for each folder:
/// WebView2 does not let two programs share it when they were started with
/// different ports.
pub const WEB_VIEW: &str = "webview";

/// What the commands that are switched off answer. A new command that reaches
/// outside the data folder must ask `AppState::not_in_test` first.
pub const REFUSED: &str =
    "This is the test Kantei. It does not record and does not change the installed one.";

/// The data folders of the installed app, under its name and its old one.
const INSTALLED: [&str; 2] = ["dev.kantei.desktop", "dev.ntecompanion.desktop"];

/// What the app writes to or deletes from in its data folder. Each could be
/// a link to somewhere else.
const WRITTEN: [&str; 6] = [
    "companion.sqlite",
    "companion.sqlite-wal",
    "companion.sqlite-shm",
    "captures",
    "recordings",
    WEB_VIEW,
];

/// The folder of test data the arguments ask for; `None` for an ordinary
/// start.
pub fn folder(arguments: impl Iterator<Item = OsString>) -> Result<Option<PathBuf>, String> {
    let named = ["APPDATA", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from);
    // Those variables can say something else than for the installed app.
    let usual = std::env::home_dir()
        .into_iter()
        .flat_map(|home| ["AppData\\Roaming", "AppData\\Local"].map(|folder| home.join(folder)));
    let bases: Vec<PathBuf> = named.chain(usual).collect();
    folder_in(arguments, &bases)
}

fn folder_in(
    mut arguments: impl Iterator<Item = OsString>,
    bases: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    let mut named = None;
    let mut behind = false;
    while let Some(argument) = arguments.next() {
        if argument == FLAG && named.is_none() {
            named = Some(arguments.next().unwrap_or_default());
        } else if argument == BEHIND_FLAG {
            behind = true;
        } else if argument != BACKGROUND_FLAG && argument != RELAUNCHED_FLAG {
            return Err(format!(
                "Kantei does not know \"{}\", so it did not start. For a test: {FLAG} <folder>.",
                argument.to_string_lossy()
            ));
        }
    }
    let Some(named) = named else {
        return if behind {
            Err(format!("{BEHIND_FLAG} only goes with {FLAG} <folder>."))
        } else {
            Ok(None)
        };
    };
    if named.is_empty() || named.to_string_lossy().starts_with("--") {
        return Err(format!("{FLAG} needs a folder after it."));
    }
    let folder = std::path::absolute(&named).map_err(|e| e.to_string())?;
    let installed: Vec<PathBuf> = bases
        .iter()
        .flat_map(|base| INSTALLED.map(|name| real(&base.join(name))))
        .collect();
    let written = WRITTEN.iter().map(|name| folder.join(name));
    for path in std::iter::once(folder.clone()).chain(written) {
        let path = real(&path);
        // The same folder through the network has another name, which the
        // comparison below would not recognise.
        if !on_a_disk(&path) {
            return Err(format!(
                "{} is on the network. The test app only opens a folder on a disk of this computer.",
                folder.display()
            ));
        }
        if other_names(&path) {
            return Err(format!(
                "{} is one file with several names (hard links), so it could be the installed Kantei's.",
                path.display()
            ));
        }
        if installed
            .iter()
            .any(|data| within(&path, data) || within(data, &path))
        {
            return Err(format!(
                "{} leads to the data of the installed Kantei. The test app only opens a folder of its own.",
                folder.display()
            ));
        }
    }
    Ok(Some(folder))
}

/// Where a path really leads, links followed. The part of it that does not
/// exist yet stays as it is written.
fn real(path: &Path) -> PathBuf {
    let mut missing: Vec<&OsStr> = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(found) = existing.canonicalize() {
            return missing
                .iter()
                .rev()
                .fold(found, |path, name| path.join(name));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn on_a_disk(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        // Not a Windows path.
        _ => !cfg!(windows),
    }
}

/// Whether a file has more than one name on the disk. A file that is there
/// but cannot be looked at counts as one that has.
#[cfg(windows)]
fn other_names(path: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    if !path.is_file() {
        return false;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return true;
    };
    // SAFETY: a structure of plain numbers, for which zeros are valid.
    let mut found: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for as long as `file` lives, and `found` is
    // a structure of the type the call fills in.
    let read = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut found) };
    read == 0 || found.nNumberOfLinks > 1
}

#[cfg(not(windows))]
fn other_names(_path: &Path) -> bool {
    false
}

/// Whether `path` is `folder` or something in it, the way Windows compares.
fn within(path: &Path, folder: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(folder))
}

/// The name of the lock for a test app on `folder`: two on one folder make no
/// sense, two on different ones run side by side.
pub fn mutex_name(folder: &Path) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    real(folder)
        .to_string_lossy()
        .to_lowercase()
        .hash(&mut hasher);
    format!("Local\\{IDENTIFIER}.running.{:016x}", hasher.finish())
}

/// The test app's log, in its folder: made new at each start.
const LOG: &str = "app.log";

/// Write the log, and why the app crashed if it does, to a file in `folder`.
/// Whoever starts a test app looks there: a program without a console that
/// passes its output on would keep that caller waiting until it ends.
pub fn log_to(folder: &Path) {
    let file =
        std::fs::create_dir_all(folder).and_then(|()| std::fs::File::create(folder.join(LOG)));
    match file {
        Ok(file) => tracing_subscriber::fmt()
            .with_target(false)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init(),
        Err(_) => tracing_subscriber::fmt().with_target(false).init(),
    }
    std::panic::set_hook(Box::new(|panic| tracing::error!("{panic}")));
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("kantei-test-mode-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("Roaming").join(INSTALLED[0])).unwrap();
            Self(path)
        }

        fn ask(&self, arguments: &[&str]) -> Result<Option<PathBuf>, String> {
            folder_in(
                arguments.iter().map(OsString::from),
                &[self.0.join("Roaming")],
            )
        }

        fn path(&self, rest: &str) -> String {
            self.0.join(rest).to_string_lossy().into_owned()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_ordinary_start_is_not_a_test() {
        let folder = Folder::new("ordinary");
        assert_eq!(folder.ask(&[]), Ok(None));
        assert_eq!(folder.ask(&["--background"]), Ok(None));
        assert_eq!(folder.ask(&["--relaunched"]), Ok(None));
    }

    #[test]
    fn takes_the_folder_after_the_flag() {
        let folder = Folder::new("takes");
        let copy = folder.path("copy");
        assert_eq!(
            folder.ask(&["--behind", FLAG, &copy]),
            Ok(Some(PathBuf::from(&copy)))
        );
        // Nothing is made on the way: that is the engine's.
        assert!(!Path::new(&copy).exists());
    }

    #[test]
    fn a_flag_without_a_folder_is_an_error_not_an_ordinary_start() {
        let folder = Folder::new("without");
        assert!(folder.ask(&[FLAG]).is_err());
        assert!(folder.ask(&[FLAG, ""]).is_err());
        assert!(folder.ask(&[FLAG, "--behind"]).is_err());
    }

    #[test]
    fn an_argument_it_does_not_know_is_an_error_not_an_ordinary_start() {
        let folder = Folder::new("unknown");
        for flag in [
            "--test-data=C:\\copy",
            "--Test-Data",
            "-test-data",
            "/test-data",
            "--testdata",
            "--test_data",
            "\u{2014}test-data",
            "--test",
            "C:\\copy",
            "",
        ] {
            assert!(folder.ask(&[flag]).is_err(), "{flag}");
            assert!(folder.ask(&[flag, "C:\\copy"]).is_err(), "{flag}");
        }
        assert!(folder.ask(&["--behind"]).is_err());
        let copy = folder.path("copy");
        assert!(folder.ask(&[FLAG, &copy, FLAG, &copy]).is_err());
    }

    #[test]
    #[cfg(windows)]
    fn refuses_network_names_of_a_folder() {
        let folder = Folder::new("network");
        let installed = folder.path("Roaming\\dev.kantei.desktop");
        let shared = format!("\\\\localhost\\{}", installed.replacen(':', "$", 1));
        assert!(folder.ask(&[FLAG, &shared]).is_err(), "{shared}");
        assert!(folder.ask(&[FLAG, "\\\\nowhere.invalid\\a\\b"]).is_err());
    }

    #[test]
    #[cfg(windows)]
    fn refuses_a_hard_link_to_a_database() {
        let folder = Folder::new("hard");
        std::fs::create_dir_all(folder.path("copy")).unwrap();
        let copy = folder.path("copy\\companion.sqlite");
        std::fs::write(&copy, b"x").unwrap();
        assert!(folder.ask(&[FLAG, &folder.path("copy")]).is_ok());
        std::fs::remove_file(&copy).unwrap();
        let database = folder.path("Roaming\\dev.kantei.desktop\\companion.sqlite");
        std::fs::write(&database, b"x").unwrap();
        std::fs::hard_link(&database, &copy).unwrap();
        assert!(folder.ask(&[FLAG, &folder.path("copy")]).is_err());
    }

    #[test]
    fn refuses_the_installed_apps_folder_however_it_is_written() {
        let folder = Folder::new("refuses");
        let installed = folder.path("Roaming\\dev.kantei.desktop");
        for path in [
            installed.clone(),
            installed.to_uppercase(),
            installed.replace('\\', "/"),
            format!("{installed}\\captures\\new"),
            folder.path("Roaming\\other\\..\\dev.kantei.desktop"),
            // A folder around it: what it deletes could be in there.
            folder.path("Roaming"),
            // Not there now, but still not the test app's to make.
            folder.path("Roaming\\dev.ntecompanion.desktop"),
        ] {
            assert!(folder.ask(&[FLAG, &path]).is_err(), "{path}");
        }
        let beside = folder.path("Roaming\\dev.kantei.desktop2");
        assert!(folder.ask(&[FLAG, &beside]).is_ok());
    }

    #[test]
    #[cfg(windows)]
    fn refuses_links_into_the_installed_apps_folder() {
        let folder = Folder::new("links");
        let recordings = folder.path("Roaming\\dev.kantei.desktop\\recordings");
        std::fs::create_dir_all(&recordings).unwrap();
        std::fs::create_dir_all(folder.path("copy")).unwrap();
        // A junction needs no rights, unlike a symbolic link.
        let link = |from: &str, to: &str| {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J", from, to])
                .output()
                .unwrap();
            assert!(made.status.success());
        };
        link(&folder.path("copy\\recordings"), &recordings);
        assert!(folder.ask(&[FLAG, &folder.path("copy")]).is_err());
        link(
            &folder.path("whole"),
            &folder.path("Roaming\\dev.kantei.desktop"),
        );
        assert!(folder.ask(&[FLAG, &folder.path("whole")]).is_err());
        assert!(folder.ask(&[FLAG, &folder.path("whole\\deeper")]).is_err());
    }

    #[test]
    fn each_folder_has_its_own_lock() {
        let one = mutex_name(Path::new("C:\\kantei\\one"));
        assert_eq!(one, mutex_name(Path::new("c:\\KANTEI\\one")));
        assert_ne!(one, mutex_name(Path::new("C:\\kantei\\two")));
        assert!(!one.contains("dev.kantei.desktop"));
    }
}
