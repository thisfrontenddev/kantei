//! `nte`: drive the companion engine from a terminal.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use nte_engine::{
    diagnose, read_pull_history, utc_date_time, Direction, Engine, EngineConfig, GameBoard,
    LiveOptions, Mode, Names, PacketSummary, PullEntry, PullHistory, PullOrigin, PullSummary,
    RewardKind, Transport, NAMES_FILE, PULL_RULES,
};

#[derive(Parser)]
#[command(
    name = "nte",
    version,
    about = "Kantei: capture and inspect game traffic"
)]
struct Cli {
    /// Where captures and the database live (defaults to the desktop app's folder).
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check whether this machine is ready to capture.
    Doctor,
    /// Capture the game's traffic until Ctrl+C. Needs an administrator terminal.
    Capture {
        /// Keep every packet on the interface, not only the game's.
        #[arg(long)]
        all: bool,
        /// Stop cleanly once this file exists. Lets a normal terminal end a
        /// capture that runs in an administrator window.
        #[arg(long, value_name = "FILE")]
        stop_file: Option<PathBuf>,
    },
    /// Print the packets in a pcap file.
    Inspect {
        file: PathBuf,
        /// Maximum number of packets to print.
        #[arg(long, default_value_t = 40)]
        limit: usize,
        /// Only print packets that carry a label or readable strings.
        #[arg(long)]
        interesting: bool,
    },
    /// List the pull history stored from every capture so far, or the pages
    /// found in one capture file.
    Pulls {
        /// Read every recorded capture again before listing. Use it after an
        /// update that reads more from the same traffic.
        #[arg(long, conflicts_with = "file")]
        rescan: bool,
        /// Read this capture file alone instead of the stored history.
        file: Option<PathBuf>,
        /// Maximum number of entries to print (0 prints all).
        #[arg(long, default_value_t = 25)]
        limit: usize,
        /// Also write every entry to this CSV file.
        #[arg(long, value_name = "FILE")]
        csv: Option<PathBuf>,
    },
    /// Count the remote calls in a pcap file, per sender and channel: the
    /// starting point for decoding what the game does.
    Calls {
        file: PathBuf,
        /// Only messages from this many seconds into the capture.
        #[arg(long)]
        from: Option<f64>,
        /// Only messages up to this many seconds into the capture.
        #[arg(long)]
        to: Option<f64>,
    },
    /// List the fights in a pcap file: when each started and ended, and
    /// what told them apart.
    Fights { file: PathBuf },
    /// List the hits in a pcap file, fight by fight: who hit whom, for how
    /// much, and what health was left.
    Hits {
        file: PathBuf,
        /// Only this fight, by its number in `nte fights`.
        #[arg(long, value_name = "NUMBER")]
        fight: Option<usize>,
        /// Most hits to print per fight (0 prints all).
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Also write every hit to this CSV file.
        #[arg(long, value_name = "FILE")]
        csv: Option<PathBuf>,
    },
    /// List the stored fights, print one, or read them again from their
    /// captures after an update that reads more from the same traffic.
    Log {
        /// A fight, by its number in the list. Without one, the latest
        /// fights are listed.
        fight: Option<i64>,
        /// Most fights to list (0 lists all).
        #[arg(long, default_value_t = 25)]
        limit: usize,
        /// Read the fight's hits again from its capture and keep the
        /// result; without a number, every stored fight's.
        #[arg(long)]
        reread: bool,
        /// Write the fight's whole record (key presses, skill calls, hits)
        /// to this JSON file.
        #[arg(long, value_name = "FILE", requires = "fight")]
        json: Option<PathBuf>,
    },
    /// Print what the game says a character's abilities do: which input
    /// casts what, what it inflicts and how its damage adds up. Read it
    /// before reading that character's hits.
    Kit {
        /// A character's name or id, such as Zankou or 1036. Without one,
        /// the characters that have a kit are listed.
        character: Option<String>,
        /// Leave out passives and traits.
        #[arg(long)]
        active: bool,
    },
    /// Show or switch the debug setting that records the screen during
    /// fights. A running app picks a change up when it is next started.
    RecordFights {
        /// `on` or `off`; leave out to only show the setting.
        #[arg(value_parser = ["on", "off"])]
        switch: Option<String>,
    },
    /// Make a fight video ready to send, as "Show in Explorer" does in the
    /// app: a Matroska recording becomes an MP4 in its place, and a small
    /// copy (about 9 MB) is made next to it.
    Share {
        /// The video: `fight-….mkv` or `fight-….mp4`.
        video: PathBuf,
    },
    /// Record the game's monitor for a few seconds, the way a fight is
    /// recorded. For trying the fight recorder; the game must be running.
    Record {
        /// The video to write.
        out: PathBuf,
        #[arg(long, default_value_t = 4)]
        seconds: u64,
    },
    /// List recorded capture sessions.
    Sessions,
    /// Write synthetic traffic to a pcap file, for trying the tools without
    /// the game: 30 seconds with one fight in the middle.
    Sample {
        out: PathBuf,
        /// Write a call under another number, as a game update moves one:
        /// `822=823` moves the fight state call, `74=75` the skill call.
        /// Then `nte drift <out>` reports the move.
        #[arg(long, value_name = "FROM=TO", value_parser = parse_move)]
        move_call: Vec<nte_engine::sample::Move>,
    },
    /// Print the drift reports: where the game's traffic did not match what
    /// Kantei knows. From the data folder's database, or read anew from one
    /// capture file.
    Drift {
        /// Read this capture file instead of the stored reports.
        file: Option<PathBuf>,
        /// With a file: also store its reports in the data folder, so the
        /// app shows them.
        #[arg(long, requires = "file")]
        keep: bool,
    },
    /// For developers: rebuild the built-in name tables from the game's
    /// data files. Run it from the repository root after updating the
    /// game data (scripts/update-assets.ps1), then rebuild the app.
    Tables {
        /// The extracted game data: a clone of Waifus-Grace/NTE_Assets.
        /// Without it, the folder KANTEI_ASSETS names, else
        /// Projects/nte-assets in your home folder.
        #[arg(long, value_name = "DIR")]
        assets: Option<PathBuf>,
        /// Where the tables are written, and where names.fallback.json is read.
        #[arg(long, value_name = "DIR", default_value = "crates/nte-engine/data")]
        out: PathBuf,
        /// Which of the game's languages to take names from.
        #[arg(long, default_value = "en")]
        language: String,
        /// Write nothing; fail if the tables on disk are out of date.
        #[arg(long)]
        check: bool,
        /// Look around instead of generating: list the data tables whose
        /// path has these words.
        #[arg(long, value_name = "WORDS", conflicts_with_all = ["check", "describe", "text"])]
        find: Option<String>,
        /// Look around instead of generating: the columns of one data
        /// table, by its path as --find prints it.
        #[arg(long, value_name = "TABLE", conflicts_with_all = ["check", "text"])]
        describe: Option<String>,
        /// With --describe: print this one row in full.
        #[arg(long, value_name = "ID", requires = "describe")]
        row: Option<String>,
        /// Look around instead of generating: the game texts whose key or
        /// wording has these words.
        #[arg(long, value_name = "WORDS", conflicts_with = "check")]
        text: Option<String>,
        /// Copy the pictures of the characters, their abilities and the
        /// Esper Cycle's effects here, with a list of the characters
        /// (characters.json), instead of generating the tables.
        #[arg(long, value_name = "DIR", conflicts_with_all = ["check", "find", "describe", "text"])]
        icons: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();
    let cli = Cli::parse();

    match cli.command {
        Command::Doctor => doctor(cli.data_dir),
        Command::Capture { all, stop_file } => capture(open_engine(cli.data_dir)?, all, stop_file),
        Command::Inspect {
            file,
            limit,
            interesting,
        } => inspect(open_engine(cli.data_dir)?, file, limit, interesting),
        Command::Pulls {
            rescan,
            file,
            limit,
            csv,
        } => {
            let data_dir = resolve_data_dir(cli.data_dir)?;
            let names = Names::load(&data_dir)?;
            let (source, history, game) = match file {
                Some(file) => {
                    let history = read_pull_history(&file, &names)
                        .with_context(|| format!("could not read {}", file.display()))?;
                    (file.display().to_string(), history, Vec::new())
                }
                None => {
                    let engine = open_engine(Some(data_dir.clone()))?;
                    if rescan {
                        engine.rescan_pulls()?;
                    }
                    let report = engine.pull_report(None)?;
                    (
                        "Stored pull history".to_owned(),
                        report.history,
                        report.game_boards,
                    )
                }
            };
            pulls(
                &source,
                &history,
                &game,
                &names,
                &data_dir,
                limit,
                csv.as_deref(),
            )
        }
        Command::Calls { file, from, to } => print_calls(&file, from, to),
        Command::Fights { file } => print_fights(&file),
        Command::Hits {
            file,
            fight,
            limit,
            csv,
        } => print_hits(&file, fight, limit, csv.as_deref()),
        Command::Log {
            fight,
            limit,
            reread,
            json,
        } => fight_log(
            &open_engine(cli.data_dir)?,
            fight,
            limit,
            reread,
            json.as_deref(),
        ),
        Command::Kit { character, active } => print_kit(character.as_deref(), active),
        Command::Record { out, seconds } => record(&out, seconds),
        Command::Share { video } => share(&video),
        Command::RecordFights { switch } => record_fights(open_engine(cli.data_dir)?, switch),
        Command::Sessions => sessions(open_engine(cli.data_dir)?),
        Command::Tables {
            assets,
            language,
            find,
            describe,
            row,
            text,
            ..
        } if find.is_some() || describe.is_some() || text.is_some() => survey(
            &game_data(assets)?,
            &language,
            find.as_deref(),
            describe.as_deref(),
            row.as_deref(),
            text.as_deref(),
        ),
        Command::Tables {
            assets,
            language,
            icons: Some(icons),
            ..
        } => copy_icons(&game_data(assets)?, &language, &icons),
        Command::Tables {
            assets,
            out,
            language,
            check,
            ..
        } => tables(&game_data(assets)?, &out, &language, check),
        Command::Sample { out, move_call } => {
            let count = nte_engine::sample::write_pcap(&out, &move_call)
                .with_context(|| format!("could not write {}", out.display()))?;
            println!("Wrote {count} synthetic packets to {}", out.display());
            for (from, to) in &move_call {
                println!("Call {from} is written as {to}.");
            }
            Ok(())
        }
        Command::Drift { file, keep } => drift(cli.data_dir, file.as_deref(), keep),
    }
}

/// `FROM=TO`, two call numbers.
fn parse_move(text: &str) -> Result<nte_engine::sample::Move, String> {
    let (from, to) = text
        .split_once('=')
        .ok_or_else(|| format!("expected FROM=TO, got {text}"))?;
    let number = |part: &str| {
        part.trim()
            .parse::<u32>()
            .map_err(|_| format!("{part} is not a call number"))
    };
    Ok((number(from)?, number(to)?))
}

/// The drift reports of the data folder, or of one capture file.
fn drift(data_dir: Option<PathBuf>, file: Option<&Path>, keep: bool) -> Result<()> {
    let reports = match file {
        Some(file) => {
            let data_dir = resolve_data_dir(data_dir)?;
            let names = Names::load(&data_dir)?;
            let reports = nte_engine::read_drift(file, names)
                .with_context(|| format!("could not read {}", file.display()))?;
            if keep {
                let engine = open_engine(Some(data_dir))?;
                engine.keep_drift(&reports)?;
                println!(
                    "Kept {} reports in {}",
                    reports.len(),
                    engine.data_dir().display()
                );
            }
            println!("{}: {} drift reports", file.display(), reports.len());
            reports
        }
        None => {
            let engine = open_engine(data_dir)?;
            let reports = engine.drift_reports()?;
            println!(
                "{}: {} drift reports",
                engine.data_dir().display(),
                reports.len()
            );
            reports
        }
    };
    if reports.is_empty() {
        println!("The traffic matched what Kantei knows.");
        return Ok(());
    }
    for report in &reports {
        println!();
        println!("{} ({}, key {})", report.title, report.kind, report.key);
        println!("  kantei      : {}", report.kantei_version);
        println!("  game data   : {}", report.game_data_version);
        println!(
            "  game client : {}",
            report
                .game_version
                .as_deref()
                .unwrap_or("not in the traffic")
        );
        println!("  expected    : {}", report.expected);
        println!("  came        : {}", report.came);
        println!(
            "  seen        : {} {}, {} to {}",
            report.count,
            if report.count == 1 { "time" } else { "times" },
            utc_clock(report.first_seen_us),
            utc_clock(report.last_seen_us)
        );
        if let Some(session) = report.session_id {
            println!("  capture     : #{session}");
        }
        println!("  sample      :");
        for line in report.sample.lines() {
            println!("    {line}");
        }
    }
    println!();
    println!(
        "Reports stay on this machine. A sample holds the numbers and sizes of calls, or up to \
         48 bytes of one message from its known part on."
    );
    Ok(())
}

fn resolve_data_dir(explicit: Option<PathBuf>) -> Result<PathBuf> {
    explicit
        .or_else(nte_engine::default_data_dir)
        .context("could not determine a data directory; pass --data-dir")
}

fn open_engine(data_dir: Option<PathBuf>) -> Result<Engine> {
    let data_dir = resolve_data_dir(data_dir)?;
    Engine::new(EngineConfig::new(data_dir.clone()))
        .with_context(|| format!("could not open the data directory {}", data_dir.display()))
}

fn doctor(data_dir: Option<PathBuf>) -> Result<()> {
    let config = EngineConfig::new(resolve_data_dir(data_dir)?);
    let report = diagnose(&config.process_names);
    let mark = |ok: bool| if ok { "ok  " } else { "FAIL" };

    println!("Data directory : {}", config.data_dir.display());
    println!(
        "[{}] Platform      : {}",
        mark(report.supported),
        if report.supported {
            "live capture supported"
        } else {
            "live capture is only implemented on Windows"
        }
    );
    println!(
        "[{}] Administrator : {}",
        mark(report.elevated),
        if report.elevated {
            "yes"
        } else {
            "no - live capture needs an administrator terminal"
        }
    );
    match (&report.local_ip, &report.local_ip_error) {
        (Some(ip), _) => println!("[{}] Capture address: {ip}", mark(true)),
        (None, error) => println!(
            "[{}] Capture address: {}",
            mark(false),
            error.as_deref().unwrap_or("unknown")
        ),
    }
    let names = report.process_names.join(", ");
    if report.game_pids.is_empty() {
        println!("[    ] Game          : {names} is not running (start it to see its sockets)");
    } else {
        println!(
            "[ok  ] Game          : {names} running, pid {:?}",
            report.game_pids
        );
        println!("       UDP ports     : {:?}", report.game_udp_ports);
        println!("       TCP ports     : {:?}", report.game_tcp_ports);
    }
    Ok(())
}

fn capture(engine: Engine, all: bool, stop_file: Option<PathBuf>) -> Result<()> {
    if let Some(file) = stop_file.as_deref().filter(|file| file.exists()) {
        bail!(
            "the stop file {} already exists; delete it first",
            file.display()
        );
    }
    let stop = Arc::new(AtomicBool::new(false));
    ctrlc::set_handler({
        let stop = Arc::clone(&stop);
        move || stop.store(true, Ordering::Relaxed)
    })
    .context("could not install the Ctrl+C handler")?;

    let status = engine.start_live(LiveOptions { capture_all: all })?;
    println!(
        "Capturing on {} into {}",
        status.local_ip.as_deref().unwrap_or("?"),
        status.source.as_deref().unwrap_or("?")
    );
    println!("Press Ctrl+C to stop.");

    let mut last_id = None;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        if stop_file.as_deref().is_some_and(|file| file.exists()) {
            break;
        }
        let poll = engine.poll(last_id, 0);
        last_id = poll.last_id.or(last_id);
        if poll.status.mode != Mode::Live {
            let reason = poll
                .status
                .last_error
                .unwrap_or_else(|| "unknown reason".into());
            bail!("capture stopped: {reason}");
        }
        let game = if !poll.status.filtering {
            "all traffic".to_owned()
        } else if poll.status.game_pids.is_empty() {
            "waiting for the game".to_owned()
        } else {
            format!("game pid {:?}", poll.status.game_pids)
        };
        println!(
            "in {:>7} pkts {:>10} B | out {:>7} pkts {:>10} B | {} flows | ignored {} | {game}",
            poll.stats.packets_in,
            poll.stats.bytes_in,
            poll.stats.packets_out,
            poll.stats.bytes_out,
            poll.stats.flow_count,
            poll.status.ignored_packets,
        );
    }

    let status = engine.stop();
    println!(
        "Stopped. Capture saved to {}",
        status.source.as_deref().unwrap_or("?")
    );
    Ok(())
}

fn print_packet(packet: &PacketSummary, origin_us: i64) {
    let seconds = (packet.ts_us - origin_us) as f64 / 1_000_000.0;
    let arrow = match packet.direction {
        Direction::Outbound => "->",
        Direction::Inbound => "<-",
    };
    let transport = match packet.transport {
        Transport::Udp => "udp",
        Transport::Tcp => "tcp",
    };
    let mut notes = packet.label.clone().unwrap_or_default();
    if !packet.strings.is_empty() {
        if !notes.is_empty() {
            notes.push_str("  ");
        }
        notes.push_str(&packet.strings.join(", "));
    }
    println!(
        "{:>6} {seconds:>9.3}s {transport} :{:<5} {arrow} {:<21} {:>5} B  {notes}",
        packet.id, packet.local_port, packet.remote, packet.len
    );
}

fn inspect(engine: Engine, file: PathBuf, limit: usize, interesting: bool) -> Result<()> {
    let status = engine
        .open_capture(&file)
        .with_context(|| format!("could not read {}", file.display()))?;
    let poll = engine.poll(None, usize::MAX);
    let origin = status.started_at_us.unwrap_or(0);

    println!(
        "{}: {} packets, {} flows, local address {}",
        file.display(),
        poll.packets.len(),
        poll.stats.flow_count,
        status.local_ip.as_deref().unwrap_or("unknown")
    );
    let mut printed = 0;
    for packet in &poll.packets {
        if interesting && packet.label.is_none() && packet.strings.is_empty() {
            continue;
        }
        if printed == limit {
            println!("... (use --limit to print more)");
            break;
        }
        print_packet(packet, origin);
        printed += 1;
    }
    Ok(())
}

/// Count occurrences and list them most frequent first, e.g. `a 3, b 1`.
fn tally<'a>(values: impl Iterator<Item = &'a str>) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for value in values {
        match counts.iter_mut().find(|(name, _)| *name == value) {
            Some((_, count)) => *count += 1,
            None => counts.push((value, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    counts
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// How an entry was earned, short enough for a table column.
fn origin_label(entry: &PullEntry) -> String {
    match entry.origin {
        PullOrigin::Dice => format!("dice {}", entry.roll),
        PullOrigin::PointsGift => "points".to_owned(),
        PullOrigin::ChaseReward => "chase".to_owned(),
        PullOrigin::Unknown => format!("? {}", entry.roll),
    }
}

/// The display name when known, otherwise the raw id.
fn display_name<'a>(names: &'a Names, id: &'a str) -> &'a str {
    names.get(id).map_or(id, |info| info.name.as_str())
}

fn pulls_csv(entries: &[PullEntry], names: &Names) -> String {
    let mut out = String::from(
        "page,slot,time,board,banner,pool,roll,origin,kind,rank,name,reward,quantity,bonus\n",
    );
    for entry in entries {
        let page = entry.page.map(|page| page.to_string()).unwrap_or_default();
        let bonus: Vec<&str> = entry
            .bonus
            .iter()
            .map(|id| display_name(names, id))
            .collect();
        let fields = [
            page,
            entry.slot.to_string(),
            entry.time.clone(),
            csv_field(entry.banner_name.as_deref().unwrap_or_default()),
            csv_field(&entry.banner),
            csv_field(&entry.pool),
            entry.roll.to_string(),
            origin_label(entry),
            entry.kind.label().to_owned(),
            entry.rank.clone().unwrap_or_default(),
            csv_field(entry.name.as_deref().unwrap_or_default()),
            csv_field(&entry.reward),
            entry.quantity.to_string(),
            csv_field(&bonus.join(";")),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

/// Counts per rank for each kind of reward, e.g. `characters S 7, A 42`.
fn rank_summary(entries: &[PullEntry]) -> String {
    const KINDS: [(RewardKind, &str); 4] = [
        (RewardKind::Character, "characters"),
        (RewardKind::Arc, "arcs"),
        (RewardKind::Cosmetic, "cosmetics"),
        (RewardKind::Item, "items"),
    ];
    let mut parts = Vec::new();
    for (kind, label) in KINDS {
        let mut ranks: Vec<(&str, usize)> = Vec::new();
        for entry in entries.iter().filter(|entry| entry.kind == kind) {
            let rank = entry.rank.as_deref().unwrap_or("?");
            match ranks.iter_mut().find(|(name, _)| *name == rank) {
                Some((_, count)) => *count += 1,
                None => ranks.push((rank, 1)),
            }
        }
        if ranks.is_empty() {
            continue;
        }
        // S first, then A, B, ...; unknown last.
        ranks.sort_by_key(|(rank, _)| match *rank {
            "S" => 0,
            "?" => 2,
            _ => 1,
        });
        let counts: Vec<String> = ranks
            .iter()
            .map(|(rank, count)| format!("{rank} {count}"))
            .collect();
        parts.push(format!("{label} {}", counts.join(", ")));
    }
    parts.join(" | ")
}

/// The board's display name when known, otherwise its id.
fn board_label(entry: &PullEntry) -> &str {
    entry.banner_name.as_deref().unwrap_or(&entry.banner)
}

/// The pity counters of one kind of board, as counted by the engine.
fn print_summary(summary: &PullSummary) {
    let at_least = |open: bool| if open { "at least " } else { "" };
    println!(
        "{}: {} dice rolls, {} Points Gifts",
        summary.label, summary.dice_rolls, summary.points_gifts
    );
    for pull in &summary.s_characters {
        println!(
            "  {}  {:<18} {:<10} {}{} dice roll{}",
            pull.time,
            pull.banner_name.as_deref().unwrap_or(&pull.banner),
            pull.name.as_deref().unwrap_or(&pull.reward),
            at_least(pull.open),
            pull.rolls,
            if pull.rolls == 1 { "" } else { "s" }
        );
    }
    println!(
        "  Dice rolls since the latest S-rank character: {}{} (rate up after {}, guaranteed by {})",
        at_least(summary.rolls_since_s_open),
        summary.rolls_since_s,
        PULL_RULES.rate_up_after,
        PULL_RULES.guarantee
    );
    println!(
        "  Dice rolls since the latest Points Gift: {}{} (one every {})",
        at_least(summary.rolls_since_points_gift_open),
        summary.rolls_since_points_gift,
        PULL_RULES.points_gift_every
    );
    if let Some(pages) = summary.in_game_pages {
        println!("  The game listed {pages} pages when the history was last opened.");
    }
    match (summary.next_page, summary.last_page) {
        (None, _) => println!("  Stored down to the last page: nothing is known to be missing."),
        (Some(next), Some(last)) if next < last => {
            println!("  Not stored yet: pages {next} to {last}. Open them in game while capturing.")
        }
        (Some(next), Some(_)) => {
            println!("  Not stored yet: page {next}. Open it in game while capturing.");
        }
        (Some(next), None) => println!(
            "  More entries may exist: open the history from page {next} in game while capturing."
        ),
    }
    if summary.gaps > 0 {
        println!(
            "  Entries may be missing in {} place{} inside this history; counts across them are minimums.",
            summary.gaps,
            if summary.gaps == 1 { "" } else { "s" }
        );
    }
}

/// The game's own counters, with how they stand to the counts above.
fn print_game_boards(game: &[GameBoard], summaries: &[PullSummary]) {
    if game.is_empty() {
        return;
    }
    println!("The game's own counters, as sent when it logged in:");
    for board in game {
        println!(
            "  {} ({} UTC): {} since the latest S-rank character, {} since the latest Points Gift, {} rolls ever made",
            board.label,
            board.seen_at,
            board.rolls_since_s,
            board.rolls_since_points_gift,
            board.total_rolls
        );
        let counted = summaries
            .iter()
            .find(|summary| board.selector.is_some() && summary.selector == board.selector);
        match counted {
            None => println!("    No history stored for this kind of board to compare with."),
            Some(summary)
                if summary.rolls_since_s == board.rolls_since_s
                    && summary.rolls_since_points_gift == board.rolls_since_points_gift =>
            {
                println!("    The same as counted from the history.");
            }
            Some(summary) => println!(
                "    The history counts {} and {}: rolls were made since that login, or entries are missing.",
                summary.rolls_since_s, summary.rolls_since_points_gift
            ),
        }
    }
}

fn pulls(
    source: &str,
    history: &PullHistory,
    game: &[GameBoard],
    names: &Names,
    data_dir: &Path,
    limit: usize,
    csv: Option<&Path>,
) -> Result<()> {
    let entries = &history.entries;

    println!(
        "{source}: {} pages, {} entries",
        history.pages,
        entries.len()
    );
    if history.unreadable_pages > 0 {
        println!(
            "WARNING: {} pages carry pull records in a layout this version cannot read.",
            history.unreadable_pages
        );
    }
    if !history.missing_pages.is_empty() {
        println!(
            "WARNING: pages {:?} were not in the capture.",
            history.missing_pages
        );
    }
    if history.repeated_pages > 0 {
        println!(
            "{} pages were opened more than once; the latest copy is used.",
            history.repeated_pages
        );
    }
    let (Some(newest), Some(oldest)) = (entries.first(), entries.last()) else {
        println!("No pull history here yet. Open the history in game while capturing.");
        print_game_boards(game, &history.summaries);
        return Ok(());
    };

    println!(
        "From {} to {} (time as sent by the server)",
        oldest.time, newest.time
    );
    println!("Boards    : {}", tally(entries.iter().map(board_label)));
    let characters = entries
        .iter()
        .filter(|entry| entry.kind == RewardKind::Character);
    println!(
        "Characters: {}",
        tally(characters.map(|entry| entry.name.as_deref().unwrap_or(&entry.reward)))
    );
    println!("By rank   : {}", rank_summary(entries));

    // S-rank characters are listed oldest first with the rolls each one took.
    for summary in &history.summaries {
        print_summary(summary);
    }
    print_game_boards(game, &history.summaries);

    let mut unnamed: Vec<&str> = entries
        .iter()
        .flat_map(|entry| {
            let reward = entry.name.is_none().then_some(entry.reward.as_str());
            let board = entry.banner_name.is_none().then_some(entry.banner.as_str());
            reward.into_iter().chain(board)
        })
        .collect();
    unnamed.sort_unstable();
    unnamed.dedup();
    if !unnamed.is_empty() {
        println!(
            "No name for: {} (add them to {})",
            unnamed.join(", "),
            data_dir.join(NAMES_FILE).display()
        );
    }
    println!();

    println!(
        "{:>4} {:>2}  {:<19}  {:<18} {:<7} {:<4}  {:<28} bonus",
        "page", "#", "time", "board", "via", "rank", "reward"
    );
    let shown = if limit == 0 { entries.len() } else { limit };
    for entry in entries.iter().take(shown) {
        let page = entry.page.map(|page| page.to_string()).unwrap_or_default();
        let name = entry.name.as_deref().unwrap_or(&entry.reward);
        let reward = if entry.quantity == 1 {
            name.to_owned()
        } else {
            format!("{name} x{}", entry.quantity)
        };
        let bonus: Vec<&str> = entry
            .bonus
            .iter()
            .map(|id| display_name(names, id))
            .collect();
        println!(
            "{page:>4} {:>2}  {:<19}  {:<18} {:<7} {:<4}  {reward:<28} {}",
            entry.slot,
            entry.time,
            board_label(entry),
            origin_label(entry),
            entry.rank.as_deref().unwrap_or("-"),
            bonus.join(", ")
        );
    }
    if shown < entries.len() {
        println!("... {} more (use --limit 0 for all)", entries.len() - shown);
    }

    if let Some(csv) = csv {
        if let Some(parent) = csv.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("could not create {}", parent.display()))?;
        }
        std::fs::write(csv, pulls_csv(entries, names))
            .with_context(|| format!("could not write {}", csv.display()))?;
        println!("Wrote {} entries to {}", entries.len(), csv.display());
    }
    Ok(())
}

/// A time of day in UTC, to the millisecond, as the screen recorder stamps it.
fn utc_clock(ts_us: i64) -> String {
    let ms = ts_us.rem_euclid(86_400_000_000) / 1_000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

fn record_fights(engine: Engine, switch: Option<String>) -> Result<()> {
    let status = match switch.as_deref() {
        Some(choice) => engine.set_record_fights(choice == "on")?,
        None => engine.recorder_status(),
    };
    println!(
        "Record fights: {}",
        if status.enabled { "on" } else { "off" }
    );
    match &status.ffmpeg {
        Some(ffmpeg) => println!("ffmpeg:        {ffmpeg}"),
        None => println!("ffmpeg:        not found on PATH; nothing can be recorded"),
    }
    println!("Videos and the fight log go to {}", status.directory);
    if switch.is_some() {
        println!("An app that is already running picks this up when it is next started.");
    }
    Ok(())
}

fn share(video: &Path) -> Result<()> {
    let ffmpeg = nte_engine::find_ffmpeg().context("ffmpeg was not found on PATH")?;
    let megabytes = |path: &Path| {
        let bytes = std::fs::metadata(path).map(|file| file.len()).unwrap_or(0);
        bytes as f64 / 1_048_576.0
    };
    let shared = nte_engine::share_video(&ffmpeg, video).map_err(anyhow::Error::msg)?;
    println!(
        "Video:      {} ({:.1} MB)",
        shared.video.display(),
        megabytes(&shared.video)
    );
    println!(
        "Small copy: {} ({:.1} MB{})",
        shared.small.display(),
        megabytes(&shared.small),
        if shared.made {
            ""
        } else {
            ", was there already"
        }
    );
    Ok(())
}

fn record(out: &Path, seconds: u64) -> Result<()> {
    let ffmpeg = nte_engine::find_ffmpeg().context("ffmpeg was not found on PATH")?;
    println!(
        "Recording the game's monitor for {seconds} s with {}",
        ffmpeg.display()
    );
    let names = nte_engine::EngineConfig::new(PathBuf::new()).process_names;
    let video = nte_engine::record_sample(names, out, std::time::Duration::from_secs(seconds))
        .context("could not record")?;
    let size = std::fs::metadata(&video)
        .map(|meta| meta.len())
        .unwrap_or(0);
    println!("Wrote {} ({size} bytes)", video.display());
    Ok(())
}

/// At most this many ids are listed per line of the tables report.
const REPORT_IDS: usize = 12;

fn id_list(ids: &[String]) -> String {
    let more = ids.len().saturating_sub(REPORT_IDS);
    let mut list = ids[..ids.len() - more].join(", ");
    if more > 0 {
        list.push_str(&format!(", and {more} more"));
    }
    list
}

/// Print one character's kit, or list the characters that have one.
fn print_kit(character: Option<&str>, active_only: bool) -> Result<()> {
    let kits = nte_engine::Kits::builtin();
    let names = nte_engine::Names::builtin();
    let name_of = |id: &str| {
        names
            .get(id)
            .map_or_else(|| id.to_owned(), |info| info.name.clone())
    };
    let Some(wanted) = character else {
        for id in kits.characters() {
            let kit = kits.get(id).expect("listed characters have a kit");
            let texts = kit
                .abilities
                .iter()
                .filter(|ability| !ability.parts.is_empty())
                .count();
            println!(
                "{id:<20} {:<12} {:<12} {} abilities, {texts} with text",
                name_of(id),
                kit.element.as_deref().unwrap_or("-"),
                kit.abilities.len()
            );
        }
        return Ok(());
    };
    let id = match kits.get(wanted) {
        Some(_) => wanted,
        None => names.character_named(wanted).with_context(|| {
            format!("no character is called {wanted}; run `nte kit` for the list")
        })?,
    };
    let kit = kits
        .get(id)
        .with_context(|| format!("the game data has no abilities for {wanted}"))?;
    println!(
        "{} ({id}) · {}",
        name_of(id),
        kit.element.as_deref().unwrap_or("no element")
    );
    if kit.unofficial {
        println!(
            "The game data has this kit in Chinese only. Names and row labels below are the English\nclient's as skill-data sites give them; the descriptions are a translation, not the game's wording."
        );
    }
    for ability in &kit.abilities {
        if active_only && ability.group != "active" {
            continue;
        }
        println!("\n[{}] {}", ability.group, ability.id);
        if ability.parts.is_empty() {
            println!("  (no text for it in the game data yet)");
        }
        for part in &ability.parts {
            if let Some(title) = &part.title {
                println!("  {title}");
            }
            for line in part.text.lines().filter(|line| !line.trim().is_empty()) {
                println!("    {}", line.trim());
            }
        }
        for ratio in &ability.ratios {
            println!(
                "  = {}: {}  [{}]",
                ratio.label,
                ratio.formula,
                ratio.effects.join(", ")
            );
        }
    }
    if !kit.terms.is_empty() {
        println!("\nTerms");
        for term in &kit.terms {
            println!("  {}: {}", term.name, term.text.replace('\n', " "));
        }
    }
    if let Some(element) = &kit.element {
        println!("\nEsper Cycle reactions with {element}");
        for reaction in kits.reactions_with(element) {
            println!(
                "  {} ({}): {}",
                reaction.name,
                reaction.elements.join(" + "),
                reaction.text.replace('\n', " ")
            );
        }
    }
    Ok(())
}

/// Most texts `nte tables --text` prints.
const TEXT_LIMIT: usize = 60;

/// Look around the game data: see `nte_gamedata::survey`.
fn survey(
    assets: &Path,
    language: &str,
    find: Option<&str>,
    describe: Option<&str>,
    row: Option<&str>,
    text: Option<&str>,
) -> Result<()> {
    use nte_gamedata::survey;
    let context = || format!("reading the game data in {}", assets.display());
    if let Some(words) = find {
        let found = survey::find(assets, words).with_context(context)?;
        for table in &found {
            println!("{:>9} KB  {}", table.bytes.div_ceil(1024), table.table);
        }
        println!("{} data tables", found.len());
    }
    if let Some(table) = describe {
        if let Some(id) = row {
            match survey::row(assets, table, id, language).with_context(context)? {
                Some(json) => println!("{json}"),
                None => bail!("{table} has no row {id}"),
            }
        } else {
            let described = survey::describe(assets, table, language).with_context(context)?;
            println!("{table}: {} rows", described.rows);
            println!("First ids: {}", described.ids.join(", "));
            for column in &described.columns {
                println!(
                    "  {:<34} {:>5}  {}",
                    column.name, column.rows, column.sample
                );
            }
        }
    }
    if let Some(words) = text {
        let (hits, total) =
            survey::find_text(assets, language, words, TEXT_LIMIT).with_context(context)?;
        for (table, key, wording) in &hits {
            let flat = wording.replace(['\n', '\r'], " ");
            let shown: String = flat.chars().take(260).collect();
            println!("{table} | {key} | {shown}");
        }
        println!("{} of {total} texts", hits.len());
    }
    Ok(())
}

/// The folder of the game data: the one named, else the shared clone.
fn game_data(named: Option<PathBuf>) -> Result<PathBuf> {
    let folder = named.unwrap_or_else(nte_gamedata::default_assets);
    if !folder.is_dir() {
        bail!(
            "the game data is not in {}. scripts/update-assets.ps1 clones it there; \
             --assets or {} names another folder",
            folder.display(),
            nte_gamedata::ASSETS_VARIABLE
        );
    }
    Ok(folder)
}

/// Stops when the game data is not in the shape the generator reads.
/// Called before anything is written, for the tables and the pictures alike.
fn check_shape(assets: &Path, language: &str) -> Result<()> {
    nte_gamedata::shape::check(assets, language).with_context(|| {
        format!(
            "cannot use the game data in {}; no file was written. If the game changed a table, \
             teach crates/nte-gamedata its new shape (the list of fields is in src/shape.rs)",
            assets.display()
        )
    })
}

/// Says what this run found much less of than there was before it.
fn print_drops(drops: &[nte_gamedata::drops::Drop]) {
    for drop in drops {
        println!("LARGE DROP     : {drop}");
    }
    if !drops.is_empty() {
        println!("               : find out why before you commit; the game may write these another way now");
    }
}

/// Which kind of picture a file in the pictures folder is, by its name.
fn picture_kind(id: &str) -> Option<&'static str> {
    if id.bytes().all(|byte| byte.is_ascii_digit()) {
        Some("characters")
    } else if id.starts_with("GA_") {
        Some("abilities")
    } else if id.starts_with("Buff_Reaction_") {
        Some("Esper Cycle effects")
    } else if id.starts_with("CHARACTER_ELEMENT_TYPE_") {
        Some("elements")
    } else {
        None
    }
}

/// Ids of pictures, by kind.
type Pictures = std::collections::BTreeMap<&'static str, std::collections::BTreeSet<String>>;

/// The pictures the folder `out` has.
fn pictures_in(out: &Path) -> Result<Pictures> {
    let mut found = Pictures::new();
    for entry in std::fs::read_dir(out).with_context(|| format!("reading {}", out.display()))? {
        let path = entry?.path();
        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|_| path.extension().is_some_and(|extension| extension == "png"));
        if let Some((id, kind)) = id.and_then(|id| Some((id, picture_kind(id)?))) {
            found.entry(kind).or_default().insert(id.to_owned());
        }
    }
    Ok(found)
}

/// The large drops from the pictures the folder has to the ones found now.
fn picture_drops(before: &Pictures, now: &Pictures) -> Vec<nte_gamedata::drops::Drop> {
    let none = std::collections::BTreeSet::new();
    before
        .iter()
        .filter_map(|(what, before)| {
            let now = now.get(what).unwrap_or(&none);
            nte_gamedata::drops::drop_of(&format!("pictures of {what}"), before, now)
        })
        .collect()
}

/// A generated file: its name and its text.
type Generated<'a> = (&'a str, &'a str);

/// The files that are not on disk as this run makes them, and what they
/// would lose.
fn compare_files<'a>(
    out: &Path,
    files: impl IntoIterator<Item = Generated<'a>>,
) -> (Vec<Generated<'a>>, Vec<nte_gamedata::drops::Drop>) {
    let (mut stale, mut drops) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let current = std::fs::read_to_string(out.join(name)).unwrap_or_default();
        if current.replace("\r\n", "\n") != text {
            drops.extend(nte_gamedata::drops::between(name, &current, text));
            stale.push((name, text));
        }
    }
    (stale, drops)
}

fn write_files(out: &Path, files: &[Generated]) -> Result<()> {
    for (index, (name, text)) in files.iter().enumerate() {
        let path = out.join(name);
        std::fs::write(&path, text).with_context(|| {
            let written: Vec<&str> = files[..index].iter().map(|(name, _)| *name).collect();
            let written = if written.is_empty() {
                "none".to_owned()
            } else {
                written.join(", ")
            };
            format!("writing {} (written before it: {written})", path.display())
        })?;
    }
    Ok(())
}

/// Copies the pictures the app shows, named after what they are of.
fn copy_icons(assets: &Path, language: &str, out: &Path) -> Result<()> {
    check_shape(assets, language)?;
    let reading = || format!("reading the game data in {}", assets.display());
    let kits = nte_gamedata::kits::generate(assets, language).with_context(reading)?;
    let used: std::collections::BTreeSet<&str> = kits
        .characters
        .values()
        .flat_map(|kit| &kit.abilities)
        // Passives are not cast, so nothing shows their picture.
        .filter(|ability| ability.group == "active")
        .map(|ability| ability.id.as_str())
        .collect();
    let abilities =
        nte_gamedata::icons::abilities(assets, |id| used.contains(id)).with_context(reading)?;
    let faces = nte_gamedata::icons::faces(assets, |id| kits.characters.contains_key(id))
        .with_context(reading)?;
    let reactions = nte_gamedata::icons::buffs(assets, |id| id.starts_with("Buff_Reaction_"))
        .with_context(reading)?;
    let elements = nte_gamedata::icons::elements(assets).with_context(reading)?;
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    // What the app needs to find a picture by a character's name: fights name
    // characters the way the game shows them.
    let names = nte_engine::Names::builtin();
    let mut characters = std::collections::BTreeMap::new();
    for (id, kit) in &kits.characters {
        let key = kit
            .abilities
            .iter()
            .find_map(|ability| ability.id.strip_prefix("GA_")?.strip_suffix("_Melee"));
        if let (Some(info), Some(key)) = (names.get(id), key) {
            characters.entry(info.name.clone()).or_insert_with(
                || serde_json::json!({"id": id, "key": key, "element": kit.element}),
            );
        }
    }
    let list = out.join("characters.json");
    let text = serde_json::to_string_pretty(&characters)?;
    let pictures = [
        ("characters", faces),
        ("abilities", abilities),
        ("Esper Cycle effects", reactions),
        ("elements", elements),
    ];
    // Before anything is written: a write that fails must not hide them.
    print_drops(&nte_gamedata::drops::between(
        "characters.json",
        &std::fs::read_to_string(&list).unwrap_or_default(),
        &text,
    ));
    let now = pictures
        .iter()
        .map(|(what, icons)| (*what, icons.files.keys().cloned().collect()))
        .collect();
    let drops = picture_drops(&pictures_in(out)?, &now);
    print_drops(&drops);
    if !drops.is_empty() {
        println!(
            "               : they stay in {}, and this is said again, until you delete them there",
            out.display()
        );
    }

    std::fs::write(&list, text + "\n").with_context(|| format!("writing {}", list.display()))?;
    println!("{} characters in {}", characters.len(), list.display());

    for (what, icons) in pictures {
        for (id, file) in &icons.files {
            let to = out.join(format!("{id}.png"));
            std::fs::copy(file, &to).with_context(|| format!("copying to {}", to.display()))?;
        }
        println!(
            "{} pictures of {what} in {}; {} named but not in the files{}{}",
            icons.files.len(),
            out.display(),
            icons.missing.len(),
            if icons.missing.is_empty() { "" } else { ": " },
            icons.missing.join(", ")
        );
    }
    Ok(())
}

fn tables(assets: &Path, out: &Path, language: &str, check: bool) -> Result<()> {
    check_shape(assets, language)?;
    let fallback_path = out.join(nte_gamedata::FALLBACK_FILE);
    let fallback = match std::fs::read_to_string(&fallback_path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", fallback_path.display()))
        }
    };
    let tables = nte_gamedata::generate(assets, language, fallback.as_deref())
        .with_context(|| format!("reading the game data in {}", assets.display()))?;
    let report = &tables.report;

    println!(
        "Game data      : {} (commit {}, version {}, language {})",
        assets.display(),
        report.commit.as_deref().map_or("not known", |id| &id[..7]),
        report.version.as_deref().unwrap_or("not stated"),
        report.language
    );
    println!(
        "Names          : {} ({} characters, {} arcs, {} items, {} boards, {} from the fallback file)",
        tables.names.len(),
        report.characters,
        report.arcs,
        report.items,
        report.boards,
        report.fallbacks_used.len()
    );
    println!("Instances      : {}", tables.instances.len());
    if !report.unnamed.is_empty() {
        println!(
            "No name        : {} (shown by id; add them to {} if you know them)",
            id_list(&report.unnamed),
            nte_gamedata::FALLBACK_FILE
        );
    }
    if report.unnamed_items > 0 {
        println!(
            "               : and {} items without a name in this language",
            report.unnamed_items
        );
    }
    for (id, ours, theirs) in &report.fallbacks_redundant {
        let verdict = if ours == theirs {
            "the same name".to_owned()
        } else {
            format!("\"{theirs}\", where the fallback says \"{ours}\"")
        };
        println!("Fallback unused: {id} is now in the game data ({verdict}); delete it from the fallback file");
    }
    if !report.collisions.is_empty() {
        println!(
            "Skipped        : {} (same id as another entry in different letter case)",
            id_list(&report.collisions)
        );
    }

    let texts_path = out.join(nte_gamedata::TEXT_FALLBACK_FILE);
    let mut text = nte_gamedata::Localization::load(assets, language)
        .with_context(|| format!("reading the game data in {}", assets.display()))?;
    match std::fs::read_to_string(&texts_path) {
        Ok(fallback) => {
            text = text
                .with_fallback(&fallback)
                .with_context(|| format!("reading {}", texts_path.display()))?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", texts_path.display()))
        }
    }
    let kits = nte_gamedata::kits::generate_from(assets, &text)
        .with_context(|| format!("reading the game data in {}", assets.display()))?;
    println!(
        "Kits           : {} characters, {} abilities, {} Esper Cycle reactions",
        kits.characters.len(),
        kits.characters
            .values()
            .map(|kit| kit.abilities.len())
            .sum::<usize>(),
        kits.reactions.len()
    );
    if !kits.untranslated.is_empty() {
        println!(
            "               : no {} text yet for the abilities of {}",
            report.language,
            id_list(&kits.untranslated)
        );
    }
    if !kits.without_text.is_empty() {
        println!(
            "               : {} listed abilities have no text ({})",
            kits.without_text.len(),
            id_list(&kits.without_text)
        );
    }

    let effects = nte_gamedata::effects::generate_named(assets, &text)
        .with_context(|| format!("reading the game data in {}", assets.display()))?;
    println!(
        "Damage effects : {} by number, {} of them with an ability",
        effects.by_number.len(),
        effects.with_damage
    );
    let buffs = nte_gamedata::buffs::generate(assets, &text)
        .with_context(|| format!("reading the game data in {}", assets.display()))?;
    println!(
        "Buffs          : {} named by the game, {} tips rows without a {} name",
        buffs.by_class.len(),
        buffs.unnamed.len(),
        report.language
    );
    let unofficial: Vec<String> = kits
        .characters
        .iter()
        .filter(|(_, kit)| kit.unofficial)
        .map(|(id, _)| id.clone())
        .collect();
    let texts_used = text.fallbacks_used();
    if !texts_used.is_empty() {
        println!(
            "Fallback texts : {} from {} (the game data has no {} for them), for the kits of {}",
            texts_used.len(),
            nte_gamedata::TEXT_FALLBACK_FILE,
            report.language,
            id_list(&unofficial)
        );
    }
    for key in text.fallbacks_redundant() {
        println!(
            "Fallback unused: the text {key} is now in the game data; delete it from {}",
            nte_gamedata::TEXT_FALLBACK_FILE
        );
    }

    let monsters = nte_gamedata::monsters::generate(assets, language)
        .with_context(|| format!("reading the game data in {}", assets.display()))?;
    println!(
        "Monsters       : {} names, {} spawners ({} from the handbook, {} by their spawner's name), {} city-event spawners, {} instance stages, {} Beyond the Rails stages",
        monsters.names.len(),
        monsters.spawners.len(),
        monsters.from_manual,
        monsters.from_refresh,
        monsters.events.len(),
        monsters.clones.len(),
        monsters.stages.len()
    );
    if !monsters.disagreements.is_empty() {
        println!(
            "               : {} spawners are another monster's by their name; the handbook's is kept ({})",
            monsters.disagreements.len(),
            id_list(&monsters.disagreements)
        );
    }
    if !monsters.unnamed.is_empty() {
        println!(
            "               : no {} name for {}",
            report.language,
            id_list(&monsters.unnamed)
        );
    }

    let files = tables.render();
    let kits_text = kits.render();
    let effects_text = effects.render();
    let buffs_text = buffs.render();
    let monsters_text = monsters.render();
    let generated = files.each().into_iter().chain([
        (nte_gamedata::kits::KITS_FILE, kits_text.as_str()),
        (nte_gamedata::effects::EFFECTS_FILE, effects_text.as_str()),
        (nte_gamedata::buffs::BUFFS_FILE, buffs_text.as_str()),
        (
            nte_gamedata::monsters::MONSTERS_FILE,
            monsters_text.as_str(),
        ),
    ]);
    let (stale, drops) = compare_files(out, generated);
    // Before anything is written: a write that fails must not hide them.
    print_drops(&drops);
    if !check {
        write_files(out, &stale)?;
    }
    let stale: Vec<&str> = stale.into_iter().map(|(name, _)| name).collect();
    match (stale.is_empty(), check) {
        (true, _) => println!("Tables         : up to date in {}", out.display()),
        (false, false) => println!(
            "Tables         : wrote {} in {}. Rebuild the app to use them.",
            stale.join(", "),
            out.display()
        ),
        (false, true) => bail!(
            "{} in {} are out of date with the game data; run `nte tables`",
            stale.join(", "),
            out.display()
        ),
    }
    Ok(())
}

/// A whole number with thousands separators, as the game shows damage.
fn grouped(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    if value < 0 {
        out.insert(0, '-');
    }
    out
}

/// Names for the two ends of a hit: characters by the game's name tables,
/// everything else by what names the monster, numbered in the order a
/// capture first shows it.
struct UnitLabels {
    names: nte_engine::Names,
    enemies: nte_engine::EnemyLabels,
}

impl UnitLabels {
    fn new() -> Self {
        Self {
            names: nte_engine::Names::builtin(),
            enemies: nte_engine::EnemyLabels::default(),
        }
    }

    fn label(&mut self, unit: &nte_engine::Unit, name: Option<&str>) -> String {
        match unit {
            nte_engine::Unit::Character { id } => self
                .names
                .get(id)
                .map_or_else(|| id.clone(), |info| info.name.clone()),
            entity => self.enemies.label(entity, name),
        }
    }
}

/// What dealt a hit, or a dash: what the game calls the effect its report
/// names, else the section the attacker started last.
fn skill_label(hit: &nte_engine::Hit) -> String {
    hit.dealt_by().unwrap_or_else(|| "-".to_owned())
}

/// The id a unit has on the wire, for the CSV.
fn unit_key(unit: &nte_engine::Unit) -> String {
    match unit {
        nte_engine::Unit::Character { id } => id.clone(),
        nte_engine::Unit::Entity {
            id,
            group,
            member,
            extra,
        } => format!(
            "{:08x}{:08x}{:08x}{:08x}.{group}.{member}.{extra}",
            id[0], id[1], id[2], id[3]
        ),
        nte_engine::Unit::Part {
            id,
            group,
            member,
            extra,
            part,
        } => format!(
            "{:08x}{:08x}{:08x}{:08x}.{group}.{member}.{extra}.part{part}",
            id[0], id[1], id[2], id[3]
        ),
    }
}

/// What else a hit's line says: critical, what it took from the Break bar,
/// the target's end.
fn hit_marks(hit: &nte_engine::Hit) -> String {
    let mut marks = String::new();
    if hit.critical == Some(true) {
        marks.push_str("  critical");
    }
    if let Some(bar) = &hit.break_bar {
        marks.push_str("  Break ");
        if let Some(taken) = bar.taken {
            marks.push_str(&format!("-{taken:.3} "));
        }
        if bar.hits > 1 {
            marks.push_str(&format!("by {} hits ", bar.hits));
        }
        marks.push_str(&format!("to {:.2}", bar.left));
        if let Some(max) = bar.max {
            marks.push_str(&format!(" of {max}"));
        }
        if bar.emptied {
            marks.push_str(", Broken");
        }
    }
    if hit.defeated {
        marks.push_str("  defeated");
    }
    marks
}

fn print_hits(file: &Path, only: Option<usize>, limit: usize, csv: Option<&Path>) -> Result<()> {
    use std::collections::BTreeMap;

    /// An answer can arrive this long after the fight's last signal.
    const ANSWER_SLACK_US: i64 = 500_000;

    let list = nte_engine::read_hits(file)
        .with_context(|| format!("could not read {}", file.display()))?;
    let fights = nte_engine::read_fights(file)
        .with_context(|| format!("could not read {}", file.display()))?;
    let (Some(server), Some(origin)) = (&list.server, list.origin_us) else {
        println!("{}: no UDP traffic", file.display());
        return Ok(());
    };
    let counts = list.counts;
    println!(
        "{}: game channel to {server}, {} hits in {} answers ({} reports)",
        file.display(),
        list.hits.len(),
        counts.answers,
        counts.reports
    );
    let seconds = |us: i64| us as f64 / 1_000_000.0;
    let mut labels = UnitLabels::new();

    // Each hit goes to the fight it falls in; group 0 holds the rest.
    let fight_of = |hit: &nte_engine::Hit| {
        fights.fights.iter().position(|fight| {
            let end = fight.ended_at_us.unwrap_or(i64::MAX - ANSWER_SLACK_US);
            hit.at_us >= fight.started_at_us && hit.at_us <= end + ANSWER_SLACK_US
        })
    };
    let mut groups: BTreeMap<usize, Vec<&nte_engine::Hit>> = BTreeMap::new();
    for hit in &list.hits {
        groups
            .entry(fight_of(hit).map_or(0, |index| index + 1))
            .or_default()
            .push(hit);
    }

    for (&number, hits) in &groups {
        if only.is_some_and(|wanted| wanted != number) {
            continue;
        }
        let first = hits.first().map_or(origin, |hit| hit.at_us);
        let last = hits.last().map_or(first, |hit| hit.at_us);
        println!();
        match number
            .checked_sub(1)
            .and_then(|index| fights.fights.get(index))
        {
            Some(fight) => {
                let end = fight.ended_at_us.unwrap_or(last);
                println!(
                    "Fight {number}: starts at {:.2}s ({} UTC), lasts {:.1}s, {}",
                    seconds(fight.started_at_us - origin),
                    utc_clock(fight.started_at_us),
                    seconds(end - fight.started_at_us),
                    fights
                        .places
                        .get(number - 1)
                        .and_then(Option::as_ref)
                        .map_or_else(|| "place not known".to_owned(), nte_engine::Place::label),
                );
            }
            None => {
                println!("Outside fights (objects that can be hit, or a fight the capture missed):")
            }
        }
        // Damage per second is counted from the first hit the player's
        // characters dealt (any hit, when they dealt none) to the last.
        let dealt_from = hits
            .iter()
            .find(|hit| {
                matches!(hit.attacker, nte_engine::Unit::Character { .. }) && !hit.by_itself()
            })
            .map_or(first, |hit| hit.at_us);
        let span = seconds(last - dealt_from).max(1.0);

        let mut attackers: Vec<(String, u32, i64, i64)> = Vec::new();
        let mut targets: Vec<(String, u32, i64, Option<f32>, bool)> = Vec::new();
        // Per attacker and skill: hits, damage, biggest hit.
        let mut skills: Vec<((String, String), u32, i64, i64)> = Vec::new();
        for hit in hits {
            // A unit hitting itself is the game removing it, not damage.
            let counted = !hit.by_itself();
            if counted {
                let attacker = labels.label(&hit.attacker, hit.attacker_name.as_deref());
                let row = match attackers.iter().position(|row| row.0 == attacker) {
                    Some(index) => &mut attackers[index],
                    None => {
                        attackers.push((attacker, 0, 0, 0));
                        attackers.last_mut().expect("just pushed")
                    }
                };
                row.1 += 1;
                row.2 += hit.damage;
                row.3 = row.3.max(hit.damage);

                if matches!(hit.attacker, nte_engine::Unit::Character { .. }) {
                    let key = (
                        labels.label(&hit.attacker, hit.attacker_name.as_deref()),
                        skill_label(hit),
                    );
                    let row = match skills.iter().position(|row| row.0 == key) {
                        Some(index) => &mut skills[index],
                        None => {
                            skills.push((key, 0, 0, 0));
                            skills.last_mut().expect("just pushed")
                        }
                    };
                    row.1 += 1;
                    row.2 += hit.damage;
                    row.3 = row.3.max(hit.damage);
                }
            }

            let target = labels.label(&hit.target, hit.target_name.as_deref());
            let row = match targets.iter().position(|row| row.0 == target) {
                Some(index) => &mut targets[index],
                None => {
                    targets.push((target, 0, 0, None, false));
                    targets.last_mut().expect("just pushed")
                }
            };
            if counted {
                row.1 += 1;
                row.2 += hit.damage;
            }
            row.3 = row.3.or(hit.max_health);
            row.4 |= hit.defeated;
        }
        let total: i64 = attackers.iter().map(|row| row.2).sum();
        attackers.sort_by_key(|row| std::cmp::Reverse(row.2));
        println!("  Dealt by            hits       damage   share  biggest hit  per second");
        for (name, count, damage, biggest) in &attackers {
            println!(
                "  {:<18} {:>5} {:>12}  {:>5.1}%  {:>11}  {:>10}",
                name,
                count,
                grouped(*damage),
                if total > 0 {
                    100.0 * *damage as f64 / total as f64
                } else {
                    0.0
                },
                grouped(*biggest),
                grouped((*damage as f64 / span).round() as i64),
            );
        }
        if !skills.is_empty() {
            skills.sort_by_key(|row| std::cmp::Reverse(row.2));
            println!(
                "  Dealt by            what                         hits       damage   share  biggest hit"
            );
            for ((name, skill), count, damage, biggest) in &skills {
                println!(
                    "  {:<18}  {:<27} {:>5} {:>12}  {:>5.1}%  {:>11}",
                    name,
                    skill,
                    count,
                    grouped(*damage),
                    if total > 0 {
                        100.0 * *damage as f64 / total as f64
                    } else {
                        0.0
                    },
                    grouped(*biggest),
                );
            }
        }
        println!("  Taken by            hits       damage  max health  defeated");
        for (name, count, damage, max_health, defeated) in &targets {
            println!(
                "  {:<18} {:>5} {:>12}  {:>10}  {}",
                name,
                count,
                grouped(*damage),
                max_health.map_or_else(|| "-".to_owned(), |max| grouped(max.round() as i64)),
                if *defeated { "yes" } else { "no" },
            );
        }

        let shown = if limit == 0 {
            hits.len()
        } else {
            limit.min(hits.len())
        };
        println!("  time       attacker           what                         target         damage  health left          client worked out  critical, Break");
        for hit in &hits[..shown] {
            let left = match hit.max_health {
                Some(max) if max > 0.0 => format!(
                    "{} ({:.1}%)",
                    grouped(hit.health_left.round() as i64),
                    100.0 * hit.health_left / max
                ),
                _ => grouped(hit.health_left.round() as i64),
            };
            let claimed = match hit.claimed {
                Some(claimed) if (f64::from(claimed) - hit.damage as f64).abs() >= 1.0 => {
                    grouped(claimed.round() as i64)
                }
                Some(_) => "same".to_owned(),
                None => "-".to_owned(),
            };
            println!(
                "  {:>8.2}s  {:<18} {:<27}  {:<10} {:>10}  {:<20} {}{}",
                seconds(hit.at_us - origin),
                if hit.by_itself() {
                    "(the game)".to_owned()
                } else {
                    labels.label(&hit.attacker, hit.attacker_name.as_deref())
                },
                match &hit.attacker {
                    nte_engine::Unit::Character { .. } => skill_label(hit),
                    nte_engine::Unit::Entity { .. } | nte_engine::Unit::Part { .. } =>
                        String::new(),
                },
                labels.label(&hit.target, hit.target_name.as_deref()),
                grouped(hit.damage),
                left,
                claimed,
                hit_marks(hit),
            );
        }
        if shown < hits.len() {
            println!("  ... {} more (--limit 0 prints all)", hits.len() - shown);
        }
    }

    if counts.removals + counts.count_mismatches + counts.answers_without_report > 0 {
        println!();
        println!(
            "Not listed: {} removal notices. {} answers listed a different number of hits than their report and {} had no report, so those hits have no max health.",
            counts.removals, counts.count_mismatches, counts.answers_without_report
        );
    }
    if counts.breaks_without_hit > 0 {
        println!(
            "A Break bar went down {} times with no hit just before.",
            counts.breaks_without_hit
        );
    }
    println!("\"Break\" is what a hit took from the target's Break bar and what was left; \"by 2 hits\" when the server gave one number for several.");
    println!("Damage and health left are the server's. \"Client worked out\" is the damage in the client's report when it differs.");
    if !list.characters.is_empty() {
        let learned: Vec<String> = list
            .characters
            .iter()
            .map(|entry| {
                let name = labels.label(
                    &nte_engine::Unit::Character {
                        id: entry.character.clone(),
                    },
                    None,
                );
                if entry.parts == 0 {
                    format!("{name} could not be told apart")
                } else if entry.named {
                    format!("{name} named by the server")
                } else {
                    format!("{name} told apart by {} hits", entry.votes)
                }
            })
            .collect();
        println!(
            "A hit is listed under what the game calls the effect its report names; a hit whose report names none, under the animation section the attacker started last, up to {} s before: a link by time. {} skill calls were read; {}.",
            nte_engine::MAX_SKILL_AGE_US / 1_000_000,
            counts.skill_uses,
            learned.join(", ")
        );
    }
    let removed = list.hits.iter().filter(|hit| hit.by_itself()).count();
    if removed > 0 {
        println!(
            "{removed} hits are the game removing an enemy with a hit on itself for its whole health; they are listed but not counted as damage."
        );
    }

    if let Some(path) = csv {
        let mut out = String::from(
            "seconds,utc,fight,request,attacker,attacker_id,target,target_id,damage,health_left,max_health,defeated,client_damage,other_changes,server_seconds,dealt_by,effect_number,effect,effect_ability,effect_kind,after,ability,ability_id,seconds_before,reported_by,critical,break_taken,break_hits,break_left,break_max,break_emptied,element\n",
        );
        for hit in &list.hits {
            let effect = hit.effect.and_then(nte_engine::effect);
            let bar = hit.break_bar;
            out.push_str(&format!(
                "{:.3},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.3},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
                seconds(hit.at_us - origin),
                utc_clock(hit.at_us),
                fight_of(hit).map_or_else(String::new, |index| (index + 1).to_string()),
                hit.request,
                labels.label(&hit.attacker, hit.attacker_name.as_deref()),
                unit_key(&hit.attacker),
                labels.label(&hit.target, hit.target_name.as_deref()),
                unit_key(&hit.target),
                hit.damage,
                hit.health_left,
                hit.max_health
                    .map_or_else(String::new, |max| max.to_string()),
                hit.defeated,
                hit.claimed
                    .map_or_else(String::new, |claimed| claimed.to_string()),
                hit.other_changes
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
                hit.server_seconds,
                hit.dealt_by().unwrap_or_default(),
                hit.effect
                    .map_or_else(String::new, |number| number.to_string()),
                effect.map_or_else(String::new, |effect| effect.name.clone()),
                effect
                    .and_then(|effect| effect.ability.clone())
                    .unwrap_or_default(),
                effect
                    .and_then(|effect| effect.kind().map(str::to_owned).or(effect.source.clone()))
                    .unwrap_or_default(),
                hit.skill
                    .as_ref()
                    .map_or_else(String::new, nte_engine::SkillRef::label),
                hit.skill
                    .as_ref()
                    .and_then(|skill| skill.ability.clone())
                    .unwrap_or_default(),
                hit.skill
                    .as_ref()
                    .map_or_else(String::new, |skill| skill.ability_id.to_string()),
                match (&hit.skill, hit.reported_at_us) {
                    (Some(skill), Some(reported)) =>
                        format!("{:.3}", seconds(reported - skill.at_us)),
                    _ => String::new(),
                },
                hit.reported_by
                    .as_ref()
                    .map_or_else(String::new, |unit| labels.label(unit, None)),
                hit.critical
                    .map_or_else(String::new, |critical| critical.to_string()),
                bar.and_then(|bar| bar.taken)
                    .map_or_else(String::new, |taken| format!("{taken:.4}")),
                bar.map_or_else(String::new, |bar| bar.hits.to_string()),
                bar.map_or_else(String::new, |bar| format!("{:.4}", bar.left)),
                bar.and_then(|bar| bar.max)
                    .map_or_else(String::new, |max| max.to_string()),
                bar.map_or_else(String::new, |bar| bar.emptied.to_string()),
                hit.element
                    .map_or_else(String::new, |element| element.to_string()),
            ));
        }
        std::fs::write(path, out).with_context(|| format!("could not write {}", path.display()))?;
        println!("Wrote {} hits to {}", list.hits.len(), path.display());
    }
    Ok(())
}

fn print_fights(file: &Path) -> Result<()> {
    use nte_engine::{FightEnd, FightStart};

    let report = nte_engine::read_fights(file)
        .with_context(|| format!("could not read {}", file.display()))?;
    let (Some(server), Some(origin)) = (&report.server, report.origin_us) else {
        println!("{}: no UDP traffic", file.display());
        return Ok(());
    };
    println!(
        "{}: game channel to {server}, {} fights",
        file.display(),
        report.fights.len()
    );
    if report.fights.is_empty() {
        return Ok(());
    }
    let seconds = |us: i64| us as f64 / 1_000_000.0;
    println!("  #  starts at  UTC           lasts    started by  ended by       hit reports  first hit  last hit  where");
    for (number, fight) in report.fights.iter().enumerate() {
        let end = fight.ended_at_us.unwrap_or(fight.started_at_us);
        println!(
            "{:>3}  {:>8.2}s  {}  {:>6.2}s  {:<10}  {:<13}  {:>11}  {:>9}  {:>8}  {}",
            number + 1,
            seconds(fight.started_at_us - origin),
            utc_clock(fight.started_at_us),
            seconds(end - fight.started_at_us),
            match fight.started_by {
                FightStart::StateCall => "state call",
                FightStart::Hits => "hits",
            },
            match fight.ended_by {
                Some(FightEnd::StateCall) => "state call",
                Some(FightEnd::Idle) => "hits stopped",
                Some(FightEnd::CaptureEnded) => "capture ended",
                None => "-",
            },
            fight.hit_reports,
            fight.first_hit_us.map_or_else(
                || "-".to_owned(),
                |hit| format!("+{:.2}s", seconds(hit - fight.started_at_us))
            ),
            fight.last_hit_us.map_or_else(
                || "-".to_owned(),
                |hit| format!("-{:.2}s", seconds(end - hit))
            ),
            report
                .places
                .get(number)
                .and_then(Option::as_ref)
                .map_or_else(|| "not known".to_owned(), nte_engine::Place::label),
        );
    }
    let by_hits = report
        .fights
        .iter()
        .filter(|fight| fight.started_by == FightStart::Hits)
        .count();
    if by_hits == 0 {
        println!("Every fight was started by the game's own fight state call.");
    } else {
        println!(
            "{by_hits} of these were noticed by their hits only. If that is most of them, the fight state call has moved in a game update."
        );
    }
    println!("First hit is counted from the fight's start, last hit back from its end.");
    println!(
        "Where is known once the server has said: at login, or on entering or leaving an instance."
    );
    Ok(())
}

/// The stored fights: a list, one of them, or a new reading of them.
fn fight_log(
    engine: &Engine,
    fight: Option<i64>,
    limit: usize,
    reread: bool,
    json: Option<&Path>,
) -> Result<()> {
    if reread {
        let report = engine.reread_fights(fight)?;
        for one in &report.read {
            let kept = match one.kept {
                0 => String::new(),
                1 => ", 1 hit kept stored data".to_owned(),
                kept => format!(", {kept} hits kept stored data"),
            };
            println!(
                "{:>5}  {}  {} hits, {} damage (before: {} hits, {}){kept}",
                one.id,
                utc_date_time(one.started_at_us),
                one.hits_after,
                grouped(one.damage_after),
                one.hits_before,
                grouped(one.damage_before),
            );
        }
        for one in &report.failed {
            println!(
                "{:>5}  {}  left as it was: {}",
                one.id,
                utc_date_time(one.started_at_us),
                one.reason
            );
        }
        println!(
            "Read {} fights again, left {} as they were.",
            report.read.len(),
            report.failed.len()
        );
        if fight.is_none() {
            return Ok(());
        }
    }
    let Some(id) = fight else {
        return list_fights(engine, limit);
    };
    let detail = engine.fight(id)?;
    let record = &detail.stored.fight;
    print_fight_line(&detail.stored);
    println!(
        "       in {}",
        detail.capture.as_deref().unwrap_or("no capture file")
    );
    if let Some(video) = engine.fight_video(id)? {
        println!("       video {}", video.display());
    }
    let table = |title: &str, mut rows: Vec<(&str, i64, u32, bool)>| {
        rows.sort_by_key(|row| std::cmp::Reverse(row.1));
        println!("  {title:<28} {:>5} {:>12}   share", "hits", "damage");
        for (name, damage, hits, defeated) in rows {
            println!(
                "  {name:<28} {hits:>5} {:>12}  {:>5.1}%{}",
                grouped(damage),
                100.0 * damage as f64 / record.damage.max(1) as f64,
                if defeated { "  defeated" } else { "" },
            );
        }
    };
    let dealt = record.dealt.iter();
    table(
        "Dealt by",
        dealt
            .map(|one| (one.name.as_str(), one.damage, one.hits, false))
            .collect(),
    );
    let enemies = record.enemies.iter();
    table(
        "Taken by",
        enemies
            .map(|one| (one.name.as_str(), one.damage, one.hits, one.defeated))
            .collect(),
    );
    if let Some(path) = json {
        /// The fight as one record: the summary's fields and the timeline.
        #[derive(serde::Serialize)]
        struct Whole<'a> {
            #[serde(flatten)]
            summary: &'a nte_engine::FightSummary,
            entries: &'a [nte_engine::Entry],
        }
        let whole = Whole {
            summary: record,
            entries: &detail.entries,
        };
        std::fs::write(path, serde_json::to_string_pretty(&whole)?)
            .with_context(|| format!("could not write {}", path.display()))?;
        println!("Wrote the fight's record to {}", path.display());
    }
    Ok(())
}

fn list_fights(engine: &Engine, limit: usize) -> Result<()> {
    let limit = if limit == 0 { usize::MAX } else { limit };
    let Some(list) = engine.fights(limit, None)? else {
        return Ok(());
    };
    println!("{} fights stored, newest first:", list.total);
    for fight in &list.fights {
        print_fight_line(fight);
    }
    let more = list.total - list.fights.len() as i64 - i64::from(list.unreadable);
    if more > 0 {
        println!("  ... {more} more (--limit 0 lists all)");
    }
    if list.unreadable > 0 {
        println!(
            "Left out: {} with a record that cannot be read. They are kept as they are.",
            list.unreadable
        );
    }
    if list.unreadable_locked > 0 {
        println!(
            "Of those, {} are locked: old videos that could be theirs are not deleted.",
            list.unreadable_locked
        );
    }
    Ok(())
}

fn print_fight_line(stored: &nte_engine::StoredFight) {
    let fight = &stored.fight;
    let started = fight.started_at_us;
    let ended = fight.ended_at_us.unwrap_or(started);
    let place = fight
        .place
        .as_ref()
        .map_or_else(|| "place not known".to_owned(), |place| place.label());
    let dealt: Vec<&str> = fight.dealt.iter().map(|one| one.name.as_str()).collect();
    println!(
        "{:>5}  {}  {:>6.1}s  {:>12}  {}  ·  {}  ·  {place}",
        stored.id,
        utc_date_time(started),
        (ended - started) as f64 / 1_000_000.0,
        grouped(fight.damage),
        match fight.enemies.as_slice() {
            [] => "no hits".to_owned(),
            [only] => only.name.clone(),
            [main, rest @ ..] => format!("{} +{}", main.name, rest.len()),
        },
        dealt.join(", "),
    );
}

fn print_calls(file: &Path, from: Option<f64>, to: Option<f64>) -> Result<()> {
    let window = (from.is_some() || to.is_some())
        .then(|| (from.unwrap_or(0.0), to.unwrap_or(f64::INFINITY)));
    let report = nte_engine::read_calls(file, window)
        .with_context(|| format!("could not read {}", file.display()))?;
    let Some(server) = &report.server else {
        println!("{}: no UDP traffic", file.display());
        return Ok(());
    };
    println!(
        "{}: game channel to {server}, {} packets, {} split exactly, {} messages{}",
        file.display(),
        report.packets,
        report.framed,
        report.messages,
        if window.is_some() {
            " in the time window"
        } else {
            ""
        }
    );
    println!(
        "{} blocks of replicated properties are not decoded.",
        report.property_blocks
    );
    println!(
        "from    channel  part       blocks  fits  call count  calls: #number x count (bits x count)"
    );
    for group in &report.groups {
        let calls = group
            .calls
            .iter()
            .take(8)
            .map(|call| {
                let sizes = call
                    .sizes
                    .iter()
                    .map(|(bits, count)| format!("{bits}b x{count}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("#{} x{} ({sizes})", call.index, call.count)
            })
            .collect::<Vec<_>>()
            .join("; ");
        let more = group.calls.len().saturating_sub(8);
        println!(
            "{:<7} {:>7}  {:<9} {:>7} {:>5}  {:>10}  {calls}{}",
            match group.sender {
                nte_engine::Sender::Client => "client",
                nte_engine::Sender::Server => "server",
            },
            group.channel,
            group
                .part
                .map_or_else(|| "actor".to_owned(), |part| part.to_string()),
            group.blocks,
            group.fitted,
            if group.limit_min == group.limit_max {
                group.limit_min.to_string()
            } else {
                format!("{}-{}", group.limit_min, group.limit_max)
            },
            if more > 0 {
                format!("; +{more} more")
            } else {
                String::new()
            }
        );
    }
    Ok(())
}

/// Whether another program has this capture file open, which is how a
/// capture still being recorded differs from one that was cut off: both
/// have no end time in the database.
#[cfg(windows)]
fn is_being_written(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;

    /// Windows' "the file is in use by another process".
    const SHARING_VIOLATION: i32 = 32;
    // Asking for the file with no sharing at all fails while anyone else
    // holds it open. When nobody does, the handle is dropped at once.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .is_err_and(|error| error.raw_os_error() == Some(SHARING_VIOLATION))
}

#[cfg(not(windows))]
fn is_being_written(_path: &Path) -> bool {
    false
}

fn sessions(engine: Engine) -> Result<()> {
    let sessions = engine.sessions()?;
    if sessions.is_empty() {
        println!("No capture sessions recorded yet.");
        return Ok(());
    }
    for session in sessions {
        let state = match session.ended_at_us {
            Some(end) => format!("{:.0}s", (end - session.started_at_us) as f64 / 1_000_000.0),
            None if is_being_written(Path::new(&session.pcap_path)) => "recording".to_owned(),
            None => "interrupted".to_owned(),
        };
        println!(
            "#{:<4} {:>9} {:>8} pkts {:>11} B  {}",
            session.id, state, session.packets, session.bytes, session.pcap_path
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_are_known_before_the_files_are_written() {
        let out = std::env::temp_dir().join(format!("nte-cli-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let old = r#"{ "Lottery_A": {}, "Lottery_B": {} }"#;
        std::fs::write(out.join("names.json"), old).unwrap();
        std::fs::write(out.join("same.json"), "{\r\n}\r\n").unwrap();
        // A folder where a file has to go cannot be written.
        std::fs::create_dir(out.join("kits.json")).unwrap();

        let files = [
            ("same.json", "{\n}\n"),
            ("names.json", "{}"),
            ("kits.json", "{}"),
        ];
        let (stale, drops) = compare_files(&out, files);
        assert_eq!(stale, [("names.json", "{}"), ("kits.json", "{}")]);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].what, "names.json: boards");
        assert_eq!(
            std::fs::read_to_string(out.join("names.json")).unwrap(),
            old
        );

        let error = format!("{:#}", write_files(&out, &stale).unwrap_err());
        assert!(error.contains("(written before it: names.json)"), "{error}");
        assert_eq!(
            std::fs::read_to_string(out.join("names.json")).unwrap(),
            "{}"
        );
        std::fs::remove_dir_all(out).ok();
    }

    #[test]
    fn lost_pictures_are_told_by_kind() {
        let out = std::env::temp_dir().join(format!("nte-cli-pictures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        for file in [
            "1036.png",
            "GA_A_Melee.png",
            "GA_B_Melee.png",
            "Buff_Reaction_3_new.png",
            "CHARACTER_ELEMENT_TYPE_COSMOS.png",
            "characters.json",
            "other.png",
        ] {
            std::fs::write(out.join(file), "x").unwrap();
        }
        let before = pictures_in(&out).unwrap();
        let kinds: Vec<_> = before
            .iter()
            .map(|(kind, ids)| (*kind, ids.len()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Esper Cycle effects", 1),
                ("abilities", 2),
                ("characters", 1),
                ("elements", 1)
            ]
        );
        assert!(picture_drops(&before, &before).is_empty());
        let mut now = before.clone();
        now.remove("abilities");
        let drops = picture_drops(&before, &now);
        assert_eq!(drops.len(), 1);
        assert_eq!(
            drops[0].to_string(),
            "pictures of abilities: 2 of 2 are gone, 0 now (GA_A_Melee, GA_B_Melee)"
        );
        std::fs::remove_dir_all(out).ok();
    }

    #[test]
    fn game_data_in_another_shape_leaves_the_generated_files_alone() {
        let root = std::env::temp_dir().join(format!("nte-cli-shape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (assets, out) = (root.join("assets"), root.join("out"));
        std::fs::create_dir_all(assets.join("DataTable/Character")).unwrap();
        std::fs::create_dir_all(assets.join("Localization/en")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(assets.join("Localization/en/game.json"), "{}").unwrap();
        std::fs::write(
            assets.join("DataTable/Character/DT_Character.json"),
            r#"[{"Rows":{"1036":{"ItemDisplayName":{"Key":"a"}}}}]"#,
        )
        .unwrap();
        std::fs::write(out.join("names.json"), "as it was").unwrap();

        for result in [
            tables(&assets, &out, "en", false),
            copy_icons(&assets, "en", &out),
        ] {
            let told = format!("{:#}", result.unwrap_err());
            assert!(told.contains("no file was written"), "{told}");
            assert!(
                told.contains("Character/DT_Character, field ItemName: expected a game text"),
                "{told}"
            );
        }
        let files: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, ["names.json"]);
        assert_eq!(
            std::fs::read_to_string(out.join("names.json")).unwrap(),
            "as it was"
        );
        std::fs::remove_dir_all(root).ok();
    }
}
