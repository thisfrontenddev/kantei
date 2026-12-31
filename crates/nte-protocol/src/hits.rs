//! Hits: what the game client reports and what the server answers.
//!
//! Every hit goes through one exchange on the game channel:
//!
//! 1. **The client reports it.** A call whose arguments name the type
//!    `FCharacterForNet` says who hit whom, with a request number. For each
//!    hit it also carries the damage the client worked out, the target's
//!    health before the hit and its maximum health.
//! 2. **The server answers** with the same request number: the attacker, and
//!    for each target its health afterwards and a short list of attribute
//!    changes. The change keyed [`HEALTH_KEY`] is the number the game shows.
//!
//! The answer is decoded in full: on six captures of game version 1.6.x all
//! 1,251 answers parse to their last bit, and over a fight each target's
//! health equals its previous health plus the change. The report is decoded
//! only where its layout is known (see [`HitReport`]): its request number,
//! the three numbers of each hit, and the gameplay effect that dealt it.
//!
//! # The effect in a report
//!
//! For each hit a report holds, somewhere after the type name:
//!
//! ```text
//! unit     the attacker
//! unit     the target
//! 4 bits   flags; with the second set, 16 more bits follow
//! (16 bits the effect's stacks, for one that stacks; the server multiplies
//!          the damage by them when the client did not)
//! u32      the effect, by its `UniqueIndex` in the game's
//!          `DT_GameplayEffectMappingData` table
//! then     with the fourth flag set: u16 11 and a u16 count of a list;
//!          otherwise a u32 count
//! ```
//!
//! It is found by that shape, for hits one of the player's characters
//! dealt: a unit that names a character is nearly all fixed bits. In three
//! captures the shape was found in 286 of the 314 reports, once per target,
//! and nowhere else in them. The other 28 are hits by monsters and the
//! game's own removals. The effect's name is the game's own name for what
//! hit: `GE_Player_Zankou_Branch1_Damage`.
//!
//! # The calculation in a report
//!
//! After its effect, each hit of a report has the numbers the client got
//! its damage from:
//!
//! ```text
//! f32      the damage, the same number as in the claim
//! u32      the element, by number; 8 is true damage
//! f32      the damage before the factors
//! f32      0
//! f32      the critical factor: 1, or for a critical hit the attacker's
//!          critical damage (3.64 for +264%)
//! f32      the factor of damage bonuses
//! f32      the factor of the target's defence
//! f32      the factor of the target's resistance
//! f32, f32 1
//! u32      a number below 32,768, different every time
//! ```
//!
//! It is found by that shape and by the damage it starts with, which must be
//! the claim's. The base and the factors multiply to the claimed damage, to
//! the last whole number, for 1,067 of the 1,170 calculations in six
//! captures; the others are effects with a rule of their own (reactions,
//! Zankou's ultimate, Break damage), whose damage is a fixed multiple of the
//! product or has nothing to do with it.
//! Only the critical factor is kept: it is what was checked against the
//! game's screen.
//!
//! # Layout of an answer
//!
//! ```text
//! 1 bit    always 1
//! u32      request number, the same as in the client's report
//! u32      0
//! unit     the attacker
//! u16      count of hits, then for each:
//!   unit   the target
//!   f32    the target's health after the hit (1 when the hit defeats it)
//!   u32    0
//!   u32    state: 0 alive, 1 defeated by this hit, 2 removed
//!   u32    0
//!   u32    a flag, 0 or 1, meaning unknown
//!   u16    count of changes
//!   u16    0
//!   then for each change: i32 key, u8 0, i32 value
//! u16      0
//! u16      count of effects, then for each: unit, f32 amount
//! f64      the server's clock, in seconds
//! 4 bits   flags, then a name: the character an assist belongs to, or none
//! ```
//!
//! A unit is 3 bits of kind followed by a name (kind 1: one of the player's
//! characters, by its id in the game data), by four `u32` and three `i32`
//! (kind 0: a monster or an object) or by four `u32` and four `i32` (kind
//! 2: something that belongs to a kind 0 unit and has health of its own).
//!
//! Numbers are written lowest bit first, with no padding between fields.

use serde::Serialize;

use crate::abilities::blocks_past_exports;
use crate::bits::{BitReader, BitWriter};
use crate::unreal::{calls, Message, Sender};

/// A type name in the arguments of every hit report.
pub const HIT_REPORT_TYPE: &str = "FCharacterForNet";
/// Key of the change to a target's health in an answer. Its value is the
/// number the game shows, negative for damage.
pub const HEALTH_KEY: i32 = 1030;

/// Where the request number sits in a report's arguments.
const REPORT_REQUEST_BIT: usize = 145;
/// Where the type name sits in a report's arguments.
const REPORT_TYPE_BIT: usize = 218;
/// No report is shorter than this many bits.
const REPORT_MIN_BITS: usize = 1024;
/// Key of the three numbers a report gives for each hit.
const CLAIM_KEY: i32 = 1036;
/// One keyed number: `i32` key, `u8`, 32 bits of value.
const KEYED_BITS: usize = 72;
/// The shortest answer: no hit and no effect.
const ANSWER_MIN_BITS: usize = 298;
const MAX_HITS: usize = 64;
const MAX_CHANGES: usize = 16;
const MAX_EFFECTS: usize = 16;
/// Counts of calls tried for the class that carries hits, most likely
/// first. The real count is not sent; it is between 230 and 256, since both
/// calls are numbered with 8 bits.
const CALL_LIMITS: [u32; 27] = [
    256, 255, 254, 253, 252, 251, 250, 249, 248, 247, 246, 245, 244, 243, 242, 241, 240, 239, 238,
    237, 236, 235, 234, 233, 232, 231, 230,
];

/// Who hit or was hit.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Unit {
    /// One of the player's characters, by its id in the game data (`1036`).
    Character { id: String },
    /// Anything else, monsters so far. `id` is shared by the monsters of one
    /// encounter and is the same in every session; `group` and `member` tell
    /// them apart.
    Entity {
        id: [u32; 4],
        group: i32,
        member: i32,
        extra: i32,
    },
    /// Something that belongs to an entity and has health of its own: the
    /// entity's four numbers, and one more. Seen with one boss, the
    /// Nestbound Bird: the level 70 cage of red threads it wraps itself in,
    /// which takes hits on its own health bar while the boss takes none.
    /// `part` was 0 in the first fight of a session and 1 in the second.
    Part {
        id: [u32; 4],
        group: i32,
        member: i32,
        extra: i32,
        part: i32,
    },
}

/// One attribute change a hit caused on its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Change {
    pub key: i32,
    pub value: i32,
}

/// What one hit did to one target, as the server decided it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitRecord {
    pub target: Unit,
    /// The target's health after the hit. The game sends 1, not 0, with the
    /// hit that defeats it.
    pub health_left: f32,
    /// 0 alive, 1 defeated by this hit, 2 removed (sent without changes,
    /// with the target as its own attacker, right after a defeat).
    pub state: u32,
    /// 0 or 1; meaning unknown. Not whether the hit was critical: it is 1
    /// for nearly all hits, critical or not.
    pub flag: u32,
    pub changes: Vec<Change>,
}

impl HitRecord {
    /// The change to the target's health: the number the game shows,
    /// negative for damage. `None` for a record without changes.
    pub fn health_change(&self) -> Option<i32> {
        self.changes
            .iter()
            .find(|change| change.key == HEALTH_KEY)
            .map(|change| change.value)
    }

    pub fn defeated(&self) -> bool {
        self.state == 1
    }
}

/// Something an answer lists beside its hits. Seen with an answer that has
/// no hit, naming the attacker itself; what the amount measures is unknown.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Effect {
    pub unit: Unit,
    pub amount: f32,
}

/// The server's answer to a hit report.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitAnswer {
    /// The request number of the report this answers.
    pub request: u32,
    pub attacker: Unit,
    pub hits: Vec<HitRecord>,
    pub effects: Vec<Effect>,
    /// The server's clock when it answered, in seconds.
    pub server_seconds: f64,
    /// Four bits before the trailing name; non-zero only when it is set.
    pub tail_flags: u8,
    /// A character id some answers end with; what it marks is unknown.
    pub tail_name: Option<String>,
}

/// The three numbers a report gives for one hit, in the order of the
/// answer's hits.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    /// The damage the client worked out. The server usually applies exactly
    /// this. It applies a lingering effect once per stack, and works with
    /// buffs the client has not heard of yet.
    pub damage: f32,
    /// The target's health before the hit, as the client saw it. It lags
    /// while earlier hits are still unanswered, so the server's health is
    /// the one to follow.
    pub health_before: f32,
    pub max_health: f32,
    /// The factor for critical hits in the client's calculation: 1 for a hit
    /// that was not critical. `None` when the report has no calculation for
    /// the hit. The game rolls it for Break damage too, whose damage does
    /// not depend on it.
    pub critical_factor: Option<f32>,
    /// The element of the damage, by the game's number, from the same
    /// calculation. It is the element this hit really had: some effects take
    /// theirs from what set them off.
    pub element: Option<u32>,
}

/// The parts of a client's hit report that are decoded: its request number,
/// per hit the [`Claim`], and the effects that dealt the hits. Positions
/// are in the report too and are not read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HitReport {
    pub request: u32,
    pub claims: Vec<Claim>,
    /// The gameplay effect of each hit one of the player's characters
    /// dealt, by its number in the game data, in the order of the hits.
    /// Empty for a report of a monster's hit.
    pub effects: Vec<u32>,
}

impl HitReport {
    /// The effect that dealt the hit at `index`. A report that names one
    /// effect names it for all its hits.
    pub fn effect_of(&self, index: usize) -> Option<u32> {
        if self.effects.len() == self.claims.len() {
            self.effects.get(index).copied()
        } else {
            self.effects.first().copied()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HitMessage {
    Report(HitReport),
    Answer(HitAnswer),
}

/// The hit reports (from the client) or answers (from the server) a whole
/// message carries.
pub fn read(message: &Message) -> Vec<HitMessage> {
    let min_bits = match message.sender {
        Sender::Client => REPORT_MIN_BITS,
        Sender::Server => ANSWER_MIN_BITS,
    };
    if message.bit_len < min_bits {
        return Vec::new();
    }
    let mut found = Vec::new();
    for block in blocks_past_exports(message).unwrap_or_default() {
        if block.part.is_some() || block.has_properties || block.bits < min_bits {
            continue;
        }
        // A wrong count of calls either fails to divide the block or yields
        // calls that do not parse, so the first count that gives a hit
        // message is the right one.
        for limit in CALL_LIMITS {
            let Some(split) = calls(message, &block, limit) else {
                continue;
            };
            let parsed: Vec<HitMessage> =
                split
                    .iter()
                    .filter(|call| call.bits >= min_bits)
                    .filter_map(|call| match message.sender {
                        Sender::Client => parse_report(&message.data, call.start, call.bits)
                            .map(HitMessage::Report),
                        Sender::Server => parse_answer(&message.data, call.start, call.bits)
                            .map(HitMessage::Answer),
                    })
                    .collect();
            if !parsed.is_empty() {
                found.extend(parsed);
                break;
            }
        }
    }
    found
}

/// Read a server's hit answer from the `bits` bits of `data` that start at
/// bit `start`. `None` unless the layout fits those bits exactly.
pub fn parse_answer(data: &[u8], start: usize, bits: usize) -> Option<HitAnswer> {
    let mut reader = Reader::new(data, start, bits)?;
    if !reader.bit()? {
        return None;
    }
    let request = reader.u32()?;
    reader.zero(32)?;
    let attacker = reader.unit()?;

    let count = usize::from(reader.u16()?);
    if count > MAX_HITS {
        return None;
    }
    let mut hits = Vec::with_capacity(count);
    for _ in 0..count {
        let target = reader.unit()?;
        let health_left = reader.f32()?;
        reader.zero(32)?;
        let state = reader.u32()?;
        reader.zero(32)?;
        let flag = reader.u32()?;
        let change_count = usize::from(reader.u16()?);
        reader.zero(16)?;
        if change_count > MAX_CHANGES {
            return None;
        }
        let mut changes = Vec::with_capacity(change_count);
        for _ in 0..change_count {
            let key = reader.i32()?;
            reader.zero(8)?;
            changes.push(Change {
                key,
                value: reader.i32()?,
            });
        }
        hits.push(HitRecord {
            target,
            health_left,
            state,
            flag,
            changes,
        });
    }

    reader.zero(16)?;
    let effect_count = usize::from(reader.u16()?);
    if effect_count > MAX_EFFECTS {
        return None;
    }
    let mut effects = Vec::with_capacity(effect_count);
    for _ in 0..effect_count {
        effects.push(Effect {
            unit: reader.unit()?,
            amount: reader.f32()?,
        });
    }
    let server_seconds = reader.f64()?;
    let tail_flags = reader.take(4)? as u8;
    let tail_name = match reader.name()? {
        Name::Text(text) => Some(text),
        Name::Builtin => None,
    };
    (reader.done() && server_seconds.is_finite() && server_seconds >= 0.0).then_some(HitAnswer {
        request,
        attacker,
        hits,
        effects,
        server_seconds,
        tail_flags,
        tail_name,
    })
}

/// Read what is decoded of a client's hit report from the `bits` bits of
/// `data` that start at bit `start`. `None` when those bits are not a report.
pub fn parse_report(data: &[u8], start: usize, bits: usize) -> Option<HitReport> {
    if bits < REPORT_MIN_BITS {
        return None;
    }
    let mut reader = Reader::new(data, start, bits)?;
    reader.skip(REPORT_TYPE_BIT)?;
    if reader.fstring()? != HIT_REPORT_TYPE {
        return None;
    }
    let mut reader = Reader::new(data, start, bits)?;
    reader.skip(REPORT_REQUEST_BIT)?;
    let request = reader.u32()?;

    // Each hit has three keyed numbers in a row. Where the second and later
    // hits start depends on parts that are not decoded, so they are found by
    // their shape: 120 fixed bits out of 216.
    let end = start + bits;
    let keyed = |at: usize| -> Option<f32> {
        let mut reader = Reader::new(data, at, KEYED_BITS)?;
        (reader.i32()? == CLAIM_KEY && reader.take(8)? == 0)
            .then(|| reader.f32())
            .flatten()
    };
    let mut claims: Vec<Claim> = Vec::new();
    // Where the rest of each hit starts, past its three numbers.
    let mut starts = Vec::new();
    let mut at = start + REPORT_TYPE_BIT;
    while at + 3 * KEYED_BITS <= end {
        match (
            keyed(at),
            keyed(at + KEYED_BITS),
            keyed(at + 2 * KEYED_BITS),
        ) {
            (Some(damage), Some(health_before), Some(max_health)) => {
                claims.push(Claim {
                    damage,
                    health_before,
                    max_health,
                    critical_factor: None,
                    element: None,
                });
                at += 3 * KEYED_BITS;
                starts.push(at);
            }
            _ => at += 1,
        }
    }
    for (index, claim) in claims.iter_mut().enumerate() {
        // A hit's calculation comes before the next hit.
        let until = starts.get(index + 1).copied().unwrap_or(end);
        let found = (starts[index]..until)
            .find_map(|at| calculation_at(data, at, until, claim.damage.to_bits()));
        claim.critical_factor = found.map(|calculation| calculation.critical_factor);
        claim.element = found.map(|calculation| calculation.element);
    }
    let effects = report_effects(data, start + REPORT_TYPE_BIT, end);
    Some(HitReport {
        request,
        claims,
        effects,
    })
}

/// The factors of a calculation: critical, bonus, defence, resistance and
/// two more.
const CALCULATION_FACTORS: usize = 6;
/// No factor of a calculation was above 6 in the captures read.
const MAX_FACTOR: f32 = 1000.0;
/// Elements are numbered below this; 0 to 8 were seen.
const MAX_ELEMENT: u32 = 16;
/// The number that ends a calculation is below this.
const MAX_ROLL: u32 = 1 << 15;

/// What is kept of a calculation.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Calculation {
    element: u32,
    critical_factor: f32,
}

/// The calculation at bit `at`, when one that gives `damage` (as bits of an
/// `f32`) is there and ends by bit `end`.
fn calculation_at(data: &[u8], at: usize, end: usize, damage: u32) -> Option<Calculation> {
    let mut reader = Reader::new(data, at, end.checked_sub(at)?)?;
    if reader.u32()? != damage {
        return None;
    }
    let element = reader.u32()?;
    if element >= MAX_ELEMENT {
        return None;
    }
    let base = reader.f32()?;
    if !(base.is_finite() && base >= 0.0) || reader.u32()? != 0 {
        return None;
    }
    let mut factors = [0.0f32; CALCULATION_FACTORS];
    for factor in &mut factors {
        *factor = reader.f32()?;
        if !(*factor > 0.0 && *factor < MAX_FACTOR) {
            return None;
        }
    }
    (reader.u32()? < MAX_ROLL).then_some(Calculation {
        element,
        critical_factor: factors[0],
    })
}

/// The largest effect number taken for one; the game's table ends below
/// 10,000.
const MAX_EFFECT_NUMBER: u32 = 1_000_000;
/// What precedes the count of the list after an effect, in its long form.
const EFFECT_LIST_MARK: u64 = 11;
const MAX_EFFECT_LIST: u64 = 64;

/// How many bits a unit that names a character takes at bit `at`, when
/// one is there: kind 1, a name as a string of digits, the number 0.
fn character_unit_bits(data: &[u8], at: usize) -> Option<usize> {
    let mut reader = BitReader::at(data, at);
    if reader.read_bits(4)? != 1 {
        return None;
    }
    let length = reader.read_i32()?;
    if !(2..=12).contains(&length) {
        return None;
    }
    for _ in 1..length {
        if !reader.read_u8()?.is_ascii_digit() {
            return None;
        }
    }
    (reader.read_u8()? == 0 && reader.read_i32()? == 0).then(|| reader.bit_position() - at)
}

/// How many bits the unit at bit `at` takes.
fn unit_bits(data: &[u8], at: usize) -> Option<usize> {
    match BitReader::at(data, at).read_bits(3)? {
        0 => Some(3 + 7 * 32),
        1 => character_unit_bits(data, at),
        2 => Some(3 + 8 * 32),
        _ => None,
    }
}

/// The effect named after an attacker and a target that start at bit
/// `at`, and the bit after it.
fn effect_at(data: &[u8], at: usize, end: usize) -> Option<(u32, usize)> {
    let attacker = character_unit_bits(data, at)?;
    let target = unit_bits(data, at + attacker)?;
    let mut reader = BitReader::at(data, at + attacker + target);
    let flags = reader.read_bits(4)?;
    if flags & 0b0010 != 0 {
        reader.read_bits(16)?;
    }
    let number = reader.read_u32()?;
    let listed = if flags & 0b1000 != 0 {
        if reader.read_bits(16)? != EFFECT_LIST_MARK {
            return None;
        }
        reader.read_bits(16)?
    } else {
        reader.read_bits(32)?
    };
    let after = reader.bit_position();
    (after <= end && (1..=MAX_EFFECT_NUMBER).contains(&number) && listed < MAX_EFFECT_LIST)
        .then_some((number, after))
}

/// Every effect named between bits `from` and `end`, in order.
fn report_effects(data: &[u8], from: usize, end: usize) -> Vec<u32> {
    let mut effects = Vec::new();
    let mut at = from;
    while at < end {
        match effect_at(data, at, end) {
            Some((number, after)) => {
                effects.push(number);
                at = after;
            }
            None => at += 1,
        }
    }
    effects
}

pub(crate) enum Name {
    /// One of the engine's built-in names; "none" in every answer so far.
    Builtin,
    Text(String),
}

/// Reads fields from a bounded run of bits.
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    bits: BitReader<'a>,
    end: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8], start: usize, bits: usize) -> Option<Self> {
        let end = start.checked_add(bits)?;
        (end <= data.len() * 8).then(|| Self {
            data,
            bits: BitReader::at(data, start),
            end,
        })
    }

    pub(crate) fn done(&self) -> bool {
        self.bits.bit_position() == self.end
    }

    pub(crate) fn take(&mut self, count: u8) -> Option<u64> {
        if self.bits.bit_position() + usize::from(count) > self.end {
            return None;
        }
        self.bits.read_bits(count)
    }

    pub(crate) fn skip(&mut self, count: usize) -> Option<()> {
        let position = self.bits.bit_position() + count;
        (position <= self.end).then(|| self.bits = BitReader::at(self.data, position))
    }

    /// Read `count` bits that every answer seen so far leaves at zero; a set
    /// bit means a layout this decoder does not know.
    pub(crate) fn zero(&mut self, count: u8) -> Option<()> {
        (self.take(count)? == 0).then_some(())
    }

    pub(crate) fn bit(&mut self) -> Option<bool> {
        self.take(1).map(|bit| bit == 1)
    }

    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.take(16).map(|value| value as u16)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.take(32).map(|value| value as u32)
    }

    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|value| value as i32)
    }

    pub(crate) fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }

    fn f64(&mut self) -> Option<f64> {
        self.take(64).map(f64::from_bits)
    }

    /// A length-prefixed string that must end inside the bounds.
    fn fstring(&mut self) -> Option<String> {
        let text = self.bits.read_fstring()?;
        (self.bits.bit_position() <= self.end).then_some(text)
    }

    /// A number in 7-bit groups, each preceded by a bit that says whether
    /// another group follows.
    fn packed(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for group in 0..5 {
            let byte = self.take(8)? as u32;
            value |= (byte >> 1).checked_shl(7 * group)?;
            if byte & 1 == 0 {
                return Some(value);
            }
        }
        None
    }

    /// A name: one bit, then a built-in name's number, or a string and the
    /// name's instance number.
    pub(crate) fn name(&mut self) -> Option<Name> {
        if self.bit()? {
            return self.packed().map(|_| Name::Builtin);
        }
        let text = self.fstring()?;
        self.i32()?;
        Some(Name::Text(text))
    }

    pub(crate) fn unit(&mut self) -> Option<Unit> {
        match self.take(3)? {
            1 => match self.name()? {
                Name::Text(id) => Some(Unit::Character { id }),
                Name::Builtin => None,
            },
            0 => Some(Unit::Entity {
                id: [self.u32()?, self.u32()?, self.u32()?, self.u32()?],
                group: self.i32()?,
                member: self.i32()?,
                extra: self.i32()?,
            }),
            2 => Some(Unit::Part {
                id: [self.u32()?, self.u32()?, self.u32()?, self.u32()?],
                group: self.i32()?,
                member: self.i32()?,
                extra: self.i32()?,
                part: self.i32()?,
            }),
            _ => None,
        }
    }
}

fn write_zeros(writer: &mut BitWriter, count: usize) {
    for _ in 0..count {
        writer.write_bit(false);
    }
}

pub(crate) fn write_name(writer: &mut BitWriter, text: Option<&str>) {
    match text {
        Some(text) => {
            writer.write_bit(false);
            writer.write_fstring(text);
            writer.write_i32(0);
        }
        None => {
            writer.write_bit(true);
            writer.write_bits(0, 8);
        }
    }
}

pub(crate) fn write_unit(writer: &mut BitWriter, unit: &Unit) {
    match unit {
        Unit::Character { id } => {
            writer.write_bits(1, 3);
            write_name(writer, Some(id));
        }
        Unit::Entity {
            id,
            group,
            member,
            extra,
        } => {
            writer.write_bits(0, 3);
            for word in id {
                writer.write_u32(*word);
            }
            for number in [group, member, extra] {
                writer.write_i32(*number);
            }
        }
        Unit::Part {
            id,
            group,
            member,
            extra,
            part,
        } => {
            writer.write_bits(2, 3);
            for word in id {
                writer.write_u32(*word);
            }
            for number in [group, member, extra, part] {
                writer.write_i32(*number);
            }
        }
    }
}

/// The arguments of a hit answer, as the game writes them. For tests and
/// sample data.
pub fn synth_answer(answer: &HitAnswer) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_bit(true);
    writer.write_u32(answer.request);
    writer.write_u32(0);
    write_unit(&mut writer, &answer.attacker);
    writer.write_bits(answer.hits.len() as u64, 16);
    for hit in &answer.hits {
        write_unit(&mut writer, &hit.target);
        writer.write_u32(hit.health_left.to_bits());
        writer.write_u32(0);
        writer.write_u32(hit.state);
        writer.write_u32(0);
        writer.write_u32(hit.flag);
        writer.write_bits(hit.changes.len() as u64, 16);
        writer.write_bits(0, 16);
        for change in &hit.changes {
            writer.write_i32(change.key);
            writer.write_bits(0, 8);
            writer.write_i32(change.value);
        }
    }
    writer.write_bits(0, 16);
    writer.write_bits(answer.effects.len() as u64, 16);
    for effect in &answer.effects {
        write_unit(&mut writer, &effect.unit);
        writer.write_u32(effect.amount.to_bits());
    }
    writer.write_bits(answer.server_seconds.to_bits(), 64);
    writer.write_bits(u64::from(answer.tail_flags), 4);
    write_name(&mut writer, answer.tail_name.as_deref());
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

/// The arguments of a hit report with the decoded parts in their places and
/// filler elsewhere. For tests and sample data.
pub fn synth_report(report: &HitReport) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_bit(true);
    write_zeros(&mut writer, REPORT_REQUEST_BIT - 1);
    writer.write_u32(report.request);
    write_zeros(&mut writer, REPORT_TYPE_BIT - REPORT_REQUEST_BIT - 32);
    writer.write_fstring(HIT_REPORT_TYPE);
    for &effect in &report.effects {
        // The attacker, a target that is a monster, then the effect in its
        // long form with a list of one.
        writer.write_bits(1, 4);
        writer.write_fstring("1036");
        writer.write_i32(0);
        writer.write_bits(0, 3);
        write_zeros(&mut writer, 7 * 32);
        writer.write_bits(0b1100, 4);
        writer.write_u32(effect);
        writer.write_bits(EFFECT_LIST_MARK, 16);
        writer.write_bits(1, 16);
    }
    for claim in &report.claims {
        // Filler of a length that is not a whole number of bytes, as in the game.
        for _ in 0..13 {
            writer.write_bits(0x2a5, 61);
        }
        for value in [claim.damage, claim.health_before, claim.max_health] {
            writer.write_i32(CLAIM_KEY);
            writer.write_bits(0, 8);
            writer.write_u32(value.to_bits());
        }
        if let Some(critical) = claim.critical_factor {
            writer.write_bits(0x15, 5);
            writer.write_u32(claim.damage.to_bits());
            writer.write_u32(claim.element.unwrap_or(3));
            writer.write_u32((claim.damage / critical).to_bits());
            writer.write_u32(0);
            for factor in [critical, 1.0, 1.0, 1.0, 1.0, 1.0] {
                writer.write_u32(factor.to_bits());
            }
            writer.write_u32(12_345);
        }
    }
    for _ in 0..12 {
        writer.write_bits(0x155, 64);
    }
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unreal::synth_call_block;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex
            .bytes()
            .filter(u8::is_ascii_hexdigit)
            .map(|digit| (digit as char).to_digit(16).unwrap() as u8)
            .collect();
        digits
            .chunks(2)
            .map(|pair| pair[0] << 4 | pair[1])
            .collect()
    }

    fn character(id: &str) -> Unit {
        Unit::Character { id: id.to_owned() }
    }

    const BOSS: Unit = Unit::Entity {
        id: [0xb401_555a, 0x410d_4ee0, 0x216b_5f97, 0xae3a_bd3e],
        group: 0,
        member: 0,
        extra: 0,
    };

    // The arguments of three answers the server sent in a recorded fight,
    // and of one from another session.
    const ONE_HIT: &str = "1705000000000000a2000000200666c606000000002000005a5501b4e04e0d41975f6b213ebd3aae0000000000000000\
        0000000080410649000000000000000000000000010000000300000006040000007df7ffff1f04000000000000001f04\
        0000000000000000000000b74e320c010b70411000";
    const REMOVAL: &str = "7905000000000000a05515400beed41074f9b516e2d3abe30a0000000000000000000000100000adaa005a70a786a0cb\
        afb5109f5e1d570000000000000000000000000000000000000000010000000000008000000000000000000000008034\
        12bcd78005b8200800";
    const EFFECT_ONLY: &str = "a707000000000000a20000002006e6c60600000000000000002000200a00000062606e6c000000000000605d8d3c9c4a\
        e81a17e0822000";

    #[test]
    fn a_recorded_hit_reads_as_the_number_the_game_showed() {
        let answer = parse_answer(&bytes(ONE_HIT), 0, 933).expect("an answer");
        assert_eq!(answer.request, 651);
        assert_eq!(answer.attacker, character("1036"));
        assert_eq!(answer.hits.len(), 1);
        let hit = &answer.hits[0];
        assert_eq!(hit.target, BOSS);
        // 2,179 is one of the numbers read off the video of that fight.
        assert_eq!(hit.health_change(), Some(-2179));
        assert_eq!(hit.health_left, 549_912.0);
        assert!(!hit.defeated());
        assert_eq!(hit.changes.len(), 3);
        assert!(answer.effects.is_empty());
        assert!((answer.server_seconds - 16_822_288.762).abs() < 0.001);
        assert_eq!((answer.tail_flags, answer.tail_name), (0, None));
    }

    #[test]
    fn a_removal_notice_has_the_target_as_its_own_attacker_and_no_changes() {
        let answer = parse_answer(&bytes(REMOVAL), 0, 836).expect("an answer");
        assert_eq!(answer.request, 700);
        assert_eq!(answer.attacker, BOSS);
        let [record] = &answer.hits[..] else {
            panic!("expected one record, got {:?}", answer.hits);
        };
        assert_eq!((&record.target, record.state), (&BOSS, 2));
        assert_eq!(record.health_change(), None);
    }

    #[test]
    fn an_answer_without_hits_can_list_an_effect() {
        let answer = parse_answer(&bytes(EFFECT_ONLY), 0, 438).expect("an answer");
        assert_eq!(answer.request, 979);
        assert!(answer.hits.is_empty());
        assert_eq!(
            answer.effects,
            vec![Effect {
                unit: character("1076"),
                amount: 22_360.0
            }]
        );
    }

    // From two fights with the Nestbound Bird in one session: hits on the
    // cage it wraps itself in, and what the server sent when the cage went.
    const CAGE_HIT: &str = "2502000000000000a20000002006e60607000000002000405666dc34fbd74d40ac8f67a9cccf18380000000000000000\
        0000000000000000c0d50d4800000000000000000000000001000000030000000604000000d2d0ffff1f040000000000\
        00001f040000000000000000000000015d2522c31370411000";
    const CAGE_DEFEATED: &str = "2b02000000000000a20000002006e60607000000002000405666dc34fbd74d40ac8f67a9cccf18380000000000000000\
        00000000000000000000803f000000000100000000000000010000000300000006040000004097fdff1f040000000000\
        00001f04000000000000000000000057d6f12cc31370411000";
    const CAGE_REMOVAL: &str = "2f020000000000006465c64db37fdd04c4fa7896cafc8c81030000000000000000000000000000001000202b336e9afd\
        eb2620d6c7b354e6670c1c00000000000000000000000000000000000000000000000001000000000000800000000000\
        00000000000000b1329a97e109b8200800";
    const CAGE_NOTHING: &str = "31020000000000006465c64db37fdd04c4fa7896cafc8c810300000000000000000000000000000000000000000090d7\
        50f3323c0117040100";
    const SECOND_CAGE_ENDS: &str = "1d030000000000006465c64db37fdd04c4fa7896cafc8c81030000000000000000000000100000001000202b336e9afd\
        eb2620d6c7b354e6670c1c000000000000000000000080000000000000c01f0000008000000000000000000000008001\
        0000000302000000090cfeff0f02000000000000800f020000000000000000000080f44c9f6cf109b8200800";

    fn cage(part: i32) -> Unit {
        Unit::Part {
            id: [0x34dc_6656, 0x404d_d7fb, 0xa967_8fac, 0x3818_cfcc],
            group: 0,
            member: 0,
            extra: 0,
            part,
        }
    }

    #[test]
    fn a_hit_on_a_part_of_a_monster_is_read_like_any_other() {
        let answer = parse_answer(&bytes(CAGE_HIT), 0, 965).expect("an answer");
        assert_eq!(answer.request, 274);
        assert_eq!(answer.attacker, character("1078"));
        let [hit] = &answer.hits[..] else {
            panic!("expected one hit, got {:?}", answer.hits);
        };
        assert_eq!(hit.target, cage(0));
        // 12,078 shows three times in one frame of that fight's video.
        assert_eq!(hit.health_change(), Some(-12_078));
        assert_eq!(hit.health_left, 145_239.0);
        assert!(!hit.defeated());

        let answer = parse_answer(&bytes(CAGE_DEFEATED), 0, 965).expect("an answer");
        let hit = &answer.hits[0];
        assert_eq!((&hit.target, hit.defeated()), (&cage(0), true));
        assert_eq!(hit.health_change(), Some(-157_888));
    }

    #[test]
    fn a_part_can_be_the_attacker_of_its_own_end() {
        let answer = parse_answer(&bytes(CAGE_REMOVAL), 0, 900).expect("an answer");
        assert_eq!(answer.attacker, cage(0));
        let [record] = &answer.hits[..] else {
            panic!("expected one record, got {:?}", answer.hits);
        };
        assert_eq!((&record.target, record.state), (&cage(0), 2));
        assert_eq!(record.health_change(), None);

        let answer = parse_answer(&bytes(CAGE_NOTHING), 0, 449).expect("an answer");
        assert_eq!(answer.attacker, cage(0));
        assert!(answer.hits.is_empty() && answer.effects.is_empty());

        // In the second fight the cage was still up when the fight ended,
        // with 127,991 health: it hit itself for twice that.
        let answer = parse_answer(&bytes(SECOND_CAGE_ENDS), 0, 1116).expect("an answer");
        assert_eq!(answer.attacker, cage(1));
        let record = &answer.hits[0];
        assert_eq!(record.target, cage(1));
        assert_eq!(record.health_change(), Some(-255_982));
    }

    #[test]
    fn an_answer_must_fit_its_bits_exactly() {
        let data = bytes(ONE_HIT);
        assert_eq!(parse_answer(&data, 0, 932), None);
        assert_eq!(parse_answer(&data, 0, 934), None);
        assert_eq!(parse_answer(&data, 1, 932), None);
        assert_eq!(parse_answer(&[0u8; 64], 0, 298), None);
    }

    fn sample_answer() -> HitAnswer {
        HitAnswer {
            request: 77,
            attacker: character("1078"),
            hits: vec![
                HitRecord {
                    target: Unit::Entity {
                        id: [1, 2, 3, 4],
                        group: 2,
                        member: 1,
                        extra: 0,
                    },
                    health_left: 1.0,
                    state: 1,
                    flag: 1,
                    changes: vec![
                        Change {
                            key: HEALTH_KEY,
                            value: -128_678,
                        },
                        Change {
                            key: 1055,
                            value: 22,
                        },
                    ],
                },
                HitRecord {
                    target: character("1036"),
                    health_left: 9000.5,
                    state: 0,
                    flag: 0,
                    changes: Vec::new(),
                },
            ],
            effects: vec![Effect {
                unit: character("1078"),
                amount: 12.5,
            }],
            server_seconds: 123.25,
            tail_flags: 6,
            tail_name: Some("1090".to_owned()),
        }
    }

    #[test]
    fn synthetic_answers_read_back() {
        let answer = sample_answer();
        let (data, bits) = synth_answer(&answer);
        assert_eq!(parse_answer(&data, 0, bits), Some(answer));
    }

    /// A recorded report from its attacker on: Zankou's held attack on
    /// the Nestbound Bird, then the effect and its list's count.
    const BRANCH_EFFECT: &str =
        "51000000100333630300000000002b336e9afdeb2620d6c7b354e6670c1c0000000000000000000000002ea4\
        0000580010000000b002";

    #[test]
    fn a_report_names_the_effect_that_dealt_each_hit() {
        // 5253 is `GE_Player_Zankou_Branch1_Damage` in the game data.
        assert_eq!(report_effects(&bytes(BRANCH_EFFECT), 0, 427), vec![5253]);
        // Cut short, it is not taken for one.
        assert!(report_effects(&bytes(BRANCH_EFFECT), 0, 400).is_empty());

        let claim = Claim {
            damage: 1.0,
            health_before: 2.0,
            max_health: 3.0,
            critical_factor: None,
            element: None,
        };
        let mut report = HitReport {
            request: 7,
            claims: vec![claim, claim],
            effects: vec![5253, 4184],
        };
        let (data, bits) = synth_report(&report);
        assert_eq!(parse_report(&data, 0, bits), Some(report.clone()));
        assert_eq!(report.effect_of(1), Some(4184));
        // One effect for several hits is the effect of each.
        report.effects.truncate(1);
        assert_eq!(report.effect_of(1), Some(5253));
        report.effects.clear();
        assert_eq!(report.effect_of(0), None);
    }

    // Calculations from recorded reports, each from 5 bits before it: two of
    // Blackbird's ultimate, one critical, and two ticks of an effect, for one
    // stack and for ten.
    const CRITICAL: &str =
        "0200b7cba8000000600de2b00800000040b81e0d68666600080000e0c7f528ec070000f0070000f0e7f60e\
        000000";
    const NOT_CRITICAL: &str =
        "020074aea8000000600de2b008000000000000f067666600080000e0c7f528ec070000f0070000f007\
        d30d000000";
    const TICK: &str = "020000486800000060e3255308000000000000f027ae47f9070000e0a79999e9070000f0070000f0271007000000";
    const TEN_TICKS: &str =
        "0200407e68000000405cef8708000000000000f027ae47f9070000e0a79999e9070000f0070000f0878a07\
        000000";

    #[test]
    fn a_recorded_calculation_says_whether_the_hit_was_critical() {
        // The game drew 14,190 with the burst of a critical hit, and 3,898
        // without.
        for (hex, damage, factor) in [
            (CRITICAL, 14_190.0f32, 3.64),
            (NOT_CRITICAL, 3898.0, 1.0),
            (TICK, 48.0, 1.0),
            (TEN_TICKS, 484.0, 1.0),
        ] {
            let data = bytes(hex);
            let read = |at, end, damage: f32| {
                calculation_at(&data, at, end, damage.to_bits()).map(|found| found.critical_factor)
            };
            let found = read(5, 357, damage).expect("a calculation");
            assert!((found - factor).abs() < 1e-5);
            // Not a bit off, not cut short, not for another damage.
            assert_eq!(read(4, 357, damage), None);
            assert_eq!(read(5, 356, damage), None);
            assert_eq!(read(5, 357, damage + 1.0), None);
        }
    }

    #[test]
    fn a_calculation_belongs_to_the_hit_it_follows() {
        let claim = |critical_factor| Claim {
            damage: 300.0,
            health_before: 900.0,
            max_health: 1000.0,
            critical_factor,
            element: critical_factor.map(|_| 5),
        };
        // Equal damage: only the place tells the calculations apart, and
        // the second hit's is not taken for the first's.
        let report = HitReport {
            request: 7,
            claims: vec![claim(None), claim(Some(3.0)), claim(Some(1.0))],
            effects: Vec::new(),
        };
        let (data, bits) = synth_report(&report);
        assert_eq!(parse_report(&data, 0, bits), Some(report));
    }

    #[test]
    fn a_report_gives_its_request_and_three_numbers_per_hit() {
        let report = HitReport {
            request: 651,
            effects: Vec::new(),
            claims: vec![
                Claim {
                    damage: 2179.0,
                    health_before: 552_091.0,
                    max_health: 564_229.0,
                    critical_factor: None,
                    element: None,
                },
                Claim {
                    damage: 49.0,
                    health_before: 30_755.0,
                    max_health: 34_240.0,
                    critical_factor: None,
                    element: None,
                },
            ],
        };
        let (data, bits) = synth_report(&report);
        assert_eq!(parse_report(&data, 0, bits), Some(report));
        // Without the type name in its place it is some other call.
        assert_eq!(parse_report(&data, 8, bits - 8), None);
    }

    fn message(sender: Sender, (data, bit_len): (Vec<u8>, usize)) -> Message {
        Message {
            sender,
            channel: 3,
            reliable: true,
            control: false,
            open: false,
            close: false,
            has_exports: false,
            has_must_map: false,
            data,
            bit_len,
        }
    }

    #[test]
    fn hits_are_found_among_the_calls_of_a_message() {
        let answer = sample_answer();
        let (arguments, bits) = synth_answer(&answer);
        // Another call first, then the answer, numbered as in the game.
        let block = synth_call_block(256, &[(17, &[0xff], 5), (150, &arguments, bits)]);
        assert_eq!(
            read(&message(Sender::Server, block.clone())),
            vec![HitMessage::Answer(answer)]
        );
        // The server puts the names a message needs in front of its calls;
        // the answer is read from behind them.
        let mut writer = BitWriter::new();
        writer.write_bit(false);
        writer.write_i32(0);
        for bit in 0..block.1 {
            writer.write_bit(block.0[bit / 8] >> (bit % 8) & 1 == 1);
        }
        let bits = writer.bit_len();
        let mut behind_names = message(Sender::Server, (writer.into_bytes(), bits));
        assert!(read(&behind_names).is_empty());
        behind_names.has_exports = true;
        assert_eq!(
            read(&behind_names),
            vec![HitMessage::Answer(sample_answer())]
        );
        // The same bits from the client are not an answer.
        assert!(read(&message(Sender::Client, block)).is_empty());

        let report = HitReport {
            request: 9,
            effects: Vec::new(),
            claims: vec![Claim {
                damage: 1.0,
                health_before: 2.0,
                max_health: 3.0,
                critical_factor: None,
                element: None,
            }],
        };
        let (arguments, bits) = synth_report(&report);
        let block = synth_call_block(256, &[(101, &arguments, bits)]);
        assert_eq!(
            read(&message(Sender::Client, block)),
            vec![HitMessage::Report(report)]
        );
    }
}
