//! The hits of a fight: who hit whom, for how much, and what was left.
//!
//! [`HitTracker`] is fed every UDP payload of the game channel, in order and
//! from both ends. It pairs each hit report of the client with the server's
//! answer (see [`nte_protocol::hits`]) and turns every target of an answer
//! into one [`Hit`]. The damage and the health left are the server's; the
//! target's maximum health and the damage the client worked out come from
//! the report, when the two list the same number of hits.
//!
//! # The skill behind a hit
//!
//! A hit does not say which skill caused it. What the client does send, on
//! each character's own channel, is every animation section the character
//! starts (see [`nte_protocol::skills`]). So a hit is given the section its
//! attacker started last before the client reported the hit, if that was
//! within [`MAX_SKILL_AGE_US`]. This is a link by time, not by cause: damage
//! from an effect that lingers is listed under whatever the character did
//! last.
//!
//! Which character a skill call is from is not sent either. Each call names
//! the part of a character it is for, by an id, and a part is given to a
//! character in one of two ways:
//!
//! - **By name.** The first time in a session the server mentions a
//!   character's blueprint or one of its animations, it sends the asset's
//!   path on that character's channel
//!   ([`nte_protocol::skills::named_characters`]). This is certain, but a
//!   capture that starts mid-session can lack it.
//! - **By its hits.** Otherwise each hit reported within [`VOTE_WINDOW_US`]
//!   of a skill call votes that the call's part is the attacker's, and the
//!   part goes to the character with most votes. Hits of a character that is
//!   known by name on another part at that time do not vote. With several
//!   characters' effects landing at once this can be wrong.
//!
//! A character has a new part whenever the game makes it anew, so it can own
//! several over a session.
//!
//! # The Break bar
//!
//! What a hit took from its target's Break bar can arrive after the hit
//! (see [`crate::BreakBar`]). [`HitTracker::offer`] returns a hit as soon as
//! it is known; one whose Break followed comes again, complete, from
//! [`HitTracker::take_break_hits`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use nte_protocol::abilities;
use nte_protocol::attributes;
use nte_protocol::hits::{read, HitMessage, HitReport};
use nte_protocol::instance::{self, GameplayUpdate};
use nte_protocol::monsters;
use nte_protocol::skills::{self, Naming};
use nte_protocol::unreal::{parse_packet, Assembler, Message, Sender};
use serde::Serialize;

pub use nte_protocol::hits::Unit;

use crate::break_bar::{BreakBar, BreakBars};
use crate::buffs::{BuffEvent, BuffTracker};
use crate::calls::{busiest_flow, find_server, read_udp, Captured};
use crate::engine::EngineError;
use crate::monsters::MonsterNames;

/// Reports kept while waiting for their answer. The server answers within a
/// fraction of a second; a report this far back was never answered.
const MAX_PENDING: usize = 256;
/// A hit is linked to the last section its attacker started, up to this
/// long before the hit was reported.
pub const MAX_SKILL_AGE_US: i64 = 15_000_000;
/// A hit reported this soon after a skill call counts as evidence that the
/// call's part belongs to the attacker.
pub const VOTE_WINDOW_US: i64 = 1_500_000;
/// Skill calls kept per part while a session lasts.
const MAX_USES: usize = 8192;
/// Abilities kept by handle before the ones no skill call used are dropped.
const MAX_ABILITIES: usize = 4096;
/// An animation's path names the part whose skill calls run from this long
/// after the path to this long before it.
const NAME_LEAD_US: i64 = 1_000_000;
const NAME_LAG_US: i64 = 5_000_000;

/// One part of a character that skill calls were sent for.
#[derive(Default)]
struct Part {
    channel: u32,
    /// Its skill calls, oldest first.
    uses: Vec<SkillRef>,
    /// Hits reported right after one of its skill calls: when, and by whom.
    close_hits: Vec<(i64, String)>,
}

impl Part {
    /// When its first and last skill calls were sent.
    fn span(&self) -> Option<(i64, i64)> {
        Some((self.uses.first()?.at_us, self.uses.last()?.at_us))
    }

    /// The last skill call at or before `at_us`.
    fn latest(&self, at_us: i64) -> Option<&SkillRef> {
        let after = self.uses.partition_point(|skill| skill.at_us <= at_us);
        after.checked_sub(1).map(|index| &self.uses[index])
    }
}

/// A character the server named on a channel.
struct Named {
    at_us: i64,
    character: String,
    naming: Naming,
}

/// Who a part belongs to, and how that is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub character: String,
    /// `None` when the server named the character; otherwise how many hits
    /// say so.
    pub hits: Option<u32>,
}

/// The entry with the highest count, unless another has as many.
fn clear_winner<'a>(tally: &HashMap<&'a str, u32>) -> Option<(&'a str, u32)> {
    let (&winner, &count) = tally.iter().max_by_key(|&(_, count)| *count)?;
    tally
        .iter()
        .all(|(&other, &votes)| other == winner || votes < count)
        .then_some((winner, count))
}

/// The animation section a character started before a hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRef {
    /// The game's name for the section: `Melee1`, `Skill2`, `PowerSkill1`.
    /// `None` when the animation was started without naming one.
    pub section: Option<String>,
    /// The ability, by a number that only means something within a session.
    pub ability_id: u32,
    /// The ability, as the game's files name it (`GA_Nitsa_UltraSkill`):
    /// known when the capture holds the server giving the character the
    /// ability, which for most is the login.
    pub ability: Option<String>,
    /// When the client told the server.
    pub at_us: i64,
}

/// An ability's name without what every such name has: `UltraSkill` for
/// `GA_Nitsa_UltraSkill`.
fn short_ability(ability: &str) -> &str {
    let rest = ability.strip_prefix("GA_").unwrap_or(ability);
    rest.split_once('_').map_or(rest, |(_, rest)| rest)
}

/// What to call a skill call: its section; for an animation with one
/// section only, or none named, the ability; without either, the ability's
/// number.
pub fn skill_label(section: Option<&str>, ability: Option<&str>, ability_id: u32) -> String {
    match (section, ability) {
        (Some(section), _) if section != skills::DEFAULT_SECTION => section.to_owned(),
        (_, Some(ability)) => short_ability(ability).to_owned(),
        (Some(section), None) => section.to_owned(),
        (None, None) => format!("ability {ability_id}"),
    }
}

impl SkillRef {
    /// See [`skill_label`].
    pub fn label(&self) -> String {
        skill_label(
            self.section.as_deref(),
            self.ability.as_deref(),
            self.ability_id,
        )
    }
}

/// One hit on one target, as the server applied it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    /// When the server's answer was captured.
    pub at_us: i64,
    /// The request number the client and the server used for this exchange.
    pub request: u32,
    /// Who the damage counts for: the attacker the game reported, or for
    /// an effect of another character's kit, that character.
    pub attacker: Unit,
    /// The attacker the game reported, when the hit counts for another.
    pub reported_by: Option<Unit>,
    pub target: Unit,
    /// Health taken from the target: the number the game shows. Negative
    /// when the target gained health.
    pub damage: i64,
    /// The target's health afterwards; 0 when this hit defeated it.
    pub health_left: f32,
    pub defeated: bool,
    /// The hit was critical, by the client's calculation. `None` when the
    /// report has none for the hit, as for most hits that are not an
    /// attack's. Break damage is never critical.
    pub critical: Option<bool>,
    /// The element of the damage, by the game's number, from the same
    /// calculation.
    pub element: Option<u32>,
    /// What the hit took from the target's Break bar. `None` when the bar
    /// did not go down after it.
    pub break_bar: Option<BreakBar>,
    /// The damage the client worked out before the server applied its own.
    pub claimed: Option<f32>,
    pub max_health: Option<f32>,
    /// The values of the answer's other changes, whose meaning is unknown.
    pub other_changes: Vec<i32>,
    /// The server's clock, in seconds.
    pub server_seconds: f64,
    /// When the client's report was captured.
    pub reported_at_us: Option<i64>,
    /// The monster the attacker or the target is, when something names it
    /// (see [`crate::monsters`]).
    pub attacker_name: Option<String>,
    pub target_name: Option<String>,
    /// The gameplay effect that dealt the hit, by its number in the game
    /// data: read from the report, for hits by the player's characters.
    /// [`crate::effects`] names it.
    pub effect: Option<u32>,
    /// What the attacker started last before the report. See the module
    /// documentation for how far this can be trusted.
    pub skill: Option<SkillRef>,
}

/// Who a hit counts for, and who the game reported when that is another.
///
/// The game reports what a character off the field does (Blackbird's
/// "Forsaken Bird: Coordinated Attack") under the character on the field.
/// The effect says whose kit it is, and the hit counts for that character.
fn credited(attacker: &Unit, effect: Option<u32>) -> (Unit, Option<Unit>) {
    let owner = match attacker {
        Unit::Character { id } => effect.and_then(|number| crate::effects::owner(number, id)),
        _ => None,
    };
    match owner {
        Some(owner) => (
            Unit::Character {
                id: owner.to_owned(),
            },
            Some(attacker.clone()),
        ),
        None => (attacker.clone(), None),
    }
}

impl Hit {
    /// What dealt the hit, in a few words: what the game calls the effect
    /// the report names, else the section the attacker started last.
    pub fn dealt_by(&self) -> Option<String> {
        self.effect
            .map(crate::effects::label)
            .or_else(|| self.skill.as_ref().map(SkillRef::label))
    }

    /// The target hit itself. The game does this, for the target's whole
    /// health, to remove what is left of an encounter; it is not damage
    /// anybody dealt.
    pub fn by_itself(&self) -> bool {
        self.attacker == self.target
    }

    /// The same hit, or another of the same answer on the same target: an
    /// answer can have several, of which the last is meant.
    fn is_same(&self, other: &Hit) -> bool {
        (self.at_us, self.request) == (other.at_us, other.request) && self.target == other.target
    }
}

/// What a [`HitTracker`] has seen, beside the hits themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitCounts {
    pub reports: u32,
    pub answers: u32,
    /// Answers whose report was not captured.
    pub answers_without_report: u32,
    /// Answers that list a different number of hits than their report, so
    /// the report's numbers could not be matched to targets.
    pub count_mismatches: u32,
    /// Records without changes: notices that a target was removed.
    pub removals: u32,
    /// Skill calls seen, on any character's channel.
    pub skill_uses: u32,
    /// Times a Break bar went down with no hit just before.
    pub breaks_without_hit: u32,
}

/// Follows one game session's hits. See the module documentation.
#[derive(Default)]
pub struct HitTracker {
    assembler: Assembler,
    pending: HashMap<u32, (HitReport, i64)>,
    order: VecDeque<u32>,
    counts: HitCounts,
    /// The parts of characters that skill calls were sent for, by id.
    parts: HashMap<u32, Part>,
    /// The characters the server named, per channel, oldest first.
    names: HashMap<u32, Vec<Named>>,
    /// Skill calls read since they were last taken, with their part.
    fresh: Vec<(u32, SkillRef)>,
    /// Ability classes the server named, by the id it gave their default
    /// object, and the channels it named them on.
    ability_objects: HashMap<u32, String>,
    ability_channels: HashSet<u32>,
    /// The ability class of each handle the server listed.
    abilities: HashMap<u32, String>,
    /// Handles skill calls have used.
    called: HashSet<u32>,
    /// What names the monsters around.
    monsters: MonsterNames,
    break_bars: BreakBars,
    /// Hits whose Break became known after they were returned.
    break_hits: Vec<Hit>,
    /// The buffs on each character's parts.
    buffs: BuffTracker,
}

impl HitTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn counts(&self) -> HitCounts {
        self.counts
    }

    /// The skill calls read since the last time this was asked, each with
    /// the part of a character it was for, oldest first. For a live view;
    /// [`HitTracker::owners`] says whose each part is.
    pub fn take_skill_uses(&mut self) -> Vec<(u32, SkillRef)> {
        std::mem::take(&mut self.fresh)
    }

    /// The hits [`HitTracker::offer`] returned earlier whose
    /// [`Hit::break_bar`] has become known since the last time this was
    /// asked, oldest first.
    /// What happened to buffs since the last time this was asked, oldest
    /// first. For a live view; [`HitTracker::owners`] says whose each part is.
    pub fn take_buff_events(&mut self) -> Vec<BuffEvent> {
        self.buffs.take_events()
    }

    /// How many changes of buff lists were read, and how many items of
    /// them could not be.
    pub fn buff_counts(&self) -> (u32, u32) {
        (self.buffs.changes, self.buffs.unread)
    }

    pub fn take_break_hits(&mut self) -> Vec<Hit> {
        std::mem::take(&mut self.break_hits)
    }

    /// [`HitTracker::take_break_hits`] for who keeps all hits, oldest first:
    /// completes them in place. To be called after each packet offered.
    pub(crate) fn complete_breaks(&mut self, hits: &mut [Hit]) {
        for done in self.take_break_hits() {
            if let Some(hit) = hits.iter_mut().rfind(|hit| done.is_same(hit)) {
                hit.break_bar = done.break_bar;
            }
        }
    }

    /// Give new values of Break bars to the hits they belong to: to those in
    /// `hits`, which are about to be returned, or to earlier ones.
    fn read_breaks(&mut self, ts_us: i64, messages: &[Message], hits: &mut [Hit]) {
        for hit in hits.iter() {
            self.break_bars.hit(hit);
        }
        for update in messages.iter().flat_map(attributes::read) {
            match self.break_bars.update(ts_us, &update) {
                Ok(Some(done)) => match hits.iter_mut().rfind(|hit| done.is_same(hit)) {
                    Some(hit) => hit.break_bar = done.break_bar,
                    None => {
                        // Nobody may be taking them: keep the latest only.
                        if self.break_hits.len() >= MAX_PENDING {
                            self.break_hits.remove(0);
                        }
                        self.break_hits.push(done);
                    }
                },
                Ok(None) => {}
                Err(()) => self.counts.breaks_without_hit += 1,
            }
        }
    }

    /// Learn from a server message which ability each handle stands for
    /// (see [`nte_protocol::abilities`]).
    fn learn_abilities(&mut self, message: &Message) {
        let mut from = 0;
        if let Some(table) = abilities::exports(message) {
            from = table.content_start;
            for export in table.exports {
                if let Some(class) = abilities::ability_class(&export.path) {
                    self.ability_objects.insert(export.id, class.to_owned());
                    self.ability_channels.insert(message.channel);
                }
            }
        }
        // A character's list of abilities comes on the channel its
        // abilities were named on.
        if !self.ability_channels.contains(&message.channel) {
            return;
        }
        let objects = &self.ability_objects;
        for spec in abilities::ability_specs(message, from, |id| objects.contains_key(&id)) {
            if self.abilities.len() >= MAX_ABILITIES {
                // The list is found by its shape: what no call used may be
                // a chance match.
                let called = &self.called;
                self.abilities.retain(|handle, _| called.contains(handle));
            }
            self.abilities
                .insert(spec.handle, objects[&spec.default_object].clone());
        }
    }

    /// The character the server named for a part, if it did.
    fn named_owner(&self, id: u32, part: &Part) -> Option<&str> {
        let (first, last) = part.span()?;
        let names = self.names.get(&part.channel)?;
        // The blueprint sent when the channel opened, unless the channel was
        // used for another part since.
        let appeared = names
            .iter()
            .rev()
            .find(|named| named.naming == Naming::Blueprint && named.at_us <= first);
        if let Some(named) = appeared {
            let reused = self.parts.iter().any(|(&other_id, other)| {
                other_id != id
                    && other.channel == part.channel
                    && other
                        .span()
                        .is_some_and(|(began, _)| began > named.at_us && began < first)
            });
            if !reused {
                return Some(&named.character);
            }
        }
        // Animations sent while the part was in use.
        let mut tally: HashMap<&str, u32> = HashMap::new();
        for named in names {
            if named.naming == Naming::Animation
                && named.at_us >= first - NAME_LEAD_US
                && named.at_us <= last + NAME_LAG_US
            {
                *tally.entry(&named.character).or_default() += 1;
            }
        }
        clear_winner(&tally).map(|(character, _)| character)
    }

    /// Who each part belongs to, by what is known now.
    pub fn owners(&self) -> HashMap<u32, Owner> {
        let named: HashMap<u32, &str> = self
            .parts
            .iter()
            .filter_map(|(&id, part)| Some((id, self.named_owner(id, part)?)))
            .collect();
        let mut owners = HashMap::new();
        for (&id, part) in &self.parts {
            if let Some(&character) = named.get(&id) {
                owners.insert(
                    id,
                    Owner {
                        character: character.to_owned(),
                        hits: None,
                    },
                );
                continue;
            }
            let mut tally: HashMap<&str, u32> = HashMap::new();
            for (at_us, character) in &part.close_hits {
                // A character known to be acting through another part then
                // is not this part's.
                let elsewhere = named.iter().any(|(other, &name)| {
                    name == character
                        && self.parts[other].span().is_some_and(|(first, last)| {
                            *at_us >= first && *at_us <= last + MAX_SKILL_AGE_US
                        })
                });
                if !elsewhere {
                    *tally.entry(character).or_default() += 1;
                }
            }
            if let Some((character, hits)) = clear_winner(&tally) {
                owners.insert(
                    id,
                    Owner {
                        character: character.to_owned(),
                        hits: Some(hits),
                    },
                );
            }
        }
        owners
    }

    /// The section `hit`'s attacker started last before the hit was
    /// reported, by what is known now. [`HitTracker::offer`] fills this in
    /// with what was known when the hit arrived; asking again after more
    /// of the session can find one for hits that came too early, or correct
    /// one.
    pub fn skill_of(&self, hit: &Hit) -> Option<SkillRef> {
        self.skill_with(&self.owners(), hit)
    }

    /// [`HitTracker::skill_of`] for many hits: `owners` is worked out once.
    pub fn skill_with(&self, owners: &HashMap<u32, Owner>, hit: &Hit) -> Option<SkillRef> {
        let Unit::Character { id } = &hit.attacker else {
            return None;
        };
        let reported = hit.reported_at_us?;
        owners
            .iter()
            .filter(|(_, owner)| owner.character == *id)
            .filter_map(|(part, _)| self.parts.get(part)?.latest(reported))
            .max_by_key(|skill| skill.at_us)
            .filter(|skill| reported - skill.at_us <= MAX_SKILL_AGE_US)
            .cloned()
    }

    /// The server named `character` on `channel`.
    fn name(&mut self, at_us: i64, channel: u32, character: String, naming: Naming) {
        let names = self.names.entry(channel).or_default();
        if names.len() >= MAX_USES {
            names.drain(..MAX_USES / 2);
        }
        names.push(Named {
            at_us,
            character,
            naming,
        });
    }

    /// A hit by `character` was reported: note it on the part whose skill
    /// call came last, if that was just before.
    fn vote(&mut self, character: &str, reported_at_us: i64) {
        let recent = self
            .parts
            .iter()
            .filter_map(|(&id, part)| Some((id, part.latest(reported_at_us)?.at_us)))
            .filter(|&(_, at_us)| reported_at_us - at_us <= VOTE_WINDOW_US)
            .max_by_key(|&(id, at_us)| (at_us, std::cmp::Reverse(id)));
        if let Some(part) = recent.and_then(|(id, _)| self.parts.get_mut(&id)) {
            if part.close_hits.len() >= MAX_USES {
                part.close_hits.drain(..MAX_USES / 2);
            }
            part.close_hits.push((reported_at_us, character.to_owned()));
        }
    }

    /// Offer one UDP payload of the game channel, sent by `sender`. Payloads
    /// that are not game channel packets are ignored.
    pub fn offer(&mut self, ts_us: i64, sender: Sender, payload: &[u8]) -> Vec<Hit> {
        if parse_packet(payload, sender).is_err() {
            return Vec::new();
        }
        let Ok(messages) = self.assembler.offer(payload, sender) else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        for message in &messages {
            if message.sender == Sender::Server {
                self.learn_abilities(message);
                self.buffs.offer(ts_us, message);
                if let Some(update) = instance::gameplay_update(message) {
                    self.monsters.arena_changed(match update {
                        GameplayUpdate::In { id } => Some(id),
                        GameplayUpdate::Out => None,
                    });
                }
                if let Some(entry) = monsters::stage_entry(message) {
                    self.monsters.stage_entered(entry.spawner, entry.stage);
                }
            } else {
                for summon in monsters::summons(message) {
                    if let Some(unit) = summon.unit() {
                        self.monsters.summoned(&unit, summon.class_name());
                    }
                }
            }
            for used in skills::read(message) {
                self.counts.skill_uses += 1;
                let handle = abilities::handle_of(used.ability_id);
                self.called.insert(handle);
                let part = self.parts.entry(used.part).or_default();
                part.channel = message.channel;
                if part.uses.len() >= MAX_USES {
                    part.uses.drain(..MAX_USES / 2);
                }
                let skill = SkillRef {
                    section: used.section,
                    ability_id: used.ability_id,
                    ability: self.abilities.get(&handle).cloned(),
                    at_us: ts_us,
                };
                // Nobody may be taking them: keep the latest only.
                if self.fresh.len() >= MAX_USES {
                    self.fresh.drain(..MAX_USES / 2);
                }
                self.fresh.push((used.part, skill.clone()));
                part.uses.push(skill);
            }
            for (character, naming) in skills::named_characters(message) {
                self.name(ts_us, message.channel, character, naming);
            }
            for found in read(message) {
                match found {
                    HitMessage::Report(report) => self.remember(report, ts_us),
                    HitMessage::Answer(answer) => {
                        self.counts.answers += 1;
                        let report = self.pending.remove(&answer.request);
                        let reported_at_us = report.as_ref().map(|(_, at_us)| *at_us);
                        if let (Unit::Character { id }, Some(reported)) =
                            (&answer.attacker, reported_at_us)
                        {
                            self.vote(id, reported);
                        }
                        let effects: Vec<Option<u32>> = (0..answer.hits.len())
                            .map(|index| report.as_ref()?.0.effect_of(index))
                            .collect();
                        // The report lists its hits in the answer's order.
                        let claims = match report {
                            Some((report, _)) if report.claims.len() == answer.hits.len() => {
                                Some(report.claims)
                            }
                            Some(_) => {
                                self.counts.count_mismatches += 1;
                                None
                            }
                            None => {
                                self.counts.answers_without_report += 1;
                                None
                            }
                        };
                        for (index, record) in answer.hits.iter().enumerate() {
                            let Some(change) = record.health_change() else {
                                self.counts.removals += 1;
                                continue;
                            };
                            let claim = claims.as_ref().map(|claims| claims[index]);
                            if let Some(claim) = &claim {
                                self.monsters.saw(&record.target, claim.max_health);
                            }
                            let (attacker, reported_by) =
                                credited(&answer.attacker, effects[index]);
                            let mut hit = Hit {
                                at_us: ts_us,
                                request: answer.request,
                                attacker,
                                reported_by,
                                target: record.target.clone(),
                                damage: -i64::from(change),
                                health_left: if record.defeated() {
                                    0.0
                                } else {
                                    record.health_left
                                },
                                defeated: record.defeated(),
                                critical: claim.and_then(|claim| {
                                    let factor = claim.critical_factor?;
                                    let breaks =
                                        effects[index].is_some_and(crate::effects::is_break_damage);
                                    Some(factor > 1.0 && !breaks)
                                }),
                                element: claim.and_then(|claim| claim.element),
                                break_bar: None,
                                claimed: claim.map(|claim| claim.damage),
                                max_health: claim.map(|claim| claim.max_health),
                                other_changes: record
                                    .changes
                                    .iter()
                                    .filter(|change| change.key != nte_protocol::hits::HEALTH_KEY)
                                    .map(|change| change.value)
                                    .collect(),
                                server_seconds: answer.server_seconds,
                                reported_at_us,
                                attacker_name: self.monsters.name(&answer.attacker),
                                target_name: self.monsters.name(&record.target),
                                effect: effects[index],
                                skill: None,
                            };
                            hit.skill = self.skill_of(&hit);
                            hits.push(hit);
                        }
                    }
                }
            }
        }
        self.read_breaks(ts_us, &messages, &mut hits);
        hits
    }

    fn remember(&mut self, report: HitReport, at_us: i64) {
        self.counts.reports += 1;
        let request = report.request;
        if self.pending.insert(request, (report, at_us)).is_none() {
            self.order.push_back(request);
        }
        while self.order.len() > MAX_PENDING {
            if let Some(oldest) = self.order.pop_front() {
                self.pending.remove(&oldest);
            }
        }
    }
}

/// The hits of a capture file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitList {
    /// The server's end of the game channel, when one was found.
    pub server: Option<String>,
    /// Time of the file's first UDP packet, which the CLI counts seconds from.
    pub origin_us: Option<i64>,
    pub hits: Vec<Hit>,
    pub counts: HitCounts,
    /// How well each character that landed a hit could be told apart in
    /// the skill calls.
    pub characters: Vec<CharacterSkills>,
}

/// What links a character to its skill calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterSkills {
    pub character: String,
    /// Parts learned to be this character's; none means its hits could not
    /// be given a skill.
    pub parts: u32,
    /// The server named the character for at least one of them.
    pub named: bool,
    /// For the parts it did not name: hits that followed a skill call for
    /// them closely.
    pub votes: u32,
}

/// Read a capture file and list its hits, oldest first.
pub fn read_hits(path: &Path) -> Result<HitList, EngineError> {
    let packets = read_udp(path)?;
    let mut list = HitList {
        server: None,
        origin_us: packets.first().map(|packet| packet.ts_us),
        hits: Vec::new(),
        counts: HitCounts::default(),
        characters: Vec::new(),
    };
    let Some(ends) = busiest_flow(&packets) else {
        return Ok(list);
    };
    let flow: Vec<&Captured> = packets
        .iter()
        .filter(|p| (p.src, p.dst) == ends || (p.dst, p.src) == ends)
        .collect();
    let server = find_server(&flow, ends);
    list.server = Some(server.to_string());
    let mut tracker = HitTracker::new();
    for packet in &flow {
        let sender = if packet.dst == server {
            Sender::Client
        } else {
            Sender::Server
        };
        list.hits
            .extend(tracker.offer(packet.ts_us, sender, &packet.payload));
        tracker.complete_breaks(&mut list.hits);
    }
    // With the whole file read, every character's part is as well known
    // as it will be: link again the hits that came before it was.
    let owners = tracker.owners();
    for hit in &mut list.hits {
        hit.skill = tracker.skill_with(&owners, hit);
    }
    list.characters = list
        .hits
        .iter()
        .filter_map(|hit| match &hit.attacker {
            Unit::Character { id } => Some(id.clone()),
            Unit::Entity { .. } | Unit::Part { .. } => None,
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|character| {
            let own: Vec<&Owner> = owners
                .values()
                .filter(|owner| owner.character == character)
                .collect();
            CharacterSkills {
                parts: own.len() as u32,
                named: own.iter().any(|owner| owner.hits.is_none()),
                votes: own.iter().filter_map(|owner| owner.hits).sum(),
                character,
            }
        })
        .collect();
    list.counts = tracker.counts();
    Ok(list)
}

#[cfg(test)]
mod tests {
    use nte_protocol::attributes::{
        synth_update, AttributeUpdate, Value, BREAK_LEFT, BREAK_MAX, BREAK_MAX_NOW, BROKEN,
        MAX_HEALTH,
    };
    use nte_protocol::hits::{
        synth_answer, synth_report, Change, Claim, HitAnswer, HitRecord, HEALTH_KEY,
    };
    use nte_protocol::skills::{synth_skill_use, CONTINUE_CALL, START_CALL};
    use nte_protocol::unreal::{
        synth_call_block, synth_exports_packet, synth_packet, synth_part_call_block, SynthBunch,
    };

    use super::*;

    /// Packets of both ends of one session, numbered as the game numbers them.
    struct Session {
        sequence: [u16; 2],
        reliable: [u16; 2],
        request: u32,
    }

    impl Session {
        fn new() -> Self {
            Self {
                sequence: [0; 2],
                reliable: [0; 2],
                request: 100,
            }
        }

        fn packet(&mut self, sender: Sender, call: u32, arguments: (Vec<u8>, usize)) -> Vec<u8> {
            let end = usize::from(sender == Sender::Server);
            self.sequence[end] += 1;
            self.reliable[end] += 1;
            let block = synth_call_block(256, &[(call, &arguments.0, arguments.1)]);
            self.send(sender, 3, block)
        }

        fn send(&mut self, sender: Sender, channel: u32, block: (Vec<u8>, usize)) -> Vec<u8> {
            let end = usize::from(sender == Sender::Server);
            let (data, data_bits) = block;
            let bunch = SynthBunch {
                channel,
                reliable: Some(self.reliable[end]),
                data,
                data_bits,
                ..SynthBunch::default()
            };
            synth_packet(sender, self.sequence[end], 0, &[bunch])
        }

        /// A character on `channel` starts `section`.
        fn skill(&mut self, channel: u32, call: u32, section: &str) -> Vec<u8> {
            let (arguments, bits) = synth_skill_use(channel * 1000, Some(section));
            let block = synth_part_call_block(channel + 400, 100, &[(call, &arguments, bits)]);
            self.send(Sender::Client, channel, block)
        }

        /// One hit by `attacker`, reported at `at_us` and answered 50 ms later.
        fn hit(&mut self, tracker: &mut HitTracker, at_us: i64, attacker: &str) -> Hit {
            self.request += 1;
            let report = HitReport {
                request: self.request,
                effects: Vec::new(),
                claims: vec![claim(10.0, 100.0)],
            };
            let sent = self.packet(Sender::Client, 101, synth_report(&report));
            assert!(tracker.offer(at_us, Sender::Client, &sent).is_empty());
            let answered = answer(
                self.request,
                character(attacker),
                vec![record(monster(0), 50.0, 0, Some(-10))],
            );
            let received = self.packet(Sender::Server, 150, synth_answer(&answered));
            let mut hits = tracker.offer(at_us + 50_000, Sender::Server, &received);
            assert_eq!(hits.len(), 1);
            hits.remove(0)
        }
    }

    fn character(id: &str) -> Unit {
        Unit::Character { id: id.to_owned() }
    }

    fn monster(member: i32) -> Unit {
        Unit::Entity {
            id: [7, 8, 9, 10],
            group: 0,
            member,
            extra: 0,
        }
    }

    fn record(target: Unit, health_left: f32, state: u32, change: Option<i32>) -> HitRecord {
        HitRecord {
            target,
            health_left,
            state,
            flag: 1,
            changes: change
                .map(|value| {
                    vec![
                        Change {
                            key: HEALTH_KEY,
                            value,
                        },
                        Change {
                            key: 1055,
                            value: 4,
                        },
                    ]
                })
                .unwrap_or_default(),
        }
    }

    fn answer(request: u32, attacker: Unit, hits: Vec<HitRecord>) -> HitAnswer {
        HitAnswer {
            request,
            attacker,
            hits,
            effects: Vec::new(),
            server_seconds: 100.0,
            tail_flags: 0,
            tail_name: None,
        }
    }

    fn claim(damage: f32, max_health: f32) -> Claim {
        Claim {
            damage,
            health_before: max_health,
            max_health,
            critical_factor: None,
            element: None,
        }
    }

    #[test]
    fn a_report_and_its_answer_make_one_hit_per_target() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let report = HitReport {
            request: 5,
            effects: Vec::new(),
            claims: vec![claim(49.0, 1000.0), claim(300.0, 2000.0)],
        };
        let sent = session.packet(Sender::Client, 101, synth_report(&report));
        assert!(tracker.offer(1, Sender::Client, &sent).is_empty());

        let answered = answer(
            5,
            character("1036"),
            vec![
                record(monster(0), 506.0, 0, Some(-494)),
                record(monster(1), 1.0, 1, Some(-300)),
            ],
        );
        let received = session.packet(Sender::Server, 150, synth_answer(&answered));
        let hits = tracker.offer(2, Sender::Server, &received);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            hits[0],
            Hit {
                at_us: 2,
                request: 5,
                attacker: character("1036"),
                reported_by: None,
                target: monster(0),
                damage: 494,
                health_left: 506.0,
                defeated: false,
                critical: None,
                element: None,
                break_bar: None,
                claimed: Some(49.0),
                max_health: Some(1000.0),
                other_changes: vec![4],
                server_seconds: 100.0,
                reported_at_us: Some(1),
                attacker_name: None,
                target_name: None,
                effect: None,
                skill: None,
            }
        );
        assert_eq!(
            (hits[1].damage, hits[1].health_left, hits[1].defeated),
            (300, 0.0, true)
        );
        assert_eq!(
            tracker.counts(),
            HitCounts {
                reports: 1,
                answers: 1,
                ..HitCounts::default()
            }
        );
    }

    const SECOND: i64 = 1_000_000;

    fn section(hit: &Hit) -> Option<&str> {
        hit.skill.as_ref()?.section.as_deref()
    }

    /// The parts that belong to `character`, each with the hits that say so.
    fn parts_of(tracker: &HitTracker, character: &str) -> Vec<(u32, Option<u32>)> {
        let mut parts: Vec<_> = tracker
            .owners()
            .into_iter()
            .filter(|(_, owner)| owner.character == character)
            .map(|(part, owner)| (part, owner.hits))
            .collect();
        parts.sort_unstable();
        parts
    }

    #[test]
    fn a_hit_is_critical_by_the_reports_factor_but_break_damage_never_is() {
        let critical = |effect: u32, critical_factor: Option<f32>| {
            let mut session = Session::new();
            let mut tracker = HitTracker::new();
            let report = HitReport {
                request: 5,
                effects: vec![effect],
                claims: vec![Claim {
                    critical_factor,
                    ..claim(10.0, 100.0)
                }],
            };
            let sent = session.packet(Sender::Client, 101, synth_report(&report));
            tracker.offer(1, Sender::Client, &sent);
            let answered = answer(
                5,
                character("1036"),
                vec![record(monster(0), 90.0, 0, Some(-10))],
            );
            let received = session.packet(Sender::Server, 150, synth_answer(&answered));
            tracker.offer(2, Sender::Server, &received)[0].critical
        };
        assert_eq!(critical(5253, Some(4.04)), Some(true));
        assert_eq!(critical(5253, Some(1.0)), Some(false));
        assert_eq!(critical(5253, None), None);
        // 749 is Break damage: the game rolls for it and does not use it.
        assert_eq!(critical(749, Some(4.715)), Some(false));
    }

    #[test]
    fn a_new_value_of_the_break_bar_goes_to_the_hit_before_it() {
        fn update(session: &mut Session, unit: Unit, values: &[(&str, Value)]) -> Vec<u8> {
            let (arguments, bits) = synth_update(&[AttributeUpdate {
                unit,
                component: "AbilitySystemComponent".to_owned(),
                values: values
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), *value))
                    .collect(),
            }]);
            session.sequence[1] += 1;
            session.reliable[1] += 1;
            let block = synth_call_block(512, &[(501, &arguments, bits)]);
            session.send(Sender::Server, 4, block)
        }
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let full = update(
            &mut session,
            monster(0),
            &[
                (BREAK_MAX, Value::Number(20.0)),
                (BREAK_LEFT, Value::Number(20.0)),
            ],
        );
        tracker.offer(SECOND, Sender::Server, &full);
        assert!(tracker.take_break_hits().is_empty());

        // Two hits, then one value for both: it goes to the later one.
        let _ = session.hit(&mut tracker, 2 * SECOND, "1036");
        let later = session.hit(&mut tracker, 2 * SECOND + 40_000, "1036");
        assert_eq!(later.break_bar, None);
        let left = update(
            &mut session,
            monster(0),
            &[(BREAK_LEFT, Value::Number(18.5))],
        );
        assert!(tracker
            .offer(2 * SECOND + 150_000, Sender::Server, &left)
            .is_empty());
        let done = tracker.take_break_hits();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].request, later.request);
        assert_eq!(
            done[0].break_bar,
            Some(BreakBar {
                taken: Some(1.5),
                hits: 2,
                left: 18.5,
                max: Some(20.0),
                emptied: false,
            })
        );

        // The bar is emptied, and has begun to fill up when that is sent.
        let _ = session.hit(&mut tracker, 3 * SECOND, "1036");
        let empty = update(
            &mut session,
            monster(0),
            &[(BROKEN, Value::Byte(1)), (BREAK_LEFT, Value::Number(0.375))],
        );
        tracker.offer(3 * SECOND + 50_000, Sender::Server, &empty);
        let bar = tracker.take_break_hits()[0].break_bar.unwrap();
        assert_eq!((bar.taken, bar.left, bar.emptied), (Some(18.5), 0.0, true));

        // While Broken, hits take nothing and the bar only fills up.
        let _ = session.hit(&mut tracker, 4 * SECOND, "1036");
        for (at_us, left) in [(4_060_000, 5.0), (4_160_000, 5.8)] {
            let filling = update(
                &mut session,
                monster(0),
                &[(BREAK_LEFT, Value::Number(left))],
            );
            tracker.offer(at_us, Sender::Server, &filling);
        }
        let over = update(
            &mut session,
            monster(0),
            &[(BREAK_LEFT, Value::Number(20.0)), (BROKEN, Value::Byte(0))],
        );
        tracker.offer(10 * SECOND, Sender::Server, &over);
        assert!(tracker.take_break_hits().is_empty());
        assert_eq!(tracker.counts().breaks_without_hit, 0);

        // A bar made smaller lost nothing to a hit; and one that goes down
        // long after the last hit is counted, not given to it.
        let _ = session.hit(&mut tracker, 11 * SECOND, "1036");
        let smaller = update(
            &mut session,
            monster(0),
            &[
                (BREAK_MAX_NOW, Value::Number(18.0)),
                (BREAK_LEFT, Value::Number(18.0)),
            ],
        );
        tracker.offer(11 * SECOND + 60_000, Sender::Server, &smaller);
        assert!(tracker.take_break_hits().is_empty());
        let left = update(
            &mut session,
            monster(0),
            &[(BREAK_LEFT, Value::Number(17.0))],
        );
        tracker.offer(20 * SECOND, Sender::Server, &left);
        assert!(tracker.take_break_hits().is_empty());
        assert_eq!(tracker.counts().breaks_without_hit, 1);
    }

    #[test]
    fn a_boss_that_takes_the_number_of_a_broken_one_starts_with_a_full_bar() {
        let mut bars = BreakBars::default();
        let mut hit = Session::new().hit(&mut HitTracker::new(), SECOND, "1036");
        let update = |values: &[(&str, Value)]| AttributeUpdate {
            unit: monster(0),
            component: "AbilitySystemComponent".to_owned(),
            values: values
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        };
        let number = Value::Number;
        bars.hit(&hit);
        let broke = bars.update(
            hit.at_us,
            &update(&[(BROKEN, Value::Byte(1)), (BREAK_LEFT, number(0.0))]),
        );
        // What the bar had before the capture is not known.
        let bar = broke.unwrap().unwrap().break_bar.unwrap();
        assert_eq!((bar.taken, bar.max, bar.emptied), (None, None, true));

        let appears = update(&[
            (MAX_HEALTH, number(5000.0)),
            (BREAK_MAX, number(50.0)),
            (BREAK_LEFT, number(49.5)),
        ]);
        hit.at_us = 20 * SECOND;
        bars.hit(&hit);
        let bar = bars.update(hit.at_us, &appears).unwrap().unwrap().break_bar;
        assert_eq!(bar.unwrap().taken, Some(0.5));
        hit.at_us = 21 * SECOND;
        bars.hit(&hit);
        let left = update(&[(BREAK_LEFT, number(48.0))]);
        let bar = bars.update(hit.at_us, &left).unwrap().unwrap().break_bar;
        assert_eq!(bar.unwrap().taken, Some(1.5));

        // Misread values: a record with one could not be read back.
        for wrong in [f32::NAN, f32::NEG_INFINITY] {
            hit.at_us += SECOND;
            bars.hit(&hit);
            let update = update(&[(BREAK_LEFT, number(wrong)), (BREAK_MAX, number(wrong))]);
            assert_eq!(bars.update(hit.at_us, &update), Ok(None));
        }
        let left = update(&[(BREAK_LEFT, number(47.0))]);
        let bar = bars.update(hit.at_us, &left).unwrap().unwrap().break_bar;
        let bar = bar.unwrap();
        assert_eq!((bar.taken, bar.max), (Some(1.0), Some(50.0)));
    }

    #[test]
    fn a_name_from_the_server_outweighs_the_hits() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        // Two characters appear; the server names each on its channel.
        tracker.name(SECOND, 15, "1076".to_owned(), Naming::Blueprint);
        tracker.name(SECOND, 19, "1090".to_owned(), Naming::Blueprint);

        // Shinku attacks, but most hits right after her calls are Elyms's,
        // from an effect left on the field.
        let call = session.skill(15, START_CALL, "Melee1");
        tracker.offer(10 * SECOND, Sender::Client, &call);
        let hers = session.hit(&mut tracker, 10 * SECOND + 100_000, "1076");
        let lingering = [
            session.hit(&mut tracker, 10 * SECOND + 200_000, "1090"),
            session.hit(&mut tracker, 10 * SECOND + 300_000, "1090"),
        ];
        assert_eq!(parts_of(&tracker, "1076"), vec![(415, None)]);
        assert_eq!(section(&hers), Some("Melee1"));
        // Elyms has started nothing yet, so her hits have no skill.
        assert_eq!(
            lingering.iter().map(section).collect::<Vec<_>>(),
            [None, None]
        );

        let call = session.skill(19, START_CALL, "Skill1");
        tracker.offer(11 * SECOND, Sender::Client, &call);
        let later = session.hit(&mut tracker, 11 * SECOND + 100_000, "1090");
        assert_eq!(section(&later), Some("Skill1"));

        // The channel is used again for a character the server does not
        // name anew: the old name does not carry over, the hits decide.
        let call = session.skill(15, START_CALL, "Appear");
        tracker.offer(100 * SECOND, Sender::Client, &call);
        let _ = session.hit(&mut tracker, 100 * SECOND + 100_000, "1036");
        // (same channel, another part)
        let (arguments, bits) = synth_skill_use(1, Some("Melee1"));
        let block = synth_part_call_block(999, 100, &[(START_CALL, &arguments, bits)]);
        let call = session.send(Sender::Client, 15, block);
        tracker.offer(200 * SECOND, Sender::Client, &call);
        let other = session.hit(&mut tracker, 200 * SECOND + 100_000, "1036");
        assert_eq!(parts_of(&tracker, "1036"), vec![(999, Some(1))]);
        assert_eq!(section(&other), Some("Melee1"));

        // An animation named while a part is in use names that part.
        tracker.name(
            200 * SECOND + 500_000,
            15,
            "1042".to_owned(),
            Naming::Animation,
        );
        assert_eq!(parts_of(&tracker, "1042"), vec![(999, None)]);
        assert!(parts_of(&tracker, "1036").is_empty());
    }

    #[test]
    fn a_skill_call_is_named_by_its_ability_once_the_server_listed_it() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let call = |session: &mut Session, ability_id: u32, section: &str| {
            let (arguments, bits) = synth_skill_use(ability_id, Some(section));
            let block = synth_part_call_block(408, 100, &[(START_CALL, &arguments, bits)]);
            session.send(Sender::Client, 8, block)
        };
        let label = |tracker: &mut HitTracker| {
            let (_, skill) = tracker
                .take_skill_uses()
                .pop()
                .expect("a skill call was read");
            (skill.ability.clone(), skill.label())
        };

        // Before the server lists the abilities, a call has its number only.
        let sent = call(&mut session, 299_503, skills::DEFAULT_SECTION);
        tracker.offer(SECOND, Sender::Client, &sent);
        assert_eq!(label(&mut tracker), (None, "Default".to_owned()));

        // The server names two abilities and lists them for the character
        // on channel 8: handle 149751 is the ultimate.
        let (data, data_bits) = abilities::synth_ability_list(&[
            (
                40,
                41,
                "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_UltraSkill",
                149_751,
            ),
            (
                42,
                43,
                "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_Melee",
                149_748,
            ),
        ]);
        session.sequence[1] += 1;
        session.reliable[1] += 1;
        let listed = synth_exports_packet(
            Sender::Server,
            session.sequence[1],
            0,
            &[SynthBunch {
                channel: 8,
                reliable: Some(session.reliable[1]),
                data,
                data_bits,
                ..SynthBunch::default()
            }],
        );
        tracker.offer(2 * SECOND, Sender::Server, &listed);

        // An animation with one section goes by its ability; one with
        // several keeps the section, with the ability beside it.
        let sent = call(&mut session, 299_503, skills::DEFAULT_SECTION);
        tracker.offer(3 * SECOND, Sender::Client, &sent);
        assert_eq!(
            label(&mut tracker),
            (
                Some("GA_Nitsa_UltraSkill".to_owned()),
                "UltraSkill".to_owned()
            )
        );
        let sent = call(&mut session, 299_497, "Melee2");
        tracker.offer(4 * SECOND, Sender::Client, &sent);
        assert_eq!(
            label(&mut tracker),
            (Some("GA_Nitsa_Melee".to_owned()), "Melee2".to_owned())
        );
    }

    #[test]
    fn a_hit_counts_for_the_character_whose_effect_dealt_it() {
        // Blackbird's assist, reported under Nitsa.
        assert_eq!(
            credited(&character("1078"), Some(6114)),
            (character("1042"), Some(character("1078")))
        );
        // Nitsa's own effect, no effect, and a monster's hit stay as reported.
        assert_eq!(
            credited(&character("1078"), Some(6848)),
            (character("1078"), None)
        );
        assert_eq!(
            credited(&character("1078"), None),
            (character("1078"), None)
        );
        assert_eq!(credited(&monster(0), Some(6114)), (monster(0), None));
    }

    #[test]
    fn a_hit_gets_the_section_its_attacker_started_last() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let mut hits = Vec::new();

        // Zankou, on channel 8, attacks; his hits follow his calls closely.
        let call = session.skill(8, START_CALL, "Melee1");
        tracker.offer(10 * SECOND, Sender::Client, &call);
        hits.push(session.hit(&mut tracker, 10 * SECOND + 200_000, "1036"));
        let call = session.skill(8, CONTINUE_CALL, "Melee2");
        tracker.offer(11 * SECOND, Sender::Client, &call);
        hits.push(session.hit(&mut tracker, 11 * SECOND + 100_000, "1036"));
        hits.push(session.hit(&mut tracker, 11 * SECOND + 300_000, "1036"));

        // Nitsa comes in on channel 5 while an effect of Zankou's still hits.
        let call = session.skill(5, START_CALL, "Appear");
        tracker.offer(12 * SECOND, Sender::Client, &call);
        hits.push(session.hit(&mut tracker, 12 * SECOND + 100_000, "1036"));
        hits.push(session.hit(&mut tracker, 12 * SECOND + 200_000, "1078"));
        let call = session.skill(5, START_CALL, "Skill1");
        tracker.offer(13 * SECOND, Sender::Client, &call);
        hits.push(session.hit(&mut tracker, 13 * SECOND + 100_000, "1078"));
        hits.push(session.hit(&mut tracker, 13 * SECOND + 200_000, "1078"));
        // Much later, with nothing started since: too old to link.
        hits.push(session.hit(&mut tracker, 40 * SECOND, "1078"));

        assert_eq!(parts_of(&tracker, "1036"), vec![(408, Some(3))]);
        assert_eq!(parts_of(&tracker, "1078"), vec![(405, Some(3))]);
        assert!(parts_of(&tracker, "1090").is_empty());
        assert_eq!(tracker.counts().skill_uses, 4);

        // As they arrived: when Zankou's lingering hit came, Nitsa's part
        // had no hit but his, and her own first hit then made it a tie.
        let live: Vec<_> = hits.iter().map(section).collect();
        // Asked again with everything known.
        let settled: Vec<_> = hits.iter().map(|hit| tracker.skill_of(hit)).collect();
        let settled: Vec<_> = settled
            .iter()
            .map(|skill| skill.as_ref()?.section.as_deref())
            .collect();
        let expected = vec![
            Some("Melee1"),
            Some("Melee2"),
            Some("Melee2"),
            // Zankou's lingering hit stays under what Zankou did last.
            Some("Melee2"),
            Some("Appear"),
            Some("Skill1"),
            Some("Skill1"),
            None,
        ];
        assert_eq!(settled, expected);
        let mut expected_live = expected;
        expected_live[3] = Some("Appear");
        expected_live[4] = None;
        assert_eq!(live, expected_live);
        assert_eq!(
            hits[1].skill.as_ref().map(|skill| skill.at_us),
            Some(11 * SECOND)
        );
    }

    #[test]
    fn a_part_two_characters_seem_to_share_is_nobodys() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let call = session.skill(5, START_CALL, "Melee1");
        tracker.offer(SECOND, Sender::Client, &call);
        let first = session.hit(&mut tracker, SECOND + 100_000, "1036");
        let second = session.hit(&mut tracker, SECOND + 200_000, "1078");
        assert!(parts_of(&tracker, "1036").is_empty());
        assert_eq!(tracker.skill_of(&first), None);
        assert_eq!(second.skill, None);
        // The game makes Zankou anew, with a new part: both are his.
        let call = session.skill(9, START_CALL, "Skill1");
        tracker.offer(60 * SECOND, Sender::Client, &call);
        let _ = session.hit(&mut tracker, 60 * SECOND + 100_000, "1090");
        let call = session.skill(11, START_CALL, "Skill2");
        tracker.offer(90 * SECOND, Sender::Client, &call);
        let later = session.hit(&mut tracker, 90 * SECOND + 100_000, "1090");
        assert_eq!(
            parts_of(&tracker, "1090"),
            vec![(409, Some(1)), (411, Some(1))]
        );
        assert_eq!(section(&later), Some("Skill2"));
        // A monster's hit is never linked.
        let mut by_monster = first.clone();
        by_monster.attacker = monster(1);
        assert_eq!(tracker.skill_of(&by_monster), None);
    }

    #[test]
    fn an_answer_alone_still_gives_the_hit() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let answered = answer(
            9,
            character("1078"),
            vec![record(monster(2), 10.0, 0, Some(-7))],
        );
        let received = session.packet(Sender::Server, 150, synth_answer(&answered));
        let hits = tracker.offer(1, Sender::Server, &received);
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].claimed, hits[0].max_health), (None, None));
        assert_eq!(tracker.counts().answers_without_report, 1);
    }

    #[test]
    fn removal_notices_and_mismatched_reports_are_counted_not_guessed() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        // The report claims two hits, the server answers one.
        let report = HitReport {
            request: 3,
            effects: Vec::new(),
            claims: vec![claim(1.0, 10.0), claim(2.0, 20.0)],
        };
        let sent = session.packet(Sender::Client, 101, synth_report(&report));
        tracker.offer(1, Sender::Client, &sent);
        let answered = answer(
            3,
            character("1036"),
            vec![record(monster(0), 8.0, 0, Some(-2))],
        );
        let received = session.packet(Sender::Server, 150, synth_answer(&answered));
        let hits = tracker.offer(2, Sender::Server, &received);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].claimed, None);

        let removal = answer(4, monster(0), vec![record(monster(0), 0.0, 2, None)]);
        let received = session.packet(Sender::Server, 150, synth_answer(&removal));
        assert!(tracker.offer(3, Sender::Server, &received).is_empty());
        let counts = tracker.counts();
        assert_eq!((counts.count_mismatches, counts.removals), (1, 1));
    }
}
