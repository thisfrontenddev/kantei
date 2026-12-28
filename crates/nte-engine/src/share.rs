//! MP4 files of fight videos: the recording itself, and a small copy to send.
//!
//! ffmpeg records into a Matroska file, which stays readable when the app is
//! ended in the middle of a fight. Once a recording is finished it is turned
//! into an MP4 with the same pictures (nothing is encoded again), because
//! that is what other programs open, and the Matroska file is removed.
//!
//! The small copy is the same video encoded again to fit in about 9 MB, the
//! most a free chat upload takes: the longer the video, the lower its
//! resolution. It sits next to the video as `<name>-small.mp4`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// One conversion at a time, whoever asks: the recorder as a fight ends, or
/// the page.
static WORK: Mutex<()> = Mutex::new(());

/// What a small copy's file name ends in, before `.mp4`.
const SMALL_SUFFIX: &str = "-small";
/// The bits a small copy may take: 9 MiB, less what the file format adds.
const SMALL_BITS: f64 = 9.0 * 1_048_576.0 * 8.0 * 0.97;
/// A short video does not get more than this, in kbit/s.
const MOST_KBPS: f64 = 8_000.0;
/// Below this nothing can be made out: a very long video gets it anyway and
/// its copy is larger than 9 MB.
const LEAST_KBPS: f64 = 350.0;

/// How a small copy is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Plan {
    pub kbps: u32,
    /// The most lines it has; a smaller video is not enlarged.
    pub height: u32,
}

/// The encoding that makes a video of this length fit.
pub(crate) fn plan(length_us: i64) -> Plan {
    let seconds = (length_us as f64 / 1e6).max(1.0);
    let kbps = (SMALL_BITS / seconds / 1_000.0).clamp(LEAST_KBPS, MOST_KBPS);
    let height = if kbps >= 2_200.0 {
        1080
    } else if kbps >= 1_000.0 {
        720
    } else {
        480
    };
    Plan {
        kbps: kbps as u32,
        height,
    }
}

/// A video's file name without `.mkv` or `.mp4` and without the small copy's
/// ending: what a recording and its copies have in common.
pub(crate) fn stem(name: &str) -> &str {
    let name = name
        .strip_suffix(".mp4")
        .or_else(|| name.strip_suffix(".mkv"))
        .unwrap_or(name);
    name.strip_suffix(SMALL_SUFFIX).unwrap_or(name)
}

/// Where the small copy of a video goes.
pub(crate) fn small_of(video: &Path) -> PathBuf {
    let name = video.file_name().unwrap_or_default().to_string_lossy();
    video.with_file_name(format!("{}{SMALL_SUFFIX}.mp4", stem(&name)))
}

/// The length ffmpeg prints for a file: `Duration: 00:00:28.40, start: …`.
pub(crate) fn parse_duration(text: &str) -> Option<i64> {
    let stamp = text.split("Duration: ").nth(1)?.split(',').next()?.trim();
    let mut parts = stamp.split(':');
    let hours: i64 = parts.next()?.parse().ok()?;
    let minutes: i64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some((hours * 3_600 + minutes * 60) * 1_000_000 + (seconds * 1e6).round() as i64)
}

/// ffmpeg without a window, and behind the game when both want the
/// processor.
fn ffmpeg(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .args(["-hide_banner", "-nostdin", "-y"]);
    command
}

/// Run ffmpeg to the end; what it printed, or why it failed.
fn run(mut command: Command, what: &str) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|error| format!("could not start ffmpeg to {what}: {error}"))?;
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.status.success() {
        return Ok(said);
    }
    let reason = said
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("it gave no reason");
    Err(format!("ffmpeg could not {what}: {reason}"))
}

/// Put a finished file in place under its own name, dated like the video it
/// was made from: the clean-up of old videos goes by that date.
fn put(part: &Path, made_from: &Path, to: &Path) -> Result<(), String> {
    let written = fs::metadata(part).map(|file| file.len()).unwrap_or(0);
    if written == 0 {
        let _ = fs::remove_file(part);
        return Err("ffmpeg wrote an empty file".to_owned());
    }
    if let Ok(date) = fs::metadata(made_from).and_then(|file| file.modified()) {
        let _ = fs::File::options()
            .write(true)
            .open(part)
            .and_then(|file| file.set_modified(date));
    }
    fs::rename(part, to).map_err(|error| format!("could not name the new file: {error}"))
}

/// Turn a finished Matroska recording into the MP4 of the same name and
/// remove the recording. The pictures are copied as they are. When the MP4
/// is there already and the recording is not, that MP4 is the answer.
pub(crate) fn to_mp4(program: &Path, recording: &Path) -> Result<PathBuf, String> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    let mp4 = recording.with_extension("mp4");
    if mp4 == recording {
        // Nothing to turn into anything.
        return Ok(mp4);
    }
    if !recording.is_file() {
        return if mp4.is_file() {
            Ok(mp4)
        } else {
            Err("the recording is not there any more".to_owned())
        };
    }
    let part = recording.with_extension("mp4.part");
    let mut command = ffmpeg(program);
    command
        .arg("-i")
        .arg(recording)
        .args(["-map", "0:v:0", "-c", "copy", "-movflags", "+faststart"])
        .args(["-f", "mp4"])
        .arg(&part);
    if let Err(error) = run(command, "make the MP4") {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    put(&part, recording, &mp4)?;
    if let Err(error) = fs::remove_file(recording) {
        tracing::warn!(
            "the MP4 is made, but {} could not be removed: {error}",
            recording.display()
        );
    }
    Ok(mp4)
}

/// A video and its small copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    /// The video itself: an MP4.
    pub video: PathBuf,
    pub small: PathBuf,
    pub small_bytes: u64,
    /// The small copy was made now; false when it was there already.
    pub made: bool,
}

/// The small copy of an MP4, made when it is not there yet.
fn small(program: &Path, video: &Path) -> Result<(PathBuf, bool), String> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    let small = small_of(video);
    if fs::metadata(&small).is_ok_and(|file| file.len() > 0) {
        return Ok((small, false));
    }
    // ffmpeg ends with an error when given nothing to write, having said
    // what the file is.
    let mut look = ffmpeg(program);
    look.arg("-i").arg(video);
    let said = look
        .output()
        .map_err(|error| format!("could not start ffmpeg: {error}"))?;
    let length_us = parse_duration(&String::from_utf8_lossy(&said.stderr))
        .ok_or("ffmpeg could not tell how long the video is")?;
    let plan = plan(length_us);

    let part = small.with_extension("mp4.part");
    let log = std::env::temp_dir().join(format!("nte-small-{}", std::process::id()));
    let pass = |number: &str| {
        let mut command = ffmpeg(program);
        command
            .args(["-loglevel", "error", "-i"])
            .arg(video)
            .args(["-map", "0:v:0", "-vf"])
            // The comma is the filter's own, not the next filter's.
            .arg(format!("scale=-2:min({}\\,ih):flags=lanczos", plan.height))
            .args(["-c:v", "libx264", "-preset", "slow", "-b:v"])
            .arg(format!("{}k", plan.kbps))
            .args(["-pass", number, "-passlogfile"])
            .arg(&log)
            .args(["-pix_fmt", "yuv420p", "-an"]);
        command
    };
    let mut first = pass("1");
    first.args(["-f", "null", "-"]);
    let mut second = pass("2");
    second
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&part);
    let made = run(first, "read the video").and_then(|_| run(second, "make the small copy"));
    for ending in ["-0.log", "-0.log.mbtree"] {
        let mut name = log.clone().into_os_string();
        name.push(ending);
        let _ = fs::remove_file(name);
    }
    if let Err(error) = made {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    put(&part, video, &small)?;
    Ok((small, true))
}

/// Make a video ready to send: a Matroska recording becomes its MP4, and
/// the small copy is made next to it unless it is there already. This can
/// take as long as the video does.
pub fn share_video(program: &Path, video: &Path) -> Result<Shared, String> {
    let is_recording = video
        .extension()
        .is_some_and(|extension| extension == "mkv");
    let video = if is_recording {
        to_mp4(program, video)?
    } else {
        video.to_path_buf()
    };
    let (small, made) = small(program, &video)?;
    Ok(Shared {
        small_bytes: fs::metadata(&small).map(|file| file.len()).unwrap_or(0),
        video,
        small,
        made,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000;

    #[test]
    fn a_longer_video_gets_fewer_bits_and_lines() {
        // 28.4 s: the fight this was tuned on.
        assert_eq!(
            plan(28_400_000),
            Plan {
                kbps: 2_578,
                height: 1080
            }
        );
        assert_eq!(plan(60 * SECOND).height, 720);
        assert_eq!(plan(120 * SECOND).height, 480);
        // Too short or too long to go by the size alone.
        assert_eq!(plan(2 * SECOND).kbps, 8_000);
        assert_eq!(plan(0).kbps, 8_000);
        assert_eq!(
            plan(600 * SECOND),
            Plan {
                kbps: 350,
                height: 480
            }
        );
    }

    #[test]
    fn the_length_is_read_from_what_ffmpeg_prints() {
        let said = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:01:28.40, start: 0.000000, bitrate: 15959 kb/s\n";
        assert_eq!(parse_duration(said), Some(88_400_000));
        assert_eq!(parse_duration("  Duration: N/A, start: 0.0"), None);
        assert_eq!(parse_duration("a.mp4: No such file or directory"), None);
    }

    #[test]
    fn a_recording_and_its_copies_share_a_stem() {
        for name in [
            "fight-20261228-015441.mkv",
            "fight-20261228-015441.mp4",
            "fight-20261228-015441-small.mp4",
        ] {
            assert_eq!(stem(name), "fight-20261228-015441");
        }
        assert_eq!(
            small_of(Path::new("recordings/fight-1.mp4")),
            Path::new("recordings/fight-1-small.mp4")
        );
    }
}
