//! Large drops: what a run no longer finds of what was there before it.
//!
//! A game update adds. When the shape of the data is right but its values
//! are not (ids written another way, texts gone, pictures moved), things
//! disappear from the generated files and nothing else says so. The files
//! on disk hold what the last run found, so a new run is compared with them.
//!
//! What is compared is which ids are gone, not how many there are: the new
//! ids of an update would hide the lost ones. And each kind of thing is
//! compared by itself: 29 characters without a rank are nothing among 2000
//! items, and everything among 29 characters.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Map, Value};

use crate::effects::EFFECTS_FILE;
use crate::kits::KITS_FILE;
use crate::monsters::MONSTERS_FILE;
use crate::{INSTANCES_FILE, NAMES_FILE, SOURCE_FILE};

/// Most ids shown of a drop.
const SHOWN_IDS: usize = 5;

/// A kind of thing of which a large part is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drop {
    /// `names.json: boards`.
    pub what: String,
    pub before: usize,
    pub now: usize,
    /// The ids that were there before and are not now.
    pub gone: Vec<String>,
}

impl fmt::Display for Drop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = &self.gone[..self.gone.len().min(SHOWN_IDS)];
        write!(
            f,
            "{}: {} of {} are gone, {} now ({}",
            self.what,
            self.gone.len(),
            self.before,
            self.now,
            shown.join(", ")
        )?;
        match self.gone.len() - shown.len() {
            0 => f.write_str(")"),
            more => write!(f, " and {more} more)"),
        }
    }
}

/// Whether losing `gone` of `before` is a large drop: all of them, or more
/// than one and more than a tenth.
fn is_large(before: usize, gone: usize) -> bool {
    gone > 0 && (gone == before || (gone > 1 && gone * 10 > before))
}

/// The drop from the ids `before` to the ids `now`, when it is a large one.
/// Letter case does not count, as everywhere with the game's ids.
pub fn drop_of(what: &str, before: &BTreeSet<String>, now: &BTreeSet<String>) -> Option<Drop> {
    let known: BTreeSet<String> = now.iter().map(|id| id.to_ascii_lowercase()).collect();
    let gone: Vec<String> = before
        .iter()
        .filter(|id| !known.contains(&id.to_ascii_lowercase()))
        .cloned()
        .collect();
    is_large(before.len(), gone.len()).then(|| Drop {
        what: what.to_owned(),
        before: before.len(),
        now: now.len(),
        gone,
    })
}

/// The ids of each kind of thing a file holds.
type Ids = BTreeMap<String, BTreeSet<String>>;

fn add(ids: &mut Ids, what: impl Into<String>, id: impl Into<String>) {
    ids.entry(what.into()).or_default().insert(id.into());
}

/// Which kind of thing an id of `file` stands for.
fn kind(file: &str, id: &str) -> &'static str {
    let lower = id.to_ascii_lowercase();
    match file {
        NAMES_FILE if lower.bytes().all(|byte| byte.is_ascii_digit()) => "characters",
        NAMES_FILE if lower.starts_with("fork_") => "arcs",
        NAMES_FILE if lower.starts_with("lottery_") => "boards",
        NAMES_FILE => "items",
        INSTANCES_FILE if lower.starts_with("worldboss_") => "world bosses",
        INSTANCES_FILE if lower.starts_with("abyss_") => "Beyond the Rails stages",
        INSTANCES_FILE => "instances",
        EFFECTS_FILE => "effects",
        _ => "entries",
    }
}

/// Adds what `value`, the field `what` of the thing `id`, holds: each item
/// of a list, each field of those, and a text when it is not blank.
fn add_inside(ids: &mut Ids, what: &str, id: &str, value: &Value) {
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let own = item
                    .as_str()
                    .or_else(|| item.get("id")?.as_str())
                    .or_else(|| item.get("name")?.as_str())
                    .map_or_else(|| index.to_string(), str::to_owned);
                let id = format!("{id}/{own}");
                for (field, value) in item.as_object().into_iter().flatten() {
                    add_inside(ids, &format!("{what}.{field}"), &id, value);
                }
                add(ids, what, id);
            }
        }
        Value::String(text) if !text.is_empty() => add(ids, what, id),
        _ => {}
    }
}

fn add_kits(ids: &mut Ids, file: &Map<String, Value>) {
    let characters = file.get("characters").and_then(Value::as_object);
    for (id, kit) in characters.into_iter().flatten() {
        add(ids, "characters", id);
        for (field, value) in kit.as_object().into_iter().flatten() {
            add_inside(ids, field, id, value);
        }
    }
    if let Some(reactions) = file.get("reactions") {
        add_inside(ids, "reactions", "reactions", reactions);
    }
}

/// What a generated file holds. Nothing for a file that is not there yet.
fn ids(file: &str, text: &str) -> Ids {
    let mut ids = Ids::new();
    let Ok(Value::Object(entries)) = serde_json::from_str(text) else {
        return ids;
    };
    match file {
        SOURCE_FILE => {
            if entries.get("gameVersion").is_some_and(Value::is_string) {
                add(&mut ids, "the game version", "gameVersion");
            }
        }
        KITS_FILE => add_kits(&mut ids, &entries),
        MONSTERS_FILE => {
            for (map, entries) in &entries {
                for id in entries.as_object().into_iter().flat_map(Map::keys) {
                    add(&mut ids, map, id);
                }
            }
        }
        _ => {
            for (id, entry) in &entries {
                let kind = kind(file, id);
                // An effect's number may change with an update, its name does not.
                let id = match entry.get("name").and_then(Value::as_str) {
                    Some(name) if file == EFFECTS_FILE => name,
                    _ => id,
                };
                add(&mut ids, kind, id);
                let fields = entry.as_object().into_iter().flatten();
                for (field, _) in fields.filter(|(_, value)| !value.is_null()) {
                    add(&mut ids, format!("{kind} with {field}"), id);
                }
            }
        }
    }
    ids
}

/// The large drops between a generated file as it is on disk and as this
/// run makes it.
pub fn between(file: &str, before: &str, now: &str) -> Vec<Drop> {
    let now = ids(file, now);
    let none = BTreeSet::new();
    ids(file, before)
        .iter()
        .filter_map(|(what, before)| {
            drop_of(
                &format!("{file}: {what}"),
                before,
                now.get(what).unwrap_or(&none),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn told(file: &str, before: &Value, now: &Value) -> Vec<String> {
        between(file, &before.to_string(), &now.to_string())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_drop_is_large_above_a_tenth_and_when_nothing_is_left() {
        assert!(is_large(100, 11));
        assert!(!is_large(100, 10));
        assert!(!is_large(5, 1));
        assert!(is_large(5, 2));
        assert!(is_large(1, 1));
        assert!(!is_large(0, 0));
        assert!(!is_large(10, 0));
    }

    #[test]
    fn a_small_kind_is_not_hidden_by_a_large_one() {
        let mut before = Map::new();
        for number in 0..500 {
            before.insert(
                format!("item_{number}"),
                json!({ "name": "A", "rank": "B" }),
            );
        }
        let mut now = before.clone();
        for id in ["1003", "1036"] {
            before.insert(id.to_owned(), json!({ "name": "A", "rank": "S" }));
            now.insert(id.to_owned(), json!({ "name": "A" }));
        }
        assert_eq!(
            told(NAMES_FILE, &before.into(), &now.into()),
            ["names.json: characters with rank: 2 of 2 are gone, 0 now (1003, 1036)"]
        );
    }

    #[test]
    fn new_ids_do_not_hide_lost_ones_and_letter_case_does_not_count() {
        let entries = |ids: &[&str]| -> Value {
            ids.iter()
                .map(|id| ((*id).to_owned(), json!({})))
                .collect::<Map<_, _>>()
                .into()
        };
        assert_eq!(
            told(
                NAMES_FILE,
                &entries(&["Lottery_A", "Lottery_B", "Lottery_C"]),
                &entries(&["lottery_a", "Lottery_X", "Lottery_Y", "Lottery_Z"])
            ),
            ["names.json: boards: 2 of 3 are gone, 4 now (Lottery_B, Lottery_C)"]
        );
    }

    #[test]
    fn a_first_run_and_added_entries_are_no_drop() {
        let one = json!({ "1036": { "name": "A" } });
        let two = json!({ "1036": { "name": "A" }, "1003": { "name": "B" } });
        assert!(told(NAMES_FILE, &one, &two).is_empty());
        assert!(between(NAMES_FILE, "", &one.to_string()).is_empty());
    }

    #[test]
    fn each_file_is_compared_by_what_it_holds() {
        let before = json!({ "WorldBoss_Boss1": { "name": "A" }, "Abyss_1": { "name": "A" },
            "Abyss_2": { "name": "A" }, "DLC_1": { "category": "A" } });
        let now = json!({ "Abyss_1": { "name": "A" }, "Abyss_2": { "name": "A" }, "DLC_1": {} });
        assert_eq!(
            told(INSTANCES_FILE, &before, &now),
            [
                "instances.json: instances with category: 1 of 1 are gone, 0 now (DLC_1)",
                "instances.json: world bosses: 1 of 1 are gone, 0 now (WorldBoss_Boss1)",
                "instances.json: world bosses with name: 1 of 1 are gone, 0 now (WorldBoss_Boss1)",
            ]
        );

        // Another number for the same effect is no loss.
        let before = json!({ "1": { "name": "GE_A", "ability": "B" } });
        assert_eq!(
            told(EFFECTS_FILE, &before, &json!({ "7": { "name": "GE_A" } })),
            ["effects.json: effects with ability: 1 of 1 are gone, 0 now (GE_A)"]
        );

        let before = json!({ "names": { "mon_1": "A" }, "spawners": { "a": "mon_1" } });
        assert_eq!(
            told(
                MONSTERS_FILE,
                &before,
                &json!({ "names": { "mon_1": "A" }, "spawners": {} })
            ),
            ["monsters.json: spawners: 1 of 1 are gone, 0 now (a)"]
        );

        assert_eq!(
            told(
                SOURCE_FILE,
                &json!({ "gameVersion": "1.6.6" }),
                &json!({ "gameVersion": null })
            ),
            ["source.json: the game version: 1 of 1 are gone, 0 now (gameVersion)"]
        );

        // The list of characters next to the pictures.
        assert_eq!(
            told(
                "characters.json",
                &json!({ "Zankou": { "id": "1036", "element": "Incantation" } }),
                &json!({ "Zankou": { "id": "1036", "element": null } })
            ),
            ["characters.json: entries with element: 1 of 1 are gone, 0 now (Zankou)"]
        );
    }

    #[test]
    fn kits_are_compared_down_to_their_texts() {
        let kits = |title: Value, formula: &str| {
            json!({
                "characters": { "1036": { "element": "Incantation", "terms": [],
                    "abilities": [{ "id": "GA_A", "parts": [{ "title": title, "text": "x" }],
                        "ratios": [{ "label": "a", "formula": formula, "effects": ["GE_A"] }] }] } },
                "reactions": [{ "name": "Nova", "elements": ["Cosmos"], "text": "x" }]
            })
        };
        assert_eq!(
            told(KITS_FILE, &kits(json!("T"), "{0}%"), &kits(Value::Null, "")),
            [
                "kits.json: abilities.parts.title: 1 of 1 are gone, 0 now (1036/GA_A/0)",
                "kits.json: abilities.ratios.formula: 1 of 1 are gone, 0 now (1036/GA_A/0)",
            ]
        );
    }
}
