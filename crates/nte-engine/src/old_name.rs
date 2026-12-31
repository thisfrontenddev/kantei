//! Taking over the data of NTE Companion, as Kantei was called before.
//!
//! The name is part of the folders the data lives in, so the first start
//! under the new name copies them. The old folders are only read: deleting
//! them is the user's choice.
//!
//! The database is put in place last, under its final name in one step, so
//! its presence says that everything else has arrived. Until then
//! [`crate::default_data_dir`] keeps answering with the old folder, and a
//! copy that was cut short is simply made again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nte_store::Store;

use crate::engine::{EngineError, DATABASE};
use crate::APP_IDENTIFIER;

/// What `APP_IDENTIFIER` was.
const OLD_IDENTIFIER: &str = "dev.ntecompanion.desktop";

/// Where the interface's own storage (overlay layout and theme) is, in the
/// identifier's folder under `%LOCALAPPDATA%`.
const WEB_VIEW: &str = "EBWebView";

/// The database while it is being copied.
const ARRIVING: &str = "companion.sqlite.arriving";

/// The logs of the running app: the new copy's own are being written.
const LOGS: [&str; 2] = ["app.log", "app-errors.log"];

/// The interface's storage can stay locked for a moment after the old app
/// was closed.
const WEB_VIEW_TRIES: u32 = 10;
const WEB_VIEW_PAUSE: Duration = Duration::from_millis(500);

/// The data folder to use under `base`: the old one until it was copied.
pub(crate) fn data_dir_in(base: &Path) -> PathBuf {
    let new = base.join(APP_IDENTIFIER);
    let old = base.join(OLD_IDENTIFIER);
    if !new.join(DATABASE).is_file() && old.join(DATABASE).is_file() {
        old
    } else {
        new
    }
}

/// Copy the old name's data to the new name's folders, unless that was done
/// before or there is none. Only call this when no copy of the app runs,
/// under either name. After an error the old folder stays in use.
pub fn take_over_old_data() -> Result<(), EngineError> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if std::env::var_os(crate::DATA_DIR_VARIABLE).is_some() {
        return Ok(());
    }
    if let Some(base) = folder("LOCALAPPDATA") {
        // Worth a warning, not worth staying on the old folder for.
        if let Err(e) = copy_web_view(&base) {
            tracing::warn!("could not copy the overlay's layout and theme: {e}");
        }
    }
    let Some(base) = crate::data_base() else {
        return Ok(());
    };
    if copy_data(&base)? {
        tracing::info!(
            "copied the data of NTE Companion; its folder is no longer used: {}",
            base.join(OLD_IDENTIFIER).display()
        );
    }
    Ok(())
}

/// Returns whether there was anything to copy.
fn copy_data(base: &Path) -> Result<bool, EngineError> {
    let old = base.join(OLD_IDENTIFIER);
    let new = base.join(APP_IDENTIFIER);
    if !old.join(DATABASE).is_file() || new.join(DATABASE).exists() {
        return Ok(false);
    }
    fs::create_dir_all(&new)?;
    for entry in fs::read_dir(&old)? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if !text.starts_with(DATABASE) && !LOGS.contains(&text.as_ref()) {
            copy(&entry.path(), &new.join(&name))?;
        }
    }

    // What was written last may still be in the "-wal" file next to the
    // database: the two belong together. "-shm" is made again from them.
    let arriving = new.join(ARRIVING);
    for suffix in ["", "-wal", "-shm"] {
        remove_if_there(&new.join(format!("{ARRIVING}{suffix}")))?;
    }
    let wal = old.join(format!("{DATABASE}-wal"));
    if wal.is_file() {
        copy(&wal, &new.join(format!("{ARRIVING}-wal")))?;
    }
    copy(&old.join(DATABASE), &arriving)?;
    let store = Store::open(&arriving)?;
    store.move_captures(&old, &new)?;
    store.check_and_settle()?;
    drop(store);
    fs::rename(&arriving, new.join(DATABASE))?;
    Ok(true)
}

fn copy_web_view(base: &Path) -> io::Result<()> {
    let old = base.join(OLD_IDENTIFIER).join(WEB_VIEW);
    let new = base.join(APP_IDENTIFIER).join(WEB_VIEW);
    if !old.is_dir() || new.exists() {
        return Ok(());
    }
    let arriving = new.with_extension("arriving");
    let mut tries = 1;
    loop {
        let copied = match fs::remove_dir_all(&arriving) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => copy(&old, &arriving),
        };
        match copied {
            Ok(()) => return fs::rename(&arriving, &new),
            Err(e) if tries == WEB_VIEW_TRIES => return Err(e),
            Err(_) => std::thread::sleep(WEB_VIEW_PAUSE),
        }
        tries += 1;
    }
}

/// Copy a file, or a folder with all it holds, and check each file's size.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    fs::copy(from, to)?;
    let (there, here) = (fs::metadata(from)?.len(), fs::metadata(to)?.len());
    if there != here {
        return Err(io::Error::other(format!(
            "{} has {here} bytes instead of {there}",
            to.display()
        )));
    }
    Ok(())
}

fn remove_if_there(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up base folder, gone at the end of the test.
    struct Base(PathBuf);

    impl Base {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("kantei-move-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn old(&self) -> PathBuf {
            self.0.join(OLD_IDENTIFIER)
        }

        fn new_dir(&self) -> PathBuf {
            self.0.join(APP_IDENTIFIER)
        }

        /// Data as the old name left it, with one capture and one setting.
        fn with_old_data(self) -> Self {
            let old = self.old();
            fs::create_dir_all(old.join("captures")).unwrap();
            fs::create_dir_all(old.join("recordings")).unwrap();
            fs::write(old.join("captures/one.pcap"), b"packets").unwrap();
            fs::write(old.join("recordings/one.mp4"), b"video").unwrap();
            fs::write(old.join("names.json"), b"{}").unwrap();
            fs::write(old.join("app.log"), b"old log").unwrap();
            let store = Store::open(&old.join(DATABASE)).unwrap();
            let capture = old.join("captures/one.pcap");
            store
                .create_session(1_000, &capture.to_string_lossy())
                .unwrap();
            store.create_session(2_000, "D:\\elsewhere.pcap").unwrap();
            store.set_setting("auto", "1").unwrap();
            self
        }
    }

    impl Drop for Base {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn old_data_is_copied_and_the_old_folder_kept() {
        let base = Base::new("old-only").with_old_data();
        assert_eq!(data_dir_in(&base.0), base.old(), "in use until copied");
        // The app writes its log in the new folder before the copy.
        fs::create_dir_all(base.new_dir()).unwrap();
        fs::write(base.new_dir().join("app.log"), b"new log").unwrap();

        assert!(copy_data(&base.0).unwrap());

        let new = base.new_dir();
        assert_eq!(data_dir_in(&base.0), new);
        assert_eq!(fs::read(new.join("captures/one.pcap")).unwrap(), b"packets");
        assert_eq!(fs::read(new.join("recordings/one.mp4")).unwrap(), b"video");
        assert_eq!(fs::read(new.join("names.json")).unwrap(), b"{}");
        assert_eq!(fs::read(new.join("app.log")).unwrap(), b"new log");
        assert!(!new.join(ARRIVING).exists());

        let store = Store::open(&new.join(DATABASE)).unwrap();
        assert_eq!(store.setting("auto").unwrap().as_deref(), Some("1"));
        let paths: Vec<PathBuf> = store
            .sessions()
            .unwrap()
            .into_iter()
            .map(|session| session.pcap_path.into())
            .collect();
        assert_eq!(
            paths,
            [
                PathBuf::from("D:\\elsewhere.pcap"),
                new.join("captures/one.pcap")
            ]
        );

        let before = Store::open(&base.old().join(DATABASE)).unwrap();
        let first = before.session(1).unwrap().unwrap();
        assert!(Path::new(&first.pcap_path).starts_with(base.old()));
        assert!(base.old().join("captures/one.pcap").is_file());
        assert!(!copy_data(&base.0).unwrap(), "only once");
    }

    #[test]
    fn what_the_old_app_wrote_last_comes_along() {
        // Killed, it leaves its latest changes in the "-wal" file.
        let base = Base::new("wal").with_old_data();
        let open = Store::open(&base.old().join(DATABASE)).unwrap();
        open.set_setting("late", "yes").unwrap();
        assert!(base.old().join(format!("{DATABASE}-wal")).is_file());

        assert!(copy_data(&base.0).unwrap());

        let store = Store::open(&base.new_dir().join(DATABASE)).unwrap();
        assert_eq!(store.setting("late").unwrap().as_deref(), Some("yes"));
    }

    #[test]
    fn a_copy_cut_short_is_made_again() {
        let base = Base::new("cut").with_old_data();
        let new = base.new_dir();
        fs::create_dir_all(new.join("captures")).unwrap();
        fs::write(new.join("captures/one.pcap"), b"pack").unwrap();
        fs::write(new.join(ARRIVING), b"half a database").unwrap();
        fs::write(new.join(format!("{ARRIVING}-wal")), b"half").unwrap();
        assert_eq!(data_dir_in(&base.0), base.old());

        assert!(copy_data(&base.0).unwrap());
        assert_eq!(fs::read(new.join("captures/one.pcap")).unwrap(), b"packets");
        assert_eq!(data_dir_in(&base.0), new);
    }

    #[test]
    fn new_data_is_never_overwritten() {
        let base = Base::new("both").with_old_data();
        let new = base.new_dir();
        fs::create_dir_all(&new).unwrap();
        let store = Store::open(&new.join(DATABASE)).unwrap();
        store.set_setting("auto", "0").unwrap();

        assert!(!copy_data(&base.0).unwrap());
        assert_eq!(data_dir_in(&base.0), new);
        assert_eq!(store.setting("auto").unwrap().as_deref(), Some("0"));
        assert!(!new.join("captures").exists());
    }

    #[test]
    fn without_old_data_the_new_folder_is_used() {
        let base = Base::new("new-only");
        assert_eq!(data_dir_in(&base.0), base.new_dir());
        assert!(!copy_data(&base.0).unwrap());
        assert!(!base.new_dir().exists());
        copy_web_view(&base.0).unwrap();
        assert!(!base.new_dir().exists());
    }

    #[test]
    fn the_interface_storage_is_copied_once() {
        let base = Base::new("web");
        let file = "EBWebView/Default/Local Storage/leveldb/000003.log";
        let old = base.old().join(file);
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, b"layout").unwrap();

        copy_web_view(&base.0).unwrap();
        assert_eq!(fs::read(base.new_dir().join(file)).unwrap(), b"layout");

        fs::write(&old, b"changed").unwrap();
        copy_web_view(&base.0).unwrap();
        assert_eq!(fs::read(base.new_dir().join(file)).unwrap(), b"layout");
    }
}
