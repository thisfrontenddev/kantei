//! Traffic that no longer matches what Kantei knows.
//!
//! The game's traffic changes with game versions and server changes. Each
//! thing Kantei reads has a shape the code expects; when the traffic does
//! not match, a [`DriftTracker`] writes a report entry instead of reading
//! wrong in silence. The entries go to the `drift_report` table of the
//! database, merged per kind and key, and `nte drift` prints them.
//!
//! The shapes checked, each with the kind of report it makes:
//!
//! | Kind | Expected | Mismatch |
//! |---|---|---|
//! | `fight_state_call` | call 822 before the first hit report of a fight | a fight started by its hits alone |
//! | `skill_call` | calls 74 and 84 on a character's part during a fight | a fight with hits and no skill call |
//! | `hit_report_layout` | a client message that names `FCharacterForNet` reads as a report | it does not |
//! | `hit_answer_without_report` | a report before each answer | an answer with no report captured |
//! | `hit_count_mismatch` | a report with as many numbers as the answer has hits | a different count |
//! | `instance_name` | an instance id in `instances.json` | an id the table lacks |
//! | `effect_name` | an effect number in `effects.json` | a number the table lacks |
//! | `reward_name` | a reward or item id in `names.json` | an id the table lacks |
//! | `pull_page_layout` | a history page that decodes | one that does not |
//! | `board_state_layout` | a board state that decodes | one that does not |
//! | `framing` | the game channel parses as Unreal packets | a channel that never does |
//!
//! Each entry carries Kantei's version, the game data's version, the game
//! client's version when the traffic shows it (not yet read: the column
//! stays empty), what was expected, what came, how often, and the smallest
//! sample needed to adapt. A sample is text: the numbers and sizes of the
//! calls seen (their data only for calls of [`SMALL_CALL_DATA_BITS`] bits or
//! less), a tally of calls, or up to [`SAMPLE_BYTES`] raw bytes of one
//! message, taken from where the message's known part starts. No sample
//! holds the undocumented start of a message, where an account identifier
//! could sit. Reports stay on this machine.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt::Write as _;
use std::net::SocketAddrV4;
use std::path::Path;
use std::sync::OnceLock;

use nte_protocol::combat::FIGHT_STATE_CALL;
use nte_protocol::hits::{read as read_hit_messages, HitMessage, Unit, HIT_REPORT_TYPE};
use nte_protocol::pulls::PullPage;
use nte_protocol::scan::find_fstring;
use nte_protocol::skills::{self, CONTINUE_CALL, START_CALL};
use nte_protocol::unreal::{calls, content_blocks, parse_packet, Assembler, Message, Sender};
use nte_store::{DriftRow, NewDrift, Store};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::calls::{busiest_flow, find_server, read_udp, Captured};
use crate::combat::{CombatEvent, CombatTracker, Fight, FightEnd, FightStart};
use crate::effects;
use crate::engine::EngineError;
use crate::hits::{Hit, HitTracker};
use crate::location::{self, Location, LocationTracker, Place};
use crate::names::Names;
use crate::pull_cache::{HistoryEvent, HistoryWatcher, PullProblem};

/// This build of Kantei.
pub const KANTEI_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Most bytes of a message kept in a sample.
pub const SAMPLE_BYTES: usize = 48;
/// Bytes of a payload kept when none of a channel parses: the header.
const FRAMING_SAMPLE_BYTES: usize = 16;
/// A count of calls that reads the fight state call's class.
const ACTOR_CALL_LIMIT: u32 = 900;
/// A count of calls that reads the class of a character's part.
const PART_CALL_LIMIT: u32 = 100;
/// Blocks this small on the client's actor channel are the ones a moved
/// fight state call would be in; their calls are kept as the sample.
const SMALL_BLOCK_BITS: usize = 64;
/// Small calls remembered, newest last.
const SMALL_CALLS_KEPT: usize = 24;
/// The data of a small call is kept only when the call has this many bits
/// or fewer: a flag, not a number that could identify the account.
const SMALL_CALL_DATA_BITS: usize = 8;
/// A fight with this many reports of the player's own hits and no skill
/// call means the skill calls moved; fewer can be an effect that lingered.
/// Reports of monsters' hits do not count: taking hits needs no skill.
const MIN_REPORTS_FOR_SKILLS: u32 = 5;
/// Answers without a report are reported from this many in one capture:
/// the raw socket drops a packet now and then under load.
const MIN_ORPHAN_ANSWERS: u32 = 3;
/// A fight started by its hits with this many hit reports means the fight
/// state call moved; fewer is an effect that lingered past the aftermath
/// window: in a real capture of the known build, two such "fights" of one
/// report each were seen.
const MIN_REPORTS_BY_HITS: u32 = 3;
/// Reports remembered while their answer is awaited, as the hit tracker does.
const MAX_PENDING: usize = 256;
/// A hit report is at least this many bits; a shorter message that names
/// the report type is not a report that failed to read.
const HIT_REPORT_MIN_BITS: usize = 1024;
/// The known part of a hit report starts here, at its request number. The
/// bits before it are not documented and are kept out of the sample.
const HIT_REPORT_KNOWN_FROM_BIT: usize = 145;
/// A channel with this many payloads and none parsed has changed its framing.
const MIN_FLOW_PAYLOADS: u64 = 200;
/// Remote endpoints followed for the framing check.
const MAX_FLOWS: usize = 8;

/// What `nte tables` wrote about the game data the tables came from.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    game_version: String,
    names: usize,
    instances: usize,
}

const SOURCE: &str = include_str!("../data/source.json");

fn source() -> &'static Source {
    static SOURCE_PARSED: OnceLock<Source> = OnceLock::new();
    SOURCE_PARSED.get_or_init(|| serde_json::from_str(SOURCE).expect("data/source.json is valid"))
}

/// The version of the game the built-in tables were made from, such as
/// `1.6.6 (CN)`.
pub fn game_data_version() -> &'static str {
    &source().game_version
}

/// The kinds of mismatch. Stored by [`Kind::name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    FightStateCall,
    SkillCall,
    HitReportLayout,
    HitAnswerWithoutReport,
    HitCountMismatch,
    InstanceName,
    EffectName,
    RewardName,
    PullPageLayout,
    BoardStateLayout,
    Framing,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::FightStateCall,
        Kind::SkillCall,
        Kind::HitReportLayout,
        Kind::HitAnswerWithoutReport,
        Kind::HitCountMismatch,
        Kind::InstanceName,
        Kind::EffectName,
        Kind::RewardName,
        Kind::PullPageLayout,
        Kind::BoardStateLayout,
        Kind::Framing,
    ];

    /// The name stored in the database.
    pub fn name(self) -> &'static str {
        match self {
            Kind::FightStateCall => "fight_state_call",
            Kind::SkillCall => "skill_call",
            Kind::HitReportLayout => "hit_report_layout",
            Kind::HitAnswerWithoutReport => "hit_answer_without_report",
            Kind::HitCountMismatch => "hit_count_mismatch",
            Kind::InstanceName => "instance_name",
            Kind::EffectName => "effect_name",
            Kind::RewardName => "reward_name",
            Kind::PullPageLayout => "pull_page_layout",
            Kind::BoardStateLayout => "board_state_layout",
            Kind::Framing => "framing",
        }
    }

    /// The name shown to the user.
    pub fn title(self) -> &'static str {
        match self {
            Kind::FightStateCall => "Fight state call",
            Kind::SkillCall => "Skill calls",
            Kind::HitReportLayout => "Hit report layout",
            Kind::HitAnswerWithoutReport => "Hit answer without report",
            Kind::HitCountMismatch => "Hit count mismatch",
            Kind::InstanceName => "Unknown instance",
            Kind::EffectName => "Unknown effect",
            Kind::RewardName => "Unknown reward",
            Kind::PullPageLayout => "Pull history page layout",
            Kind::BoardStateLayout => "Board state layout",
            Kind::Framing => "Game channel framing",
        }
    }

    /// The kind stored under `name`, when this build knows it.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// One report entry, as `nte drift` prints it and the app shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DriftReport {
    /// Its row in the database; 0 for one read from a capture file.
    pub id: i64,
    /// The kind of mismatch, by its stored name (`fight_state_call`).
    pub kind: String,
    /// The kind, as shown to the user.
    pub title: String,
    /// What of that kind: a call number, an id, a failure's name.
    pub key: String,
    pub kantei_version: String,
    /// The version of the game the built-in tables were made from.
    pub game_data_version: String,
    /// The game client's version, when the traffic showed it.
    pub game_version: Option<String>,
    pub expected: String,
    pub came: String,
    /// How often it was seen.
    pub count: i64,
    pub first_seen_us: i64,
    pub last_seen_us: i64,
    /// The capture it was last seen in, when it was stored from one.
    pub session_id: Option<i64>,
    /// The smallest sample needed to adapt, as text.
    pub sample: String,
    /// `true` when this build of Kantei, with its game data, wrote the
    /// report; `false` for one an earlier build left in the database.
    pub current: bool,
}

impl DriftReport {
    fn of(id: i64, report: NewDrift) -> Self {
        let title = Kind::from_name(&report.kind)
            .map_or_else(|| report.kind.clone(), |kind| kind.title().to_owned());
        let current = report.kantei_version == KANTEI_VERSION
            && report.game_data_version == game_data_version();
        Self {
            id,
            title,
            kind: report.kind,
            key: report.key,
            kantei_version: report.kantei_version,
            game_data_version: report.game_data_version,
            game_version: report.game_version,
            expected: report.expected,
            came: report.came,
            count: report.count,
            first_seen_us: report.first_seen_us,
            last_seen_us: report.last_seen_us,
            session_id: report.session_id,
            sample: report.sample,
            current,
        }
    }
}

impl From<DriftRow> for DriftReport {
    fn from(row: DriftRow) -> Self {
        Self::of(row.id, row.report)
    }
}

/// A mismatch seen, with how often since it was last taken.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Finding {
    expected: String,
    came: String,
    count: i64,
    first_us: i64,
    last_us: i64,
    sample: String,
}

/// One call in a small block of the client's actor channel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SmallCall {
    ts_us: i64,
    index: u32,
    bits: usize,
    data: String,
}

/// Payload bytes as lowercase hex, cut to `most` bytes.
fn hex(bytes: &[u8], most: usize) -> String {
    let shown = &bytes[..bytes.len().min(most)];
    let mut text = String::with_capacity(shown.len() * 2 + 1);
    for byte in shown {
        let _ = write!(text, "{byte:02x}");
    }
    if bytes.len() > most {
        text.push('…');
    }
    text
}

/// The `bits` bits of a message's data from bit `start`, as hex.
fn bits_hex(message: &Message, start: usize, bits: usize) -> String {
    let mut bytes = vec![0u8; bits.div_ceil(8)];
    for position in 0..bits {
        if message.bit(start + position) == Some(true) {
            bytes[position / 8] |= 1 << (position % 8);
        }
    }
    hex(&bytes, SAMPLE_BYTES)
}

fn unit_label(unit: &Unit) -> String {
    match unit {
        Unit::Character { id } => format!("character {id}"),
        Unit::Entity { .. } => "a monster".to_owned(),
        Unit::Part { .. } => "a monster's part".to_owned(),
    }
}

/// Checks the shapes of what Kantei reads. See the module documentation.
pub struct DriftTracker {
    names: Names,
    assembler: Assembler,
    /// Calls in small blocks of the client's actor channel, newest last.
    small_calls: VecDeque<SmallCall>,
    /// The small calls as they were when a fight was started by hits.
    hits_started: Option<String>,
    /// While a fight is on: calls on parts, by number, with how often and
    /// their shortest and longest arguments in bits.
    part_calls: BTreeMap<u32, (u32, usize, usize)>,
    /// Blocks on parts that no count of calls near 100 divided.
    part_blocks_unfitted: u32,
    fight_skill_uses: u32,
    /// Reports of the player's own hits during the fight: the ones that
    /// name an effect.
    fight_player_reports: u32,
    in_fight: bool,
    /// Hit reports awaiting their answer: request number and count of claims.
    reports: HashMap<u32, usize>,
    report_order: VecDeque<u32>,
    reports_seen: u64,
    /// Answers whose report never came, in this capture.
    orphan_answers: u32,
    /// Per remote endpoint, for the first [`MAX_FLOWS`] seen.
    flows: HashMap<SocketAddrV4, Flow>,
    /// Whether any payload of any remote parsed as a game channel packet.
    parsed_any: bool,
    /// Whether the framing is checked at the end: not when the capture
    /// keeps every datagram of the machine, where most flows are not the
    /// game's.
    check_framing: bool,
    found: BTreeMap<(Kind, String), Finding>,
    /// The kinds and keys written to the log, once each for this tracker.
    logged: BTreeSet<(Kind, String)>,
}

/// What one remote endpoint sent and received.
#[derive(Debug, Default)]
struct Flow {
    payloads: u64,
    parsed: u64,
    /// The header of the first payload that did not parse.
    first_unparsed: Option<Vec<u8>>,
}

impl DriftTracker {
    pub fn new(names: Names) -> Self {
        Self {
            names,
            assembler: Assembler::new(),
            small_calls: VecDeque::new(),
            hits_started: None,
            part_calls: BTreeMap::new(),
            part_blocks_unfitted: 0,
            fight_skill_uses: 0,
            fight_player_reports: 0,
            in_fight: false,
            reports: HashMap::new(),
            report_order: VecDeque::new(),
            reports_seen: 0,
            orphan_answers: 0,
            flows: HashMap::new(),
            parsed_any: false,
            check_framing: true,
            found: BTreeMap::new(),
            logged: BTreeSet::new(),
        }
    }

    /// Whether [`DriftTracker::finish`] checks the framing. Off when the
    /// capture is not filtered to the game's traffic.
    pub fn with_framing_check(mut self, on: bool) -> Self {
        self.check_framing = on;
        self
    }

    fn report(
        &mut self,
        kind: Kind,
        key: String,
        ts_us: i64,
        expected: String,
        came: String,
        sample: String,
    ) {
        // One line in the app's log for each fingerprint (kind and key), so
        // a digest of the log finds it. Neither text holds an identifier:
        // both are stored and shown as they are.
        if self.logged.insert((kind, key.clone())) {
            tracing::warn!(
                kind = kind.name(),
                key = %key,
                "traffic did not match what Kantei reads: expected {expected}; came {came}"
            );
        }
        let finding = self.found.entry((kind, key)).or_insert_with(|| Finding {
            expected: expected.clone(),
            came: came.clone(),
            count: 0,
            first_us: ts_us,
            last_us: ts_us,
            sample: sample.clone(),
        });
        finding.count += 1;
        finding.last_us = finding.last_us.max(ts_us);
        finding.first_us = finding.first_us.min(ts_us);
        finding.came = came;
        if finding.sample.is_empty() {
            finding.sample = sample;
        }
    }

    /// Offer one UDP payload of the game channel that `remote` sent or
    /// received, sent by `sender`. Payloads that are not game channel
    /// packets are counted and ignored.
    pub fn offer(&mut self, ts_us: i64, remote: SocketAddrV4, sender: Sender, payload: &[u8]) {
        let parsed = parse_packet(payload, sender).is_ok();
        self.parsed_any |= parsed;
        if self.flows.len() < MAX_FLOWS || self.flows.contains_key(&remote) {
            let flow = self.flows.entry(remote).or_default();
            flow.payloads += 1;
            flow.parsed += u64::from(parsed);
            if !parsed && flow.first_unparsed.is_none() {
                flow.first_unparsed =
                    Some(payload[..payload.len().min(FRAMING_SAMPLE_BYTES)].to_vec());
            }
        }
        if !parsed {
            return;
        }
        let Ok(messages) = self.assembler.offer(payload, sender) else {
            return;
        };
        for message in &messages {
            match message.sender {
                Sender::Client => self.client_message(ts_us, message),
                Sender::Server => self.server_message(ts_us, message),
            }
        }
    }

    fn client_message(&mut self, ts_us: i64, message: &Message) {
        for block in content_blocks(message).unwrap_or_default() {
            if block.has_properties {
                continue;
            }
            match block.part {
                None if block.bits <= SMALL_BLOCK_BITS => {
                    for call in calls(message, &block, ACTOR_CALL_LIMIT).unwrap_or_default() {
                        if self.small_calls.len() >= SMALL_CALLS_KEPT {
                            self.small_calls.pop_front();
                        }
                        self.small_calls.push_back(SmallCall {
                            ts_us,
                            index: call.index,
                            bits: call.bits,
                            data: if call.bits <= SMALL_CALL_DATA_BITS {
                                bits_hex(message, call.start, call.bits)
                            } else {
                                String::new()
                            },
                        });
                    }
                }
                Some(_) if self.in_fight => match calls(message, &block, PART_CALL_LIMIT) {
                    Some(found) => {
                        for call in found {
                            let entry = self
                                .part_calls
                                .entry(call.index)
                                .or_insert((0, call.bits, call.bits));
                            entry.0 += 1;
                            entry.1 = entry.1.min(call.bits);
                            entry.2 = entry.2.max(call.bits);
                        }
                    }
                    None => self.part_blocks_unfitted += 1,
                },
                _ => {}
            }
        }
        if self.in_fight {
            self.fight_skill_uses += skills::read(message).len() as u32;
        }
        let found = read_hit_messages(message);
        let mut any_report = false;
        for message in found {
            if let HitMessage::Report(report) = message {
                any_report = true;
                self.reports_seen += 1;
                if self.in_fight && !report.effects.is_empty() {
                    self.fight_player_reports += 1;
                }
                if self
                    .reports
                    .insert(report.request, report.claims.len())
                    .is_none()
                {
                    self.report_order.push_back(report.request);
                }
                while self.report_order.len() > MAX_PENDING {
                    if let Some(oldest) = self.report_order.pop_front() {
                        self.reports.remove(&oldest);
                    }
                }
            }
        }
        if !any_report
            && message.bit_len >= HIT_REPORT_MIN_BITS
            && find_fstring(&message.data, HIT_REPORT_TYPE).is_some()
        {
            let known_from = (HIT_REPORT_KNOWN_FROM_BIT / 8).min(message.data.len());
            self.report(
                Kind::HitReportLayout,
                HIT_REPORT_TYPE.to_owned(),
                ts_us,
                format!(
                    "a client message that names {HIT_REPORT_TYPE} reads as a hit report: \
                     the request number at bit 145, the type name at bit 218, three keyed \
                     numbers per hit"
                ),
                format!(
                    "a client message of {} bits names {HIT_REPORT_TYPE} and does not read",
                    message.bit_len
                ),
                hex(&message.data[known_from..], SAMPLE_BYTES),
            );
        }
    }

    fn server_message(&mut self, ts_us: i64, message: &Message) {
        for found in read_hit_messages(message) {
            let HitMessage::Answer(answer) = found else {
                continue;
            };
            match self.reports.remove(&answer.request) {
                // An answer without hits is the server's no, not a layout:
                // five were seen in one real capture of the known build.
                Some(claims) if claims != answer.hits.len() && !answer.hits.is_empty() => self.report(
                    Kind::HitCountMismatch,
                    "claims".to_owned(),
                    ts_us,
                    "a hit report with as many groups of three keyed numbers as its answer has hits"
                        .to_owned(),
                    format!(
                        "request {}: the report has {claims}, the answer {} hits",
                        answer.request,
                        answer.hits.len()
                    ),
                    format!(
                        "request {}: {claims} claims in the report, {} hits in the answer",
                        answer.request,
                        answer.hits.len()
                    ),
                ),
                Some(_) => {}
                // Before the first report, the capture may have started
                // mid-fight; after it, a dropped packet or two is the socket's.
                None if self.reports_seen > 0 => {
                    self.orphan_answers += 1;
                    if self.orphan_answers >= MIN_ORPHAN_ANSWERS {
                        self.report(
                            Kind::HitAnswerWithoutReport,
                            "answer".to_owned(),
                            ts_us,
                            "a hit report from the client before each hit answer of the \
                             server, with the same request number"
                                .to_owned(),
                            format!(
                                "an answer to request {} with {} hits, and no report with that \
                                 number; {} such answers in this capture",
                                answer.request,
                                answer.hits.len(),
                                self.orphan_answers
                            ),
                            format!("request {}", answer.request),
                        );
                    }
                }
                None => {}
            }
        }
    }

    /// A fight started.
    pub fn fight_started(&mut self, fight: &Fight) {
        self.in_fight = true;
        self.part_calls.clear();
        self.part_blocks_unfitted = 0;
        self.fight_skill_uses = 0;
        self.fight_player_reports = 0;
        if fight.started_by == FightStart::Hits {
            self.hits_started = Some(self.small_calls_sample(fight.started_at_us));
        }
    }

    /// The small calls seen lately, each with how long before `at_us`.
    fn small_calls_sample(&self, at_us: i64) -> String {
        if self.small_calls.is_empty() {
            return "no call in a block of 64 bits or less was seen on the client's actor channel"
                .to_owned();
        }
        self.small_calls
            .iter()
            .map(|call| {
                format!(
                    "t{:+.2}s call {} bits {} data {}",
                    (call.ts_us - at_us) as f64 / 1_000_000.0,
                    call.index,
                    call.bits,
                    if call.data.is_empty() {
                        "-"
                    } else {
                        &call.data
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A fight ended.
    pub fn fight_ended(&mut self, fight: &Fight) {
        self.in_fight = false;
        let ended_us = fight.ended_at_us.unwrap_or(fight.started_at_us);
        // A fight the call ended was only begun before the capture: the
        // call is where it was.
        if fight.started_by == FightStart::Hits
            && fight.ended_by != Some(FightEnd::StateCall)
            && fight.hit_reports >= MIN_REPORTS_BY_HITS
        {
            let sample = self
                .hits_started
                .take()
                .unwrap_or_else(|| self.small_calls_sample(fight.started_at_us));
            self.report(
                Kind::FightStateCall,
                FIGHT_STATE_CALL.to_string(),
                ended_us,
                format!(
                    "call {FIGHT_STATE_CALL} of the client's actor channel, 1 bit set, before \
                     the first hit report of a fight, and cleared after its last"
                ),
                format!(
                    "a fight of {} hit reports was started by its hits; the call never came",
                    fight.hit_reports
                ),
                sample,
            );
        }
        if self.fight_player_reports >= MIN_REPORTS_FOR_SKILLS && self.fight_skill_uses == 0 {
            let mut sample: Vec<String> = self
                .part_calls
                .iter()
                .map(|(index, (count, min, max))| {
                    if min == max {
                        format!("call {index} ×{count} ({min} bits)")
                    } else {
                        format!("call {index} ×{count} ({min}..{max} bits)")
                    }
                })
                .collect();
            if self.part_blocks_unfitted > 0 {
                sample.push(format!(
                    "{} blocks on parts that a count of 100 calls did not divide",
                    self.part_blocks_unfitted
                ));
            }
            if sample.is_empty() {
                sample.push("no call on a character's part was seen during the fight".to_owned());
            }
            self.report(
                Kind::SkillCall,
                format!("{START_CALL}/{CONTINUE_CALL}"),
                ended_us,
                format!(
                    "calls {START_CALL} (start) and {CONTINUE_CALL} (continue) on a character's \
                     part, one for each skill the player uses in a fight"
                ),
                format!(
                    "a fight of {} hit reports, {} of them the player's, and no skill call",
                    fight.hit_reports, self.fight_player_reports
                ),
                sample.join("\n"),
            );
        }
    }

    /// Hits the hit tracker read.
    pub fn hits(&mut self, hits: &[Hit]) {
        for hit in hits {
            let Some(number) = hit.effect else {
                continue;
            };
            if effects::effect(number).is_some() {
                continue;
            }
            self.report(
                Kind::EffectName,
                number.to_string(),
                hit.at_us,
                format!(
                    "an effect number that effects.json names (game data {})",
                    game_data_version()
                ),
                format!(
                    "effect {number} dealt a hit by {}",
                    unit_label(&hit.attacker)
                ),
                format!("effect {number}"),
            );
        }
    }

    /// The player's location changed. An id the table has without an
    /// English name is known: only an id the table lacks is reported.
    pub fn location(&mut self, location: &Location) {
        let (id, came) = match &location.place {
            Place::Instance {
                id,
                name: None,
                level,
                ..
            } if !location::instance_known(id) => {
                (id, format!("instance {id}, difficulty {level}"))
            }
            Place::Activity { id, name: None, .. } if !location::instance_known(id) => {
                (id, format!("activity {id}"))
            }
            _ => return,
        };
        self.report(
            Kind::InstanceName,
            id.clone(),
            location.since_us,
            format!(
                "an id among the {} of instances.json (game data {})",
                source().instances,
                game_data_version()
            ),
            came,
            id.clone(),
        );
    }

    /// A pull-history message was read.
    pub(crate) fn pull_event(&mut self, ts_us: i64, event: &HistoryEvent) {
        let HistoryEvent::Page(page) = event else {
            return;
        };
        self.pull_page(ts_us, page);
    }

    fn pull_page(&mut self, ts_us: i64, page: &PullPage) {
        let mut unknown: Vec<(String, String)> = Vec::new();
        for record in &page.records {
            let ids =
                std::iter::once(record.reward_id()).chain(record.items.iter().map(String::as_str));
            for id in ids {
                if !id.is_empty() && self.names.get(id).is_none() {
                    unknown.push((id.to_owned(), record.pool.clone()));
                }
            }
        }
        for (id, pool) in unknown {
            self.report(
                Kind::RewardName,
                id.clone(),
                ts_us,
                format!(
                    "an id among the {} of names.json (game data {})",
                    source().names,
                    game_data_version()
                ),
                format!("{id} in the history of {pool}"),
                id,
            );
        }
    }

    /// A pull-history message was found and did not decode.
    pub(crate) fn pull_problem(&mut self, problem: &PullProblem) {
        let (kind, what) = if problem.page {
            (Kind::PullPageLayout, "history page")
        } else {
            (Kind::BoardStateLayout, "board state")
        };
        self.report(
            kind,
            problem.name.to_owned(),
            problem.ts_us,
            format!(
                "a {what} that decodes as the game sent it in version {}",
                game_data_version()
            ),
            problem.error.clone(),
            hex(&problem.sample, SAMPLE_BYTES),
        );
    }

    /// The capture is over.
    pub fn finish(&mut self, ts_us: i64) {
        self.in_fight = false;
        if self.parsed_any || !self.check_framing {
            return;
        }
        let Some((remote, flow)) = self.flows.iter().max_by_key(|(_, flow)| flow.payloads) else {
            return;
        };
        let (remote, payloads) = (*remote, flow.payloads);
        if payloads < MIN_FLOW_PAYLOADS {
            return;
        }
        let sample = flow
            .first_unparsed
            .as_ref()
            .map(|bytes| hex(bytes, FRAMING_SAMPLE_BYTES))
            .unwrap_or_default();
        self.report(
            Kind::Framing,
            "unreal".to_owned(),
            ts_us,
            "payloads of the game channel parse as Unreal packets: 6 handler bits, sequence \
             numbers, bunches that end at the closing bit"
                .to_owned(),
            format!("{payloads} payloads with {remote}, none parsed"),
            sample,
        );
    }

    /// The findings since the last call, as rows to store, with the
    /// versions filled in. Counts are since the last call too: the store
    /// adds them up.
    pub fn take_findings(&mut self, session_id: Option<i64>) -> Vec<NewDrift> {
        std::mem::take(&mut self.found)
            .into_iter()
            .map(|((kind, key), finding)| NewDrift {
                kind: kind.name().to_owned(),
                key,
                kantei_version: KANTEI_VERSION.to_owned(),
                game_data_version: game_data_version().to_owned(),
                game_version: None,
                expected: finding.expected,
                came: finding.came,
                count: finding.count,
                first_seen_us: finding.first_us,
                last_seen_us: finding.last_us,
                session_id,
                sample: finding.sample,
            })
            .collect()
    }

    /// Write the findings since the last call to the database. One that
    /// could not be written is kept for the next call.
    pub fn flush(&mut self, store: &Store, session_id: Option<i64>) {
        if self.found.is_empty() {
            return;
        }
        let kept = self.found.clone();
        let rows = self.take_findings(session_id);
        if let Err(error) = store.record_drift(&rows) {
            tracing::warn!("could not store drift reports: {error}");
            self.found = kept;
        }
    }

    /// The findings since the last call, as report entries.
    pub fn take_reports(&mut self) -> Vec<DriftReport> {
        self.take_findings(None)
            .into_iter()
            .map(|report| DriftReport::of(0, report))
            .collect()
    }
}

/// Feed a capture's game channel through every reader, in the order of
/// the live capture, and return the report entries it makes.
pub fn read_drift(path: &Path, names: Names) -> Result<Vec<DriftReport>, EngineError> {
    let packets = read_udp(path)?;
    let mut drift = DriftTracker::new(names);
    let Some(ends) = busiest_flow(&packets) else {
        return Ok(Vec::new());
    };
    let flow: Vec<&Captured> = packets
        .iter()
        .filter(|p| (p.src, p.dst) == ends || (p.dst, p.src) == ends)
        .collect();
    let server = find_server(&flow, ends);
    let mut combat = CombatTracker::new();
    let mut hits = HitTracker::new();
    let mut location = LocationTracker::new();
    let mut watcher = HistoryWatcher::default();
    let mut last_ts = 0;
    for packet in &flow {
        last_ts = packet.ts_us;
        let sender = if packet.dst == server {
            Sender::Client
        } else {
            Sender::Server
        };
        let mut events: Vec<CombatEvent> = combat.tick(packet.ts_us).into_iter().collect();
        if sender == Sender::Client {
            events.extend(combat.offer(packet.ts_us, server, &packet.payload));
        }
        for event in &events {
            match event {
                CombatEvent::Entered(fight) => drift.fight_started(fight),
                CombatEvent::Exited(fight) => drift.fight_ended(fight),
            }
        }
        let found = hits.offer(packet.ts_us, sender, &packet.payload);
        drift.hits(&found);
        if sender == Sender::Server {
            if let Some(place) = location.offer(packet.ts_us, server, &packet.payload) {
                drift.location(place);
            }
        }
        if let Some(event) = watcher.offer(packet.ts_us, &packet.payload) {
            drift.pull_event(packet.ts_us, &event);
        }
        for problem in watcher.take_problems() {
            drift.pull_problem(&problem);
        }
        drift.offer(packet.ts_us, server, sender, &packet.payload);
    }
    if let Some(CombatEvent::Exited(fight)) = combat.finish(last_ts) {
        drift.fight_ended(&fight);
    }
    drift.finish(last_ts);
    Ok(drift.take_reports())
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use nte_protocol::boards::{synth_board_states, BoardState};
    use nte_protocol::combat::synth_hit_report;
    use nte_protocol::hits::{
        synth_answer, synth_report, Change, Claim, HitAnswer, HitRecord, HitReport, HEALTH_KEY,
    };
    use nte_protocol::pulls::{synth_pull_page, PullPage, PullRecord};
    use nte_protocol::unreal::{synth_call_block, synth_packet, SynthBunch};

    use super::*;

    const SERVER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 10), 20_001);
    const SECOND: i64 = 1_000_000;

    /// Packets of both ends of one session, numbered as the game numbers them.
    struct Session {
        sequence: [u16; 2],
        reliable: [u16; 2],
    }

    impl Session {
        fn new() -> Self {
            Self {
                sequence: [0; 2],
                reliable: [0; 2],
            }
        }

        fn packet(&mut self, sender: Sender, call: u32, arguments: (Vec<u8>, usize)) -> Vec<u8> {
            let end = usize::from(sender == Sender::Server);
            self.sequence[end] += 1;
            self.reliable[end] += 1;
            let (data, data_bits) = synth_call_block(256, &[(call, &arguments.0, arguments.1)]);
            let bunch = SynthBunch {
                channel: 3,
                reliable: Some(self.reliable[end]),
                data,
                data_bits,
                ..SynthBunch::default()
            };
            synth_packet(sender, self.sequence[end], 0, &[bunch])
        }
    }

    fn new_tracker() -> DriftTracker {
        DriftTracker::new(Names::builtin())
    }

    fn claim() -> Claim {
        Claim {
            damage: 10.0,
            health_before: 100.0,
            max_health: 100.0,
            critical_factor: None,
            element: None,
        }
    }

    /// A report of a monster's hit: it names no effect.
    fn report(request: u32, claims: usize) -> (Vec<u8>, usize) {
        synth_report(&HitReport {
            request,
            claims: vec![claim(); claims],
            effects: Vec::new(),
        })
    }

    /// A report of the player's own hit: it names the effect that dealt it.
    fn player_report(request: u32, claims: usize) -> (Vec<u8>, usize) {
        synth_report(&HitReport {
            request,
            claims: vec![claim(); claims],
            effects: vec![1; claims],
        })
    }

    fn answer(request: u32, hits: usize) -> (Vec<u8>, usize) {
        let record = HitRecord {
            target: Unit::Entity {
                id: [7, 8, 9, 10],
                group: 0,
                member: 0,
                extra: 0,
            },
            health_left: 90.0,
            state: 0,
            flag: 1,
            changes: vec![Change {
                key: HEALTH_KEY,
                value: -10,
            }],
        };
        synth_answer(&HitAnswer {
            request,
            attacker: Unit::Character {
                id: "1036".to_owned(),
            },
            hits: vec![record; hits],
            effects: Vec::new(),
            server_seconds: 100.0,
            tail_flags: 0,
            tail_name: None,
        })
    }

    fn fight(started_by: FightStart, hit_reports: u32) -> Fight {
        Fight {
            started_at_us: 10 * SECOND,
            started_by,
            ended_at_us: Some(20 * SECOND),
            ended_by: None,
            hit_reports,
            first_hit_us: Some(11 * SECOND),
            last_hit_us: Some(19 * SECOND),
        }
    }

    /// The reports taken, as `(kind, key, count)`.
    fn kinds(tracker: &mut DriftTracker) -> Vec<(String, String, i64)> {
        tracker
            .take_reports()
            .into_iter()
            .map(|report| (report.kind, report.key, report.count))
            .collect()
    }

    #[test]
    fn every_report_names_both_versions() {
        let mut tracker = new_tracker();
        tracker.fight_ended(&fight(FightStart::Hits, 3));
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.kantei_version, KANTEI_VERSION);
        assert_eq!(report.game_data_version, game_data_version());
        assert!(report.game_data_version.starts_with("1."));
        assert_eq!(report.game_version, None);
        assert_eq!(report.title, "Fight state call");
        assert!(report.expected.contains("822"));
        assert!(report.came.contains("3 hit reports"));
        assert_eq!(report.first_seen_us, 20 * SECOND);
        assert!(!report.sample.is_empty());
        // Taken: nothing is reported twice.
        assert!(tracker.take_reports().is_empty());
    }

    #[test]
    fn a_fight_started_by_hits_reports_the_calls_seen_before_it() {
        let mut session = Session::new();
        let mut tracker = new_tracker();
        // A small call the client sent before the fight: a moved state call.
        let small = {
            let (data, data_bits) = synth_call_block(900, &[(823, &[1], 1)]);
            session.sequence[0] += 1;
            session.reliable[0] += 1;
            synth_packet(
                Sender::Client,
                session.sequence[0],
                0,
                &[SynthBunch {
                    channel: 4,
                    reliable: Some(session.reliable[0]),
                    data,
                    data_bits,
                    ..SynthBunch::default()
                }],
            )
        };
        tracker.offer(9 * SECOND + 600_000, SERVER, Sender::Client, &small);
        // A longer call could carry a number: its data is not kept.
        let longer = {
            let (data, data_bits) = synth_call_block(900, &[(824, &[0xab, 0xcd], 16)]);
            session.sequence[0] += 1;
            session.reliable[0] += 1;
            synth_packet(
                Sender::Client,
                session.sequence[0],
                0,
                &[SynthBunch {
                    channel: 4,
                    reliable: Some(session.reliable[0]),
                    data,
                    data_bits,
                    ..SynthBunch::default()
                }],
            )
        };
        tracker.offer(9 * SECOND + 800_000, SERVER, Sender::Client, &longer);
        tracker.fight_started(&fight(FightStart::Hits, 0));
        tracker.fight_ended(&fight(FightStart::Hits, 3));
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "fight_state_call");
        assert_eq!(reports[0].key, "822");
        assert!(
            reports[0]
                .sample
                .contains("t-0.40s call 823 bits 1 data 01"),
            "{}",
            reports[0].sample
        );
        assert!(
            reports[0]
                .sample
                .contains("t-0.20s call 824 bits 16 data -"),
            "{}",
            reports[0].sample
        );
        assert!(!reports[0].sample.contains("abcd"));
    }

    #[test]
    fn a_fight_the_call_ended_was_begun_before_the_capture() {
        let mut tracker = new_tracker();
        tracker.fight_started(&fight(FightStart::Hits, 0));
        let ended_by_call = Fight {
            ended_by: Some(FightEnd::StateCall),
            ..fight(FightStart::Hits, 10)
        };
        tracker.fight_ended(&ended_by_call);
        assert!(kinds(&mut tracker).is_empty());
    }

    #[test]
    fn a_fight_declared_by_the_call_reports_nothing() {
        let mut tracker = new_tracker();
        tracker.fight_started(&fight(FightStart::StateCall, 0));
        tracker.fight_ended(&fight(FightStart::StateCall, 2));
        assert!(kinds(&mut tracker).is_empty());
    }

    #[test]
    fn a_short_fight_by_hits_is_an_effect_that_lingered() {
        let mut tracker = new_tracker();
        tracker.fight_started(&fight(FightStart::Hits, 0));
        tracker.fight_ended(&fight(FightStart::Hits, MIN_REPORTS_BY_HITS - 1));
        assert!(kinds(&mut tracker).is_empty());
    }

    #[test]
    fn a_fight_with_hits_and_no_skill_call_tallies_the_calls_on_parts() {
        let mut session = Session::new();
        let mut tracker = new_tracker();
        tracker.fight_started(&fight(FightStart::StateCall, 0));
        for request in 0..MIN_REPORTS_FOR_SKILLS {
            let sent = session.packet(Sender::Client, 101, player_report(request, 1));
            tracker.offer(11 * SECOND, SERVER, Sender::Client, &sent);
        }
        for _ in 0..3 {
            let (arguments, bits) = skills::synth_skill_use(12_000, None);
            let (data, data_bits) =
                nte_protocol::unreal::synth_part_call_block(412, 100, &[(75, &arguments, bits)]);
            session.sequence[0] += 1;
            session.reliable[0] += 1;
            let packet = synth_packet(
                Sender::Client,
                session.sequence[0],
                0,
                &[SynthBunch {
                    channel: 12,
                    reliable: Some(session.reliable[0]),
                    data,
                    data_bits,
                    ..SynthBunch::default()
                }],
            );
            tracker.offer(12 * SECOND, SERVER, Sender::Client, &packet);
        }
        tracker.fight_ended(&fight(FightStart::StateCall, MIN_REPORTS_FOR_SKILLS));
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "skill_call");
        assert_eq!(reports[0].key, "74/84");
        assert!(
            reports[0].sample.starts_with("call 75 ×3 ("),
            "{}",
            reports[0].sample
        );
        assert!(reports[0].came.contains("5 of them the player's"));

        // A short fight can be an effect that lingered: no report.
        tracker.fight_started(&fight(FightStart::StateCall, 0));
        for request in 0..MIN_REPORTS_FOR_SKILLS - 1 {
            let sent = session.packet(Sender::Client, 101, player_report(request, 1));
            tracker.offer(21 * SECOND, SERVER, Sender::Client, &sent);
        }
        tracker.fight_ended(&fight(FightStart::StateCall, MIN_REPORTS_FOR_SKILLS - 1));
        assert!(kinds(&mut tracker).is_empty());

        // Only monsters hit: taking hits needs no skill.
        tracker.fight_started(&fight(FightStart::StateCall, 0));
        for request in 0..MIN_REPORTS_FOR_SKILLS + 2 {
            let sent = session.packet(Sender::Client, 101, report(request, 1));
            tracker.offer(31 * SECOND, SERVER, Sender::Client, &sent);
        }
        tracker.fight_ended(&fight(FightStart::StateCall, MIN_REPORTS_FOR_SKILLS + 2));
        assert!(kinds(&mut tracker).is_empty());
    }

    #[test]
    fn a_message_that_names_the_report_type_but_does_not_read_is_reported() {
        let mut session = Session::new();
        let mut tracker = new_tracker();
        let filler = session.packet(Sender::Client, 101, synth_hit_report());
        tracker.offer(SECOND, SERVER, Sender::Client, &filler);
        let filler = session.packet(Sender::Client, 101, synth_hit_report());
        tracker.offer(2 * SECOND, SERVER, Sender::Client, &filler);
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "hit_report_layout");
        assert_eq!(reports[0].count, 2);
        assert_eq!(reports[0].sample.len(), SAMPLE_BYTES * 2 + '…'.len_utf8());
        // The sample starts at the report's known part, not at the
        // undocumented bits before it.
        let mut assembler = Assembler::new();
        let messages = assembler.offer(&filler, Sender::Client).unwrap();
        let message = &messages[0];
        let known_from = HIT_REPORT_KNOWN_FROM_BIT / 8;
        assert_eq!(
            reports[0].sample,
            hex(&message.data[known_from..], SAMPLE_BYTES)
        );
        assert_ne!(reports[0].sample, hex(&message.data, SAMPLE_BYTES));

        // A real report is not.
        let real = session.packet(Sender::Client, 101, report(1, 1));
        tracker.offer(3 * SECOND, SERVER, Sender::Client, &real);
        assert!(kinds(&mut tracker).is_empty());
    }

    #[test]
    fn answers_are_matched_to_their_reports() {
        let mut session = Session::new();
        let mut tracker = new_tracker();
        // Before any report, the capture may have started mid-fight.
        let early = session.packet(Sender::Server, 101, answer(1, 1));
        tracker.offer(SECOND, SERVER, Sender::Server, &early);
        assert!(kinds(&mut tracker).is_empty());

        let sent = session.packet(Sender::Client, 101, report(2, 2));
        tracker.offer(2 * SECOND, SERVER, Sender::Client, &sent);
        let answered = session.packet(Sender::Server, 101, answer(2, 2));
        tracker.offer(2 * SECOND + 50_000, SERVER, Sender::Server, &answered);
        assert!(kinds(&mut tracker).is_empty());

        let sent = session.packet(Sender::Client, 101, report(3, 2));
        tracker.offer(3 * SECOND, SERVER, Sender::Client, &sent);
        let answered = session.packet(Sender::Server, 101, answer(3, 1));
        tracker.offer(3 * SECOND + 50_000, SERVER, Sender::Server, &answered);
        // Two answers without a report are packets the socket dropped.
        for request in [9, 10] {
            let orphan = session.packet(Sender::Server, 101, answer(request, 1));
            tracker.offer(4 * SECOND, SERVER, Sender::Server, &orphan);
        }
        // An answer without hits is the server's no, not a mismatch.
        let sent = session.packet(Sender::Client, 101, report(4, 1));
        tracker.offer(5 * SECOND, SERVER, Sender::Client, &sent);
        let refused = session.packet(Sender::Server, 101, answer(4, 0));
        tracker.offer(5 * SECOND + 50_000, SERVER, Sender::Server, &refused);
        assert_eq!(
            kinds(&mut tracker),
            [("hit_count_mismatch".to_owned(), "claims".to_owned(), 1)]
        );

        // The third is one too many.
        let orphan = session.packet(Sender::Server, 101, answer(11, 1));
        tracker.offer(6 * SECOND, SERVER, Sender::Server, &orphan);
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "hit_answer_without_report");
        assert!(
            reports[0].came.contains("3 such answers"),
            "{}",
            reports[0].came
        );
    }

    #[test]
    fn an_instance_the_table_lacks_is_reported_once_per_id() {
        let mut tracker = new_tracker();
        let unknown = Location {
            place: Place::Instance {
                id: "Sample_Unknown_001".to_owned(),
                name: None,
                category: None,
                level: 3,
            },
            since_us: SECOND,
        };
        tracker.location(&unknown);
        tracker.location(&unknown);
        let known = Location {
            place: Place::Instance {
                id: "DLC_equipment_001".to_owned(),
                name: Some("Known".to_owned()),
                category: None,
                level: 3,
            },
            since_us: 2 * SECOND,
        };
        tracker.location(&known);
        tracker.location(&Location {
            place: Place::OpenWorld,
            since_us: 3 * SECOND,
        });
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "instance_name");
        assert_eq!(reports[0].key, "Sample_Unknown_001");
        assert_eq!(reports[0].count, 2);
        assert_eq!(reports[0].came, "instance Sample_Unknown_001, difficulty 3");
        assert!(reports[0].expected.contains("instances.json"));

        // An id the table has without an English name is known.
        assert!(location::instance_known("WeeklyClone_Boss39"));
        assert_eq!(location::instance_name("WeeklyClone_Boss39"), None);
        tracker.location(&Location {
            place: Place::Instance {
                id: "WeeklyClone_Boss39".to_owned(),
                name: None,
                category: None,
                level: 1,
            },
            since_us: 4 * SECOND,
        });
        assert!(kinds(&mut tracker).is_empty());
    }

    fn hit(effect: Option<u32>) -> Hit {
        Hit {
            at_us: SECOND,
            request: 1,
            attacker: Unit::Character {
                id: "1036".to_owned(),
            },
            reported_by: None,
            target: Unit::Entity {
                id: [7, 8, 9, 10],
                group: 0,
                member: 0,
                extra: 0,
            },
            damage: 10,
            health_left: 90.0,
            defeated: false,
            critical: None,
            element: None,
            break_bar: None,
            claimed: None,
            max_health: None,
            other_changes: Vec::new(),
            server_seconds: 100.0,
            reported_at_us: None,
            attacker_name: None,
            target_name: None,
            effect,
            skill: None,
        }
    }

    #[test]
    fn an_effect_the_table_lacks_is_reported() {
        let mut tracker = new_tracker();
        tracker.hits(&[
            hit(Some(1)),
            hit(None),
            hit(Some(9_999_999)),
            hit(Some(9_999_999)),
        ]);
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "effect_name");
        assert_eq!(reports[0].key, "9999999");
        assert_eq!(reports[0].count, 2);
        assert_eq!(
            reports[0].came,
            "effect 9999999 dealt a hit by character 1036"
        );
        assert_eq!(reports[0].sample, "effect 9999999");
    }

    fn page(reward: &str, items: &[&str]) -> PullPage {
        PullPage {
            page: Some(1),
            selector: Some(8),
            records: vec![PullRecord {
                roll: 0,
                reward: reward.to_owned(),
                items: items.iter().map(|item| (*item).to_owned()).collect(),
                pool: "CardPool_Sample".to_owned(),
                banner: "Lottery_Sample".to_owned(),
                ticks: 638_000_000_000_000_000,
            }],
        }
    }

    #[test]
    fn a_reward_the_names_lack_is_reported() {
        let mut tracker = new_tracker();
        tracker.pull_event(SECOND, &HistoryEvent::Page(page("1036,1", &["1036"])));
        assert!(kinds(&mut tracker).is_empty());
        tracker.pull_event(
            2 * SECOND,
            &HistoryEvent::Page(page(
                "Sample_Unknown_Reward,30",
                &["Sample_Unknown_Reward", "1036"],
            )),
        );
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "reward_name");
        assert_eq!(reports[0].key, "Sample_Unknown_Reward");
        // Once as the reward and once as an item.
        assert_eq!(reports[0].count, 2);
        assert_eq!(
            reports[0].came,
            "Sample_Unknown_Reward in the history of CardPool_Sample"
        );
    }

    #[test]
    fn a_page_or_board_state_that_does_not_decode_is_reported_with_its_header() {
        let mut watcher = HistoryWatcher::default();
        let mut tracker = new_tracker();
        let whole = synth_pull_page(&page("1036,1", &["1036"]), 3);
        assert!(watcher.offer(SECOND, &whole).is_some());
        assert!(watcher.take_problems().is_empty());
        // Cut inside its records: the page ends before they do.
        let page_cut = &whole[..whole.len() - 12];
        assert!(watcher.offer(2 * SECOND, page_cut).is_none());
        let boards = vec![BoardState {
            board: "Lottery_Permanent".to_owned(),
            map_type: "CardPool_NewRole".to_owned(),
            map_id: "41".to_owned(),
            side_path: "Side".to_owned(),
            pool: "CardPool_NewRole".to_owned(),
            rolls_since_top: 40,
            total_rolls: 529,
            gift_progress: 9,
            total_rolls_again: 529,
            flag: 1,
            unknown: 36,
        }];
        let boards_whole = synth_board_states(&boards, 2);
        assert!(watcher.offer(3 * SECOND, &boards_whole).is_some());
        let board_cut = &boards_whole[..boards_whole.len() - 12];
        assert!(watcher.offer(4 * SECOND, board_cut).is_none());
        let problems = watcher.take_problems();
        assert_eq!(problems.len(), 2);
        for problem in &problems {
            tracker.pull_problem(problem);
        }
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].kind, "pull_page_layout");
        assert_eq!(reports[1].kind, "board_state_layout");
        for report in &reports {
            assert!(report.came.contains("ends before"), "{}", report.came);
            assert!(!report.sample.is_empty());
            assert!(report.sample.len() <= SAMPLE_BYTES * 2 + '…'.len_utf8());
        }
        // Each sample starts at the byte of the struct name, not at the
        // undocumented bytes before it.
        for (report, (payload, name)) in reports.iter().zip([
            (page_cut, nte_protocol::pulls::RECORD_STRUCT),
            (board_cut, nte_protocol::boards::BOARD_STRUCT),
        ]) {
            let from = find_fstring(payload, name).unwrap() / 8;
            // The page has a header before its name; the board state is
            // written with two lead bits only.
            assert_eq!(from > 0, name == nte_protocol::pulls::RECORD_STRUCT);
            let to = payload.len().min(from + SAMPLE_BYTES);
            assert_eq!(
                report.sample,
                hex(&payload[from..to], SAMPLE_BYTES),
                "{name}"
            );
        }
    }

    #[test]
    fn a_channel_that_never_parses_is_reported_once_at_the_end() {
        let mut tracker = new_tracker();
        for n in 0..MIN_FLOW_PAYLOADS {
            // Random bytes with the handshake bit set never parse.
            let payload = vec![0x80 | (n % 7) as u8, 0x5a, 0x3c, 0x77, 0x01, 0x02];
            tracker.offer(SECOND + n as i64, SERVER, Sender::Client, &payload);
        }
        tracker.finish(5 * SECOND);
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "framing");
        assert_eq!(
            reports[0].came,
            format!("{MIN_FLOW_PAYLOADS} payloads with {SERVER}, none parsed")
        );
        assert_eq!(reports[0].sample, "805a3c770102");

        // A channel that parses even once has not changed its framing.
        let mut tracker = new_tracker();
        let mut session = Session::new();
        let real = session.packet(Sender::Client, 101, report(1, 1));
        tracker.offer(SECOND, SERVER, Sender::Client, &real);
        for n in 0..MIN_FLOW_PAYLOADS {
            tracker.offer(
                SECOND + n as i64,
                SERVER,
                Sender::Client,
                &[0x80, 0x5a, 0x3c],
            );
        }
        tracker.finish(5 * SECOND);
        assert!(kinds(&mut tracker).is_empty());
    }

    #[test]
    fn a_remote_past_the_first_eight_still_counts_as_parsed() {
        let mut tracker = new_tracker();
        let other = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 99), 443);
        for n in 0..MIN_FLOW_PAYLOADS {
            tracker.offer(
                SECOND + n as i64,
                other,
                Sender::Client,
                &[0x81, 0x11, 0x22],
            );
        }
        for port in 1..MAX_FLOWS as u16 {
            let remote = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 99), 443 + port);
            tracker.offer(2 * SECOND, remote, Sender::Client, &[0x81, 0x11, 0x22]);
        }
        assert_eq!(tracker.flows.len(), MAX_FLOWS);
        // The game server, found after eight other remotes, parses.
        let mut session = Session::new();
        let real = session.packet(Sender::Client, 101, report(1, 1));
        tracker.offer(3 * SECOND, SERVER, Sender::Client, &real);
        assert!(!tracker.flows.contains_key(&SERVER));
        tracker.finish(5 * SECOND);
        assert!(kinds(&mut tracker).is_empty());

        // The first remote's sample is its own, and the check is off when
        // the capture is not filtered to the game's traffic.
        let mut tracker = new_tracker().with_framing_check(false);
        for n in 0..MIN_FLOW_PAYLOADS {
            tracker.offer(
                SECOND + n as i64,
                other,
                Sender::Client,
                &[0x81, 0x11, 0x22],
            );
        }
        tracker.finish(5 * SECOND);
        assert!(kinds(&mut tracker).is_empty());
        let mut tracker = new_tracker();
        tracker.offer(SECOND, SERVER, Sender::Client, &[0x80, 0x5a, 0x3c]);
        for n in 0..MIN_FLOW_PAYLOADS {
            tracker.offer(
                SECOND + n as i64,
                other,
                Sender::Client,
                &[0x81, 0x11, 0x22],
            );
        }
        tracker.finish(5 * SECOND);
        let reports = tracker.take_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].came,
            format!("{MIN_FLOW_PAYLOADS} payloads with {other}, none parsed")
        );
        assert_eq!(reports[0].sample, "811122");
    }

    #[test]
    fn the_sample_matches_until_one_call_number_moves() {
        let dir = std::env::temp_dir().join(format!("nte-drift-sample-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clean = dir.join("clean.pcap");
        crate::sample::write_pcap(&clean, &[]).unwrap();
        assert!(read_drift(&clean, Names::builtin()).unwrap().is_empty());

        let moved = dir.join("moved.pcap");
        crate::sample::write_pcap(&moved, &[(FIGHT_STATE_CALL, FIGHT_STATE_CALL + 1)]).unwrap();
        let reports = read_drift(&moved, Names::builtin()).unwrap();
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.kind, "fight_state_call");
        assert_eq!(report.key, "822");
        assert_eq!(report.count, 1);
        assert_eq!(report.kantei_version, KANTEI_VERSION);
        assert_eq!(report.game_data_version, game_data_version());
        assert!(report.came.contains("12 hit reports"));
        assert!(
            report.sample.contains("call 823 bits 1 data 01"),
            "{}",
            report.sample
        );

        let skills = dir.join("skills.pcap");
        crate::sample::write_pcap(&skills, &[(START_CALL, START_CALL + 1)]).unwrap();
        let reports = read_drift(&skills, Names::builtin()).unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, "skill_call");
        assert_eq!(reports[0].sample, "call 75 ×12 (600 bits)");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn findings_go_to_the_database_and_add_up() {
        let store = Store::open_in_memory().unwrap();
        let session = store.create_session(SECOND, "sample.pcap").unwrap();
        let mut tracker = new_tracker();
        tracker.fight_ended(&fight(FightStart::Hits, 3));
        tracker.flush(&store, Some(session));
        tracker.fight_ended(&fight(FightStart::Hits, 4));
        tracker.flush(&store, Some(session));
        tracker.flush(&store, Some(session));
        let rows = store.drift_reports().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].report.count, 2);
        assert_eq!(rows[0].report.session_id, Some(session));
        assert!(rows[0].report.came.contains("4 hit reports"));

        // A capture the database does not know keeps the findings for later.
        let mut tracker = new_tracker();
        tracker.fight_ended(&fight(FightStart::Hits, 3));
        tracker.flush(&store, Some(session + 7));
        assert_eq!(store.drift_reports().unwrap().len(), 1);
        tracker.flush(&store, None);
        assert_eq!(store.drift_reports().unwrap()[0].report.count, 3);
    }
}
