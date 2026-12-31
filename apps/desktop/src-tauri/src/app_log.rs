//! The app's own log: `app.log` in the data folder, written by the app
//! itself in every start mode (a double click, the sign-in task, the
//! scripts, the test app), kept small by rotation, and with the known
//! identifying fields masked before a line reaches the disk.
//!
//! The file is the record an agent reads after a game update (`CLAUDE.md`
//! allows that file alone under `%APPDATA%`), so every line carries a date
//! and a level, and no line may hold an account identifier, a player name
//! or a packet payload. The code that logs keeps those out already; the
//! mask is the second guard, for the panic hook and for a line that forgot.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::fmt::writer::MakeWriterExt;

/// The file, in the data folder. The rotated copies are `app.log.1` (the
/// newest) to `app.log.<KEPT - 1>`.
pub const FILE: &str = "app.log";
/// A line that would take the file past this size rotates it first.
pub const LIMIT: u64 = 5 * 1024 * 1024;
/// Files kept, the current one included.
pub const KEPT: u32 = 3;

/// Fields whose value is replaced by [`MASKED`], named as `name=value` in
/// a line. None of them is logged today; the list is for the line that
/// forgets.
pub const MASKED_FIELDS: [&str; 9] = [
    "account",
    "account_id",
    "uid",
    "role_id",
    "player",
    "player_name",
    "nickname",
    "payload",
    "sample",
];
/// What a masked value becomes.
pub const MASKED: &str = "<masked>";
/// A word of this many hex digits or more reads as the bytes of a packet:
/// 12 bytes. Shorter hex words are left alone: a folder name can hold one.
const HEX_RUN: usize = 24;
/// A word of this many decimal digits or more reads as an identifier.
const DIGIT_RUN: usize = 10;
/// A list of this many numbers or more reads as the bytes of a packet.
const LIST_RUN: usize = 16;

/// Write the log to `app.log` in `folder`, rotated and masked, and why the
/// app crashed if it does. Without a folder, or when the file cannot be
/// opened, the log goes to standard output alone. Debug builds write to
/// both: `bun run dev` shows the log in the terminal.
pub fn start(folder: Option<&Path>) {
    let subscriber = tracing_subscriber::fmt()
        .with_target(false)
        .with_ansi(false);
    let file = folder.map(|folder| RotatingFile::open(folder).map_err(|e| (folder, e)));
    let mut failed = None;
    match file {
        Some(Ok(file)) => {
            let file = Mutex::new(Masking::new(file));
            if cfg!(debug_assertions) {
                subscriber.with_writer(file.and(io::stdout)).init();
            } else {
                subscriber.with_writer(file).init();
            }
        }
        Some(Err(error)) => {
            subscriber.with_writer(io::stdout).init();
            failed = Some(error);
        }
        None => subscriber.with_writer(io::stdout).init(),
    }
    if let Some((folder, error)) = failed {
        tracing::warn!(
            "could not open {FILE} in {}: {error}; the log goes to standard output",
            folder.display()
        );
    }
    std::panic::set_hook(Box::new(|panic| {
        tracing::error!("{}", one_line(&panic.to_string()));
    }));
}

/// A text as one line. The panic hook's text puts the message on a line of
/// its own; a line of the log has one date and one level.
fn one_line(text: &str) -> String {
    text.lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `app.log` and its rotated copies: the current file never grows past the
/// limit, and the oldest copy goes when a new one is made.
pub struct RotatingFile {
    path: PathBuf,
    limit: u64,
    kept: u32,
    file: File,
    written: u64,
}

impl RotatingFile {
    /// Open, or make, [`FILE`] in `folder`, with [`LIMIT`] and [`KEPT`].
    pub fn open(folder: &Path) -> io::Result<Self> {
        Self::with_limits(folder.join(FILE), LIMIT, KEPT)
    }

    /// Open, or make, `path`, rotated at `limit` bytes into `kept` files in
    /// all. What the file holds is kept and written after.
    pub fn with_limits(path: PathBuf, limit: u64, kept: u32) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = append_to(&path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            path,
            limit,
            kept: kept.max(1),
            file,
            written,
        })
    }

    /// The name of the copy `number` places back; 0 is the file itself.
    fn numbered(&self, number: u32) -> PathBuf {
        if number == 0 {
            return self.path.clone();
        }
        let mut name = self.path.clone().into_os_string();
        name.push(format!(".{number}"));
        PathBuf::from(name)
    }

    /// Move the file one place back, and each copy with it, and start a new
    /// one. If the file cannot be moved (a reader holds it without delete
    /// sharing), its lines are copied to the first place back and the file
    /// is emptied through a second handle: on Windows the handle that
    /// appends may not empty it. If that fails too, the file grows by at
    /// most another limit before the next try.
    fn rotate(&mut self) {
        let moved = (|| -> io::Result<()> {
            if self.kept == 1 {
                return Err(io::Error::other("no copies kept"));
            }
            let _ = fs::remove_file(self.numbered(self.kept - 1));
            for number in (1..self.kept - 1).rev() {
                let from = self.numbered(number);
                if from.exists() {
                    fs::rename(from, self.numbered(number + 1))?;
                }
            }
            fs::rename(&self.path, self.numbered(1))?;
            Ok(())
        })();
        match moved.and_then(|()| append_to(&self.path)) {
            Ok(file) => self.file = file,
            Err(_) => {
                if self.kept > 1 {
                    let _ = fs::copy(&self.path, self.numbered(1));
                }
                let _ = OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .open(&self.path);
            }
        }
        self.written = 0;
    }
}

fn append_to(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written + buf.len() as u64 > self.limit {
            self.rotate();
        }
        let written = self.file.write(buf)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Passes each whole line through [`mask`] before it reaches the writer
/// inside. A part of a line waits for its end.
pub struct Masking<W: Write> {
    inner: W,
    pending: Vec<u8>,
}

impl<W: Write> Masking<W> {
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            pending: Vec::new(),
        }
    }
}

impl<W: Write> Write for Masking<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(buf);
        while let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let masked = mask(&String::from_utf8_lossy(&line));
            self.inner.write_all(masked.as_bytes())?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// One line of the log with the identifying parts taken out: the value of
/// each field in [`MASKED_FIELDS`], a word of [`HEX_RUN`] hex digits or
/// more (the bytes of a packet), a word of [`DIGIT_RUN`] digits or more (a
/// number large enough to be an account's), and a list of [`LIST_RUN`]
/// numbers or more (bytes printed as a list). Dates, counts, paths, file
/// names, addresses and process numbers stay as they are.
pub fn mask(line: &str) -> String {
    mask_lists(&mask_words(&mask_fields(line)))
}

/// `name=value` with `name` in [`MASKED_FIELDS`]: the value, quoted or up
/// to the next space, becomes [`MASKED`].
fn mask_fields(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(equals) = rest.find('=') {
        let (before, after) = rest.split_at(equals);
        let name_start = before
            .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .map_or(0, |at| {
                at + before[at..].chars().next().map_or(1, char::len_utf8)
            });
        let name = &before[name_start..];
        let after = &after[1..];
        out.push_str(before);
        out.push('=');
        if !MASKED_FIELDS.contains(&name.to_ascii_lowercase().as_str()) {
            rest = after;
            continue;
        }
        let value_len = if let Some(quoted) = after.strip_prefix('"') {
            quoted.find('"').map_or(after.len(), |close| close + 2)
        } else {
            after
                .find(|c: char| c.is_whitespace() || matches!(c, ',' | '}' | ']' | ')'))
                .unwrap_or(after.len())
        };
        out.push_str(MASKED);
        rest = &after[value_len..];
    }
    out.push_str(rest);
    out
}

/// A word of hex digits long enough to be bytes, or of decimal digits long
/// enough to be an identifier, becomes a marker.
fn mask_words(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.len() >= HEX_RUN && word.chars().all(|c| c.is_ascii_hexdigit()) {
            out.push_str("<bytes>");
        } else if word.len() >= DIGIT_RUN && word.chars().all(|c| c.is_ascii_digit()) {
            out.push_str("<number>");
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in line.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `[1, 2, 3, ...]` with [`LIST_RUN`] numbers or more becomes `<bytes>`.
fn mask_lists(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let (before, from_open) = rest.split_at(open);
        out.push_str(before);
        let Some(close) = from_open.find(']') else {
            rest = from_open;
            break;
        };
        let inside = &from_open[1..close];
        let numbers = inside
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .count();
        let only_numbers = inside
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c.is_whitespace());
        if only_numbers && numbers >= LIST_RUN {
            out.push_str("<bytes>");
        } else {
            out.push_str(&from_open[..=close]);
        }
        rest = &from_open[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("kantei-app-log-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn makes_the_folder_and_appends() {
        let folder = Folder::new("appends");
        let path = folder.0.join("deeper").join(FILE);
        {
            let mut log = RotatingFile::with_limits(path.clone(), 1000, 3).unwrap();
            log.write_all(b"first\n").unwrap();
        }
        let mut log = RotatingFile::with_limits(path.clone(), 1000, 3).unwrap();
        log.write_all(b"second\n").unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "first\nsecond\n");
    }

    #[test]
    fn rotates_at_the_limit_and_keeps_the_count() {
        let folder = Folder::new("rotates");
        let path = folder.0.join(FILE);
        let mut log = RotatingFile::with_limits(path, 27, 3).unwrap();
        for line in 1..=7 {
            log.write_all(format!("line {line} xxxxx\n").as_bytes())
                .unwrap();
        }
        // 13 bytes a line: two lines a file.
        assert_eq!(folder.files(), ["app.log", "app.log.1", "app.log.2"]);
        assert_eq!(folder.read("app.log"), "line 7 xxxxx\n");
        assert_eq!(folder.read("app.log.1"), "line 5 xxxxx\nline 6 xxxxx\n");
        assert_eq!(folder.read("app.log.2"), "line 3 xxxxx\nline 4 xxxxx\n");
        for name in folder.files() {
            assert!(fs::metadata(folder.0.join(name)).unwrap().len() <= 27);
        }
    }

    #[test]
    fn a_line_longer_than_the_limit_is_still_written() {
        let folder = Folder::new("long");
        let path = folder.0.join(FILE);
        let mut log = RotatingFile::with_limits(path, 10, 2).unwrap();
        log.write_all(b"short\n").unwrap();
        log.write_all(b"a line of more than ten bytes\n").unwrap();
        assert_eq!(folder.read("app.log"), "a line of more than ten bytes\n");
        assert_eq!(folder.read("app.log.1"), "short\n");
    }

    #[test]
    #[cfg(windows)]
    fn a_held_file_is_emptied_and_its_lines_kept() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        let folder = Folder::new("held");
        let path = folder.0.join(FILE);
        let mut log = RotatingFile::with_limits(path.clone(), 27, 3).unwrap();
        log.write_all(b"line 1 xxxxx\n").unwrap();
        // A reader that shares no delete: the file cannot be renamed.
        let _reader = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)
            .unwrap();
        log.write_all(b"line 2 xxxxx\n").unwrap();
        log.write_all(b"line 3 xxxxx\n").unwrap();
        assert_eq!(folder.read("app.log"), "line 3 xxxxx\n");
        assert_eq!(folder.read("app.log.1"), "line 1 xxxxx\nline 2 xxxxx\n");
        assert!(fs::metadata(&path).unwrap().len() <= 27);
    }

    #[test]
    fn a_panic_is_one_line() {
        assert_eq!(
            one_line("panicked at src\\main.rs:200:5:\nfailed to start the application"),
            "panicked at src\\main.rs:200:5: failed to start the application"
        );
        assert_eq!(one_line("one\r\ntwo\n\nthree\n"), "one two three");
    }

    #[test]
    fn masks_the_known_fields() {
        for field in MASKED_FIELDS {
            let line = format!("INFO {field}=123 kept=yes\n");
            assert_eq!(mask(&line), format!("INFO {field}=<masked> kept=yes\n"));
        }
        assert_eq!(
            mask("player=\"A Name With Spaces\" fight started\n"),
            "player=<masked> fight started\n"
        );
        assert_eq!(
            mask("{uid=7, place=\"Clock Tricks\"}"),
            "{uid=<masked>, place=\"Clock Tricks\"}"
        );
        assert_eq!(mask("UID=7"), "UID=<masked>");
        assert_eq!(mask("payload=\n"), "payload=<masked>\n");
    }

    #[test]
    fn masks_bytes_and_large_numbers() {
        assert_eq!(
            mask("message 5a5a5a5a5a5a5a5a01020304050607 did not parse\n"),
            "message <bytes> did not parse\n"
        );
        assert_eq!(mask("DEADBEEFDEADBEEFDEADBEEF"), "<bytes>");
        assert_eq!(mask("seen for 1234567890 twice"), "seen for <number> twice");
        assert_eq!(
            mask("data [90, 90, 90, 90, 90, 90, 90, 90, 90, 90, 90, 90, 90, 90, 90, 90] came"),
            "data <bytes> came"
        );
    }

    #[test]
    fn leaves_ordinary_lines_alone() {
        for line in [
            "2026-12-31T16:32:33.666123Z  INFO data directory: C:\\Users\\me\\AppData\\Roaming\\dev.kantei.desktop\n",
            "2026-12-31T16:32:35.000001Z  WARN could not hide the main window: window not found\n",
            "INFO local_ip=192.168.1.20 session_id=12 live capture started\n",
            "INFO pids=[1234, 5678] game process set changed\n",
            "INFO file=fight-20261227-153000.mp4 fight recording stopped\n",
            "WARN kind=\"effect_name\" key=\"1036\" traffic did not match: character 1036\n",
            "INFO added=13 fight logs of an older build taken in\n",
            "ERROR panicked at src\\main.rs:200:5: failed to start the application\n",
            "INFO bytes=2048 videos=3 old fight videos cleaned up\n",
            "ab=cd, [a, b] and []\n",
            "INFO test app, data directory: C:\\worktrees\\kantei-49-installed-app-392026750bdfa065\\data\n",
        ] {
            assert_eq!(mask(line), line, "{line}");
        }
    }

    #[test]
    fn the_writer_masks_whole_lines_only() {
        let mut inner = Vec::new();
        {
            let mut writer = Masking::new(&mut inner);
            writer.write_all(b"INFO ui").unwrap();
            writer.write_all(b"d=12 one\nINFO uid=13 two").unwrap();
            assert_eq!(writer.pending, b"INFO uid=13 two");
        }
        assert_eq!(inner, b"INFO uid=<masked> one\n");
    }
}
