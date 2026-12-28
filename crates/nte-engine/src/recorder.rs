//! Debug aid: a screen recording of every fight.
//!
//! With "record fights" switched on, the capture thread starts a recording of
//! the monitor the game is on when a fight starts, and stops it a few seconds
//! after the fight ends. Each fight also gets a line in `fights.jsonl` with
//! its times and the name of its video, so what the decoder read from the
//! traffic can be compared with what the game showed.
//!
//! The recording is made by `ffmpeg`, found on `PATH`, grabbing the desktop
//! the way streaming software does. Nothing touches the game's process: the
//! game's window is only looked up to learn which monitor it is on.
//!
//! Every frame is stamped with the UTC time of day, to the millisecond, and
//! the video time, in a
//! black box in the bottom-left corner, over the account id the game prints
//! there.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nte_capture::window::ScreenRect;
use serde::Serialize;
use ts_rs::TS;

use crate::clock;
use crate::combat::{CombatEvent, Fight};
use crate::location::Place;
use crate::share;

/// Database key of the "record fights" setting.
pub(crate) const RECORD_FIGHTS_SETTING: &str = "record_fights";
/// The recording goes on this long after a fight ends, so the last damage
/// numbers are on it. A fight that starts meanwhile joins the same video.
pub const POST_ROLL_US: i64 = 3_000_000;
/// No video is longer than this: ffmpeg stops by itself, whatever happens to
/// the app.
pub(crate) const MAX_SECONDS: u32 = 600;
const FRAMES_PER_SECOND: u32 = 20;
/// Window class of an Unreal Engine game's main window.
#[cfg(windows)]
pub(crate) const GAME_WINDOW_CLASS: &str = "UnrealWindow";
const STAMP_FONT: &str = "C:/Windows/Fonts/consola.ttf";
pub(crate) const LOG_NAME: &str = "fights.jsonl";
const HARDWARE_ENCODER: &str = "h264_nvenc";
/// A recording that ends by itself sooner than this never really started.
const FAILED_WITHIN: Duration = Duration::from_secs(3);
/// How long ffmpeg gets to close its file before it is killed.
const STOP_PATIENCE: Duration = Duration::from_secs(5);

/// The "record fights" setting and what it needs, for front ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecorderStatus {
    pub enabled: bool,
    /// The ffmpeg that would be used, or `None` when there is none on `PATH`.
    pub ffmpeg: Option<String>,
    /// Where videos and the fight log go.
    pub directory: String,
    /// How many days a fight's video is kept before the clean-up deletes
    /// it; `None` keeps every video.
    pub keep_days: Option<u32>,
    /// How many fight videos are in that folder now, and their size.
    pub videos: u32,
    pub video_bytes: u64,
}

/// The ffmpeg program on `PATH`, if any.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let path = std::env::var_os("PATH")?;
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())?;
    // Scoop puts a small launcher on PATH, with a `.shim` file next to it
    // naming the real program. Stopping the launcher would leave the real
    // ffmpeg running, so the real one is started directly.
    let real = fs::read_to_string(found.with_extension("shim"))
        .ok()
        .and_then(|text| shim_target(&text))
        .filter(|target| target.is_file());
    Some(real.unwrap_or(found))
}

/// The program a Scoop `.shim` file points to: its `path = "..."` line.
fn shim_target(text: &str) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "path").then(|| PathBuf::from(value.trim().trim_matches('"')))
    })
}

/// The command line that records `region` of the desktop into `output`.
fn ffmpeg_args(region: ScreenRect, hardware: bool, stamp: bool, output: &Path) -> Vec<String> {
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "gdigrab",
        "-draw_mouse",
        "0",
    ]
    .map(str::to_owned)
    .into();
    let mut option = |name: &str, value: String| {
        args.push(name.to_owned());
        args.push(value);
    };
    option("-framerate", FRAMES_PER_SECOND.to_string());
    option("-offset_x", region.x.to_string());
    option("-offset_y", region.y.to_string());
    option("-video_size", format!("{}x{}", region.width, region.height));
    option("-i", "desktop".to_owned());
    if stamp {
        // Colons inside a filter's values are escaped; `%{...}` is expanded
        // per frame by the filter itself.
        option(
            "-vf",
            format!(
                "drawtext=fontfile='{}':text='UTC %{{gmtime\\:%H.%M.%S.%3N}}  video %{{pts\\:hms}}':x=8:y=h-th-8:fontsize=26:fontcolor=white:box=1:boxcolor=black:boxborderw=6",
                STAMP_FONT.replace(':', "\\:")
            ),
        );
    }
    if hardware {
        option("-c:v", HARDWARE_ENCODER.to_owned());
        option("-preset", "p4".to_owned());
        option("-cq", "24".to_owned());
    } else {
        option("-c:v", "libx264".to_owned());
        option("-preset", "ultrafast".to_owned());
        option("-crf", "23".to_owned());
    }
    option("-pix_fmt", "yuv420p".to_owned());
    option("-t", MAX_SECONDS.to_string());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// Something that can record the game's screen.
pub(crate) trait Screen: Send {
    /// Start recording into `output`.
    fn start(&mut self, output: &Path) -> io::Result<Box<dyn Take>>;
    /// The last recording ended by itself right after starting.
    fn start_failed(&mut self) {}
}

/// One recording in progress.
pub(crate) trait Take: Send {
    /// Whether the recording has ended by itself, and after how long.
    fn ended(&mut self) -> Option<Duration>;
    /// Finish the file. Returns at once; the file is closed in the background.
    fn stop(self: Box<Self>);
}

/// The real screen: ffmpeg grabbing the monitor the game window is on.
pub(crate) struct FfmpegScreen {
    #[cfg_attr(not(windows), allow(dead_code))]
    process_names: Vec<String>,
    /// Whether the hardware encoder is used; `None` until ffmpeg was asked.
    hardware: Option<bool>,
}

impl FfmpegScreen {
    pub fn new(process_names: Vec<String>) -> Self {
        Self {
            process_names,
            hardware: None,
        }
    }

    #[cfg(windows)]
    fn region(&self) -> io::Result<ScreenRect> {
        let pids = nte_capture::process::pids_by_name(&self.process_names)?;
        nte_capture::window::monitor_of_window(&pids, GAME_WINDOW_CLASS).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "the game has no visible window")
        })
    }

    #[cfg(not(windows))]
    fn region(&self) -> io::Result<ScreenRect> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "screen recording is only built for Windows",
        ))
    }
}

/// A command that opens no console window: one would cover the game.
fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

impl Screen for FfmpegScreen {
    fn start(&mut self, output: &Path) -> io::Result<Box<dyn Take>> {
        let program = find_ffmpeg().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "ffmpeg was not found on PATH")
        })?;
        let region = self.region()?;
        let hardware = match self.hardware {
            Some(known) => known,
            None => {
                let listed = quiet(&program)
                    .args(["-hide_banner", "-encoders"])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                    .map(|out| String::from_utf8_lossy(&out.stdout).contains(HARDWARE_ENCODER))
                    .unwrap_or(false);
                self.hardware = Some(listed);
                listed
            }
        };
        let stamp = Path::new(STAMP_FONT).is_file();
        let child = quiet(&program)
            .args(ffmpeg_args(region, hardware, stamp, output))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        tracing::info!(
            file = %output.display(),
            width = region.width,
            height = region.height,
            hardware,
            "fight recording started"
        );
        Ok(Box::new(FfmpegTake {
            child,
            started: Instant::now(),
            program,
            output: output.to_path_buf(),
        }))
    }

    fn start_failed(&mut self) {
        if self.hardware == Some(true) {
            tracing::warn!(
                "the hardware encoder did not start; using the software one from now on"
            );
            self.hardware = Some(false);
        }
    }
}

struct FfmpegTake {
    child: Child,
    started: Instant,
    program: PathBuf,
    /// The Matroska file ffmpeg writes.
    output: PathBuf,
}

impl Take for FfmpegTake {
    fn ended(&mut self) -> Option<Duration> {
        match self.child.try_wait() {
            Ok(None) => None,
            _ => Some(self.started.elapsed()),
        }
    }

    fn stop(mut self: Box<Self>) {
        // ffmpeg closes its file when it reads `q`. Waiting for that must not
        // hold up the capture thread.
        let spawned = std::thread::Builder::new()
            .name("nte-recording-stop".to_owned())
            .spawn(move || {
                if let Some(mut stdin) = self.child.stdin.take() {
                    let _ = stdin.write_all(b"q\n");
                }
                let asked = Instant::now();
                let mut closed = false;
                while !closed && asked.elapsed() < STOP_PATIENCE {
                    closed = !matches!(self.child.try_wait(), Ok(None));
                    if !closed {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                if !closed {
                    tracing::warn!("ffmpeg did not finish its file in time; ending it");
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                }
                // The fight is listed with an MP4; see [`crate::share`].
                if let Err(error) = share::to_mp4(&self.program, &self.output) {
                    tracing::warn!("the recording stays a Matroska file: {error}");
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("could not stop the fight recording cleanly: {e}");
        }
    }
}

/// Record the game's monitor for `duration` into `output`, the way a fight
/// would be recorded, and say where the video is: like a fight's, a `.mkv`
/// becomes the `.mp4` of the same name. For trying the recorder without a
/// fight.
pub fn record_sample(
    process_names: Vec<String>,
    output: &Path,
    duration: Duration,
) -> io::Result<PathBuf> {
    let mut screen = FfmpegScreen::new(process_names);
    let mut take = screen.start(output)?;
    let started = Instant::now();
    while started.elapsed() < duration {
        if let Some(lasted) = take.ended() {
            return Err(io::Error::other(format!(
                "ffmpeg stopped by itself after {:.1} s",
                lasted.as_secs_f32()
            )));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    take.stop();
    // The file is closed, and turned into an MP4, in the background: done
    // when the recording is gone and the MP4 has stopped growing.
    let finished = output.with_extension("mp4");
    let asked = Instant::now();
    let mut size = None;
    while asked.elapsed() < STOP_PATIENCE * 3 {
        std::thread::sleep(Duration::from_millis(300));
        let converting = finished != output && output.exists();
        let now = fs::metadata(&finished).map(|meta| meta.len()).ok();
        if !converting && now.is_some() && now == size {
            break;
        }
        size = now;
    }
    Ok(if finished.is_file() {
        finished
    } else {
        output.to_path_buf()
    })
}

/// One line of the fight log.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LogLine<'a> {
    #[serde(flatten)]
    fight: &'a Fight,
    /// The video this fight is on, in the same folder.
    video: Option<&'a str>,
    /// Where the fight was, when the game server had said.
    place: Option<&'a Place>,
}

struct Running {
    take: Box<dyn Take>,
    file: String,
    /// When to stop, once the fight is over.
    stop_at_us: Option<i64>,
}

/// Starts and stops recordings as fights start and end.
pub(crate) struct FightRecorder {
    enabled: Arc<AtomicBool>,
    directory: PathBuf,
    screen: Box<dyn Screen>,
    running: Option<Running>,
    /// Where the player is now, and was when the fight in progress started.
    place: Option<Place>,
    fight_place: Option<Place>,
}

impl FightRecorder {
    pub fn new(enabled: Arc<AtomicBool>, directory: PathBuf, screen: Box<dyn Screen>) -> Self {
        Self {
            enabled,
            directory,
            screen,
            running: None,
            place: None,
            fight_place: None,
        }
    }

    /// Tell the recorder where the player is, for the fight log.
    pub fn set_place(&mut self, place: Option<Place>) {
        self.place = place;
    }

    /// File name of the recording in progress, if any.
    pub fn recording(&self) -> Option<&str> {
        self.running.as_ref().map(|running| running.file.as_str())
    }

    pub fn on_event(&mut self, event: &CombatEvent, now_us: i64) {
        match event {
            CombatEvent::Entered(fight) => {
                self.fight_place = self.place.clone();
                if let Some(running) = &mut self.running {
                    // Still recording the previous fight's last seconds.
                    running.stop_at_us = None;
                } else if self.enabled.load(Ordering::Relaxed) {
                    self.start(fight.started_at_us);
                }
            }
            CombatEvent::Exited(fight) => {
                let video = self.recording().map(str::to_owned);
                // Where the fight started; the server may only have said
                // during it.
                let place = self.fight_place.take().or_else(|| self.place.clone());
                if video.is_some() || self.enabled.load(Ordering::Relaxed) {
                    if let Err(e) = self.log(fight, video.as_deref(), place.as_ref()) {
                        tracing::warn!("could not write the fight log: {e}");
                    }
                }
                if let Some(running) = &mut self.running {
                    running.stop_at_us = Some(now_us + POST_ROLL_US);
                }
            }
        }
    }

    /// Call regularly: stops a recording whose last seconds have run out.
    pub fn tick(&mut self, now_us: i64) {
        let Some(running) = &mut self.running else {
            return;
        };
        if let Some(lasted) = running.take.ended() {
            if lasted < FAILED_WITHIN {
                tracing::warn!(file = %running.file, "the fight recording ended as soon as it started");
                self.screen.start_failed();
            }
            self.running = None;
        } else if running.stop_at_us.is_some_and(|at| now_us >= at) {
            self.finish();
        }
    }

    /// Stop the recording in progress now.
    pub fn finish(&mut self) {
        if let Some(running) = self.running.take() {
            tracing::info!(file = %running.file, "fight recording stopped");
            running.take.stop();
        }
    }

    fn start(&mut self, started_at_us: i64) {
        // ffmpeg writes a Matroska file, which becomes the MP4 the fight is
        // listed with once the recording is finished; see [`crate::share`].
        let stamp = clock::file_stamp(started_at_us);
        let file = format!("fight-{stamp}.mp4");
        let working = self.directory.join(format!("fight-{stamp}.mkv"));
        let started =
            fs::create_dir_all(&self.directory).and_then(|()| self.screen.start(&working));
        match started {
            Ok(take) => {
                self.running = Some(Running {
                    take,
                    file,
                    stop_at_us: None,
                });
            }
            Err(e) => tracing::warn!("could not record the fight: {e}"),
        }
    }

    fn log(&self, fight: &Fight, video: Option<&str>, place: Option<&Place>) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        let mut line = serde_json::to_string(&LogLine {
            fight,
            video,
            place,
        })?;
        line.push('\n');
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.directory.join(LOG_NAME))?
            .write_all(line.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::combat::{FightEnd, FightStart};

    const SECOND: i64 = 1_000_000;
    /// 2026-12-27 12:00:00 UTC.
    const NOON: i64 = 1_798_372_800_000_000;

    #[derive(Default)]
    struct Script {
        /// What happened, in order.
        seen: Vec<String>,
        /// The next recording ends by itself after this long.
        ends_after: Option<Duration>,
        /// Starting a recording fails.
        broken: bool,
    }

    struct FakeScreen(Arc<Mutex<Script>>);
    struct FakeTake(Arc<Mutex<Script>>, String);

    impl Screen for FakeScreen {
        fn start(&mut self, output: &Path) -> io::Result<Box<dyn Take>> {
            let mut script = self.0.lock().unwrap();
            if script.broken {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no ffmpeg"));
            }
            let name = output.file_name().unwrap().to_string_lossy().into_owned();
            script.seen.push(format!("start {name}"));
            Ok(Box::new(FakeTake(Arc::clone(&self.0), name)))
        }

        fn start_failed(&mut self) {
            self.0.lock().unwrap().seen.push("start failed".to_owned());
        }
    }

    impl Take for FakeTake {
        fn ended(&mut self) -> Option<Duration> {
            self.0.lock().unwrap().ends_after
        }

        fn stop(self: Box<Self>) {
            self.0.lock().unwrap().seen.push(format!("stop {}", self.1));
        }
    }

    struct Bench {
        script: Arc<Mutex<Script>>,
        enabled: Arc<AtomicBool>,
        directory: PathBuf,
        recorder: FightRecorder,
    }

    impl Bench {
        fn new(name: &str, enabled: bool) -> Self {
            let directory = std::env::temp_dir()
                .join(format!("nte-recorder-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&directory);
            let script = Arc::new(Mutex::new(Script::default()));
            let enabled = Arc::new(AtomicBool::new(enabled));
            let recorder = FightRecorder::new(
                Arc::clone(&enabled),
                directory.clone(),
                Box::new(FakeScreen(Arc::clone(&script))),
            );
            Self {
                script,
                enabled,
                directory,
                recorder,
            }
        }

        fn seen(&self) -> Vec<String> {
            self.script.lock().unwrap().seen.clone()
        }

        fn log(&self) -> Vec<serde_json::Value> {
            fs::read_to_string(self.directory.join(LOG_NAME))
                .unwrap_or_default()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    fn fight(start: i64, end: Option<i64>) -> Fight {
        Fight {
            started_at_us: start,
            started_by: FightStart::StateCall,
            ended_at_us: end,
            ended_by: end.map(|_| FightEnd::StateCall),
            hit_reports: 7,
            first_hit_us: Some(start),
            last_hit_us: end.map(|at| at - 2 * SECOND),
        }
    }

    #[test]
    fn a_fight_is_recorded_until_a_few_seconds_after_it_ends() {
        let mut bench = Bench::new("one", true);
        let (start, end) = (NOON, NOON + 10 * SECOND);
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(start, None)), start);
        assert_eq!(
            bench.recorder.recording(),
            Some("fight-20261227-120000.mp4")
        );
        bench.recorder.tick(start + 5 * SECOND);
        bench
            .recorder
            .on_event(&CombatEvent::Exited(fight(start, Some(end))), end);
        bench.recorder.tick(end + POST_ROLL_US - 1);
        assert_eq!(bench.seen(), ["start fight-20261227-120000.mkv"]);
        bench.recorder.tick(end + POST_ROLL_US);
        assert_eq!(
            bench.seen(),
            [
                "start fight-20261227-120000.mkv",
                "stop fight-20261227-120000.mkv"
            ]
        );
        assert_eq!(bench.recorder.recording(), None);

        let log = bench.log();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0]["video"], "fight-20261227-120000.mp4");
        assert_eq!(log[0]["startedAtUs"], start);
        assert_eq!(log[0]["endedAtUs"], end);
        assert_eq!(log[0]["startedBy"], "stateCall");
        assert_eq!(log[0]["hitReports"], 7);
    }

    #[test]
    fn the_log_says_where_each_fight_started() {
        let mut bench = Bench::new("place", true);
        let instance = Place::Instance {
            id: "DLC_equipment_001".to_owned(),
            name: Some("Clock Tricks".to_owned()),
            category: Some("Console".to_owned()),
            level: 6,
        };
        // Not known yet.
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(NOON, None)), NOON);
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(NOON, Some(NOON + SECOND))),
            NOON + SECOND,
        );
        // In an instance; the player leaves it before the fight is closed.
        bench.recorder.set_place(Some(instance));
        let start = NOON + 60 * SECOND;
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(start, None)), start);
        bench.recorder.set_place(Some(Place::OpenWorld));
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(start, Some(start + SECOND))),
            start + SECOND,
        );
        // Then one in the open world.
        let start = NOON + 120 * SECOND;
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(start, None)), start);
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(start, Some(start + SECOND))),
            start + SECOND,
        );

        let log = bench.log();
        assert!(log[0]["place"].is_null());
        assert_eq!(log[1]["place"]["kind"], "instance");
        assert_eq!(log[1]["place"]["name"], "Clock Tricks");
        assert_eq!(log[1]["place"]["level"], 6);
        assert_eq!(log[2]["place"]["kind"], "openWorld");
    }

    #[test]
    fn a_fight_that_follows_at_once_joins_the_same_video() {
        let mut bench = Bench::new("two", true);
        let second = NOON + 12 * SECOND;
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(NOON, None)), NOON);
        let first_end = NOON + 10 * SECOND;
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(NOON, Some(first_end))),
            first_end,
        );
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(second, None)), second);
        // The first fight's last seconds are long over, but a fight is on.
        bench.recorder.tick(second + 60 * SECOND);
        assert_eq!(bench.seen().len(), 1);
        let second_end = second + 70 * SECOND;
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(second, Some(second_end))),
            second_end,
        );
        bench.recorder.tick(second_end + POST_ROLL_US);
        assert_eq!(bench.seen().len(), 2);
        let videos: Vec<_> = bench
            .log()
            .iter()
            .map(|line| line["video"].clone())
            .collect();
        assert_eq!(
            videos,
            ["fight-20261227-120000.mp4", "fight-20261227-120000.mp4"]
        );
    }

    #[test]
    fn nothing_is_recorded_or_logged_while_switched_off() {
        let mut bench = Bench::new("off", false);
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(NOON, None)), NOON);
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(NOON, Some(NOON + SECOND))),
            NOON + SECOND,
        );
        bench.recorder.tick(NOON + 60 * SECOND);
        assert!(bench.seen().is_empty());
        assert!(!bench.directory.exists());

        // Switched on mid-session: the next fight is recorded.
        bench.enabled.store(true, Ordering::Relaxed);
        bench.recorder.on_event(
            &CombatEvent::Entered(fight(NOON + 90 * SECOND, None)),
            NOON + 90 * SECOND,
        );
        assert_eq!(bench.seen(), ["start fight-20261227-120130.mkv"]);
        // Switched off mid-fight: this fight is still finished and logged.
        bench.enabled.store(false, Ordering::Relaxed);
        let end = NOON + 95 * SECOND;
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(NOON + 90 * SECOND, Some(end))),
            end,
        );
        bench.recorder.tick(end + POST_ROLL_US);
        assert_eq!(bench.seen().len(), 2);
        assert_eq!(bench.log().len(), 1);
    }

    #[test]
    fn a_fight_is_logged_without_a_video_when_recording_cannot_start() {
        let mut bench = Bench::new("broken", true);
        bench.script.lock().unwrap().broken = true;
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(NOON, None)), NOON);
        assert_eq!(bench.recorder.recording(), None);
        bench.recorder.on_event(
            &CombatEvent::Exited(fight(NOON, Some(NOON + SECOND))),
            NOON + SECOND,
        );
        let log = bench.log();
        assert_eq!(log.len(), 1);
        assert!(log[0]["video"].is_null());
    }

    #[test]
    fn a_recording_that_dies_at_once_is_reported_and_forgotten() {
        let mut bench = Bench::new("dies", true);
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(NOON, None)), NOON);
        bench.script.lock().unwrap().ends_after = Some(Duration::from_millis(400));
        bench.recorder.tick(NOON + SECOND);
        assert_eq!(bench.recorder.recording(), None);
        assert_eq!(
            bench.seen(),
            ["start fight-20261227-120000.mkv", "start failed"]
        );

        // One that ran its full length just ends.
        bench.script.lock().unwrap().ends_after = None;
        bench.recorder.on_event(
            &CombatEvent::Entered(fight(NOON + 60 * SECOND, None)),
            NOON + 60 * SECOND,
        );
        bench.script.lock().unwrap().ends_after = Some(Duration::from_secs(600));
        bench.recorder.tick(NOON + 700 * SECOND);
        assert_eq!(bench.recorder.recording(), None);
        assert_eq!(bench.seen().len(), 3);
    }

    #[test]
    fn finishing_stops_the_recording_at_once() {
        let mut bench = Bench::new("finish", true);
        bench
            .recorder
            .on_event(&CombatEvent::Entered(fight(NOON, None)), NOON);
        bench.recorder.finish();
        bench.recorder.finish();
        assert_eq!(
            bench.seen(),
            [
                "start fight-20261227-120000.mkv",
                "stop fight-20261227-120000.mkv"
            ]
        );
    }

    #[test]
    fn the_command_line_grabs_the_given_monitor() {
        let region = ScreenRect {
            x: 2560,
            y: 60,
            width: 1920,
            height: 1080,
        };
        let args = ffmpeg_args(region, true, true, Path::new("out.mkv"));
        let joined = args.join(" ");
        assert!(joined.contains("-f gdigrab -draw_mouse 0 -framerate 20 -offset_x 2560 -offset_y 60 -video_size 1920x1080 -i desktop"));
        assert!(joined.contains("-c:v h264_nvenc"));
        assert!(joined.contains("fontfile='C\\:/Windows/Fonts/consola.ttf'"));
        assert!(joined.contains("%{gmtime\\:%H.%M.%S.%3N}"));
        assert!(joined.ends_with("-t 600 out.mkv"));

        let plain = ffmpeg_args(region, false, false, Path::new("out.mkv")).join(" ");
        assert!(plain.contains("-c:v libx264 -preset ultrafast"));
        assert!(!plain.contains("drawtext"));
    }

    #[test]
    fn a_scoop_shim_names_the_real_program() {
        let shim = "path = \"C:\\Users\\me\\scoop\\apps\\ffmpeg\\current\\bin\\ffmpeg.exe\"\nargs = -hide_banner\n";
        assert_eq!(
            shim_target(shim),
            Some(PathBuf::from(
                "C:\\Users\\me\\scoop\\apps\\ffmpeg\\current\\bin\\ffmpeg.exe"
            ))
        );
        assert_eq!(shim_target("nothing here"), None);
    }
}
