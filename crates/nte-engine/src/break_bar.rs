//! What hits take from an enemy's Break bar.
//!
//! The server says what is left of the bar, not which hit took how much
//! (see [`nte_protocol::attributes`]). The new value comes with the hit's
//! answer or up to a tenth of a second after it, so what the bar lost goes
//! to the last hit on that enemy, with the number of hits it could be shared
//! between. Usually that is one.
//!
//! While the enemy is Broken the bar fills up again and hits take nothing.
//! Damage over time takes nothing either, as far as it is known
//! ([`crate::effects`] has the list), so it is left out.

use std::collections::HashMap;

use nte_protocol::attributes::{
    AttributeUpdate, BREAK_LEFT, BREAK_MAX, BREAK_MAX_NOW, BROKEN, MAX_HEALTH,
};
use nte_protocol::hits::Unit;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::hits::Hit;

/// The bar's new value belongs to hits answered up to this long before. The
/// longest wait seen was about a tenth of a second.
const WAIT_US: i64 = 250_000;
/// Units kept; a session meets far fewer.
const MAX_UNITS: usize = 4096;

/// What a hit did to its target's Break bar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BreakTaken")]
pub struct BreakBar {
    /// What the bar lost since its last value. `None` when that value came
    /// before the capture began.
    pub taken: Option<f32>,
    /// How many hits on the target `taken` is for: this one and those
    /// before it since the last value. Some of them may have taken nothing.
    pub hits: u32,
    /// What is left of the bar.
    pub left: f32,
    /// The full bar, with what lowers it for the moment.
    pub max: Option<f32>,
    /// The bar was emptied: the target is Broken from here on.
    pub emptied: bool,
}

/// Read what a stored hit says of the Break bar. A bar without a value for
/// `left` was written from a number JSON cannot hold: it says nothing, and
/// must not keep the fight from opening.
pub(crate) fn stored_bar<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BreakBar>, D::Error> {
    let bar = Option::<serde_json::Value>::deserialize(deserializer)?;
    match bar {
        Some(bar) if bar.get("left").is_some_and(|left| !left.is_null()) => {
            serde_json::from_value(bar)
                .map(Some)
                .map_err(serde::de::Error::custom)
        }
        Some(bar) if bar.get("left").is_none() => Err(serde::de::Error::missing_field("left")),
        _ => Ok(None),
    }
}

#[derive(Default)]
struct Bar {
    left: Option<f32>,
    max: Option<f32>,
    broken: bool,
    /// Hits since the last value, oldest first.
    waiting: Vec<Hit>,
}

/// The Break bars of the units around.
#[derive(Default)]
pub(crate) struct BreakBars {
    bars: HashMap<Unit, Bar>,
}

impl BreakBars {
    /// The server confirmed a hit.
    pub fn hit(&mut self, hit: &Hit) {
        let bar = self.bar(&hit.target);
        let takes = hit.effect.is_none_or(crate::effects::can_take_break);
        if takes && !hit.by_itself() {
            bar.waiting
                .retain(|before| hit.at_us - before.at_us <= WAIT_US);
            bar.waiting.push(hit.clone());
        }
    }

    /// The server sent new values. The hit they belong to, with its
    /// [`Hit::break_bar`], when the bar went down after one; `Err` when it
    /// went down after none.
    pub fn update(&mut self, at_us: i64, update: &AttributeUpdate) -> Result<Option<Hit>, ()> {
        // JSON has no word for NaN and infinity: a record with one could not
        // be read back.
        let number = |key| update.number(key).filter(|value| value.is_finite());
        let left = number(BREAK_LEFT);
        let max = number(BREAK_MAX_NOW).or_else(|| number(BREAK_MAX));
        let broken = update.byte(BROKEN).map(|byte| byte != 0);
        if left.is_none() && max.is_none() && broken.is_none() {
            return Ok(None);
        }
        let bar = self.bar(&update.unit);
        // The next boss of a stage has the number of the one before, which
        // may have been defeated while Broken. What the bar has here is
        // after the first hit, when that is what made the server describe it.
        if update.number(MAX_HEALTH).is_some() && update.number(BREAK_MAX).is_some() {
            (bar.left, bar.broken) = (None, false);
        }
        if max.is_some() {
            bar.max = max;
        }
        let was_broken = bar.broken;
        if was_broken {
            // The hits so far met a Broken unit.
            bar.waiting.clear();
        }
        bar.broken = broken.unwrap_or(was_broken);
        let emptied = bar.broken && !was_broken;
        let before = bar.left;
        bar.left = left.or(before);
        // A unit the server only now describes had a full bar; and a bar
        // that was made smaller lost nothing to a hit by that.
        let before = match (before, max) {
            (Some(before), Some(max)) => Some(before.min(max)),
            (None, Some(max)) => Some(max),
            (before, None) => before,
        };
        // Emptied, it starts to fill up at once: the value can be above 0.
        let left = if emptied { Some(0.0) } else { left };
        let Some(left) = left
            .filter(|left| emptied || !was_broken && before.is_some_and(|before| *left < before))
        else {
            return Ok(None);
        };
        let (max, mut waiting) = (bar.max, std::mem::take(&mut bar.waiting));
        waiting.retain(|hit| at_us - hit.at_us <= WAIT_US);
        let hits = waiting.len() as u32;
        let mut hit = waiting.pop().ok_or(())?;
        hit.break_bar = Some(BreakBar {
            taken: before.map(|before| before - left),
            hits,
            left,
            max,
            emptied,
        });
        Ok(Some(hit))
    }

    fn bar(&mut self, unit: &Unit) -> &mut Bar {
        if self.bars.len() >= MAX_UNITS && !self.bars.contains_key(unit) {
            self.bars.clear();
        }
        self.bars.entry(unit.clone()).or_default()
    }
}
