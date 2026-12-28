//! Large drops: what a run found much less of than the run before.
//!
//! A game update adds. When the shape of the data is right but its values
//! are not (ids written another way, texts gone, pictures moved), the
//! generated files get shorter and nothing else says so. The files on disk
//! hold what the last run found, so they are what a new run is compared
//! with.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

use crate::kits::KITS_FILE;
use crate::monsters::MONSTERS_FILE;
use crate::{NAMES_FILE, SOURCE_FILE};

/// Something found much less often than before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drop {
    /// `names.json: boards`.
    pub what: String,
    pub before: usize,
    pub now: usize,
}

impl fmt::Display for Drop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} went from {} to {}", self.what, self.before, self.now)
    }
}

/// Whether going from `before` to `now` is a large drop: all of them, or
/// more than one and more than a tenth.
pub fn is_large(before: usize, now: usize) -> bool {
    let lost = before.saturating_sub(now);
    lost > 0 && (now == 0 || (lost > 1 && lost * 10 > before))
}

type Counts = BTreeMap<String, usize>;

fn add(counts: &mut Counts, what: impl Into<String>, number: usize) {
    *counts.entry(what.into()).or_default() += number;
}

/// Which kind of thing an id of `names.json` names.
fn name_kind(id: &str) -> &'static str {
    let lower = id.to_ascii_lowercase();
    if lower.bytes().all(|byte| byte.is_ascii_digit()) {
        "characters"
    } else if lower.starts_with("fork_") {
        "arcs"
    } else if lower.starts_with("lottery_") {
        "boards"
    } else {
        "items"
    }
}

/// How many of each thing a list or an entry inside `kits.json` holds:
/// lists by their items, texts by being there.
fn count_inside(counts: &mut Counts, name: &str, value: &Value) {
    match value {
        Value::Array(items) => {
            add(counts, name, items.len());
            for fields in items.iter().filter_map(Value::as_object) {
                for (field, value) in fields {
                    count_inside(counts, &format!("{name}.{field}"), value);
                }
            }
        }
        Value::String(text) if !text.is_empty() => add(counts, name, 1),
        _ => {}
    }
}

/// What a generated file holds, counted. Nothing for a file that is not
/// there yet.
fn counts(file: &str, text: &str) -> Counts {
    let mut counts = Counts::new();
    let Ok(Value::Object(entries)) = serde_json::from_str(text) else {
        return counts;
    };
    match file {
        SOURCE_FILE => {}
        MONSTERS_FILE => {
            for (map, entries) in &entries {
                add(
                    &mut counts,
                    map,
                    entries.as_object().map_or(0, |map| map.len()),
                );
            }
        }
        KITS_FILE => {
            let characters = entries.get("characters").and_then(Value::as_object);
            for kit in characters.into_iter().flat_map(|all| all.values()) {
                add(&mut counts, "characters", 1);
                for (field, value) in kit.as_object().into_iter().flatten() {
                    count_inside(&mut counts, field, value);
                }
            }
            if let Some(reactions) = entries.get("reactions") {
                count_inside(&mut counts, "reactions", reactions);
            }
        }
        _ => {
            for (id, entry) in &entries {
                let kind = if file == NAMES_FILE {
                    name_kind(id)
                } else {
                    "entries"
                };
                add(&mut counts, kind, 1);
                for field in entry.as_object().into_iter().flat_map(|entry| entry.keys()) {
                    add(&mut counts, format!("entries with {field}"), 1);
                }
            }
        }
    }
    counts
}

/// The large drops between a generated file as it is on disk and as this
/// run makes it.
pub fn between(file: &str, before: &str, now: &str) -> Vec<Drop> {
    let now = counts(file, now);
    counts(file, before)
        .into_iter()
        .filter_map(|(what, before)| {
            let now = now.get(&what).copied().unwrap_or(0);
            is_large(before, now).then(|| Drop {
                what: format!("{file}: {what}"),
                before,
                now,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::effects::EFFECTS_FILE;

    fn told(file: &str, before: &Value, now: &Value) -> Vec<String> {
        between(file, &before.to_string(), &now.to_string())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_drop_is_large_from_a_tenth_on_and_when_nothing_is_left() {
        assert!(is_large(100, 89));
        assert!(!is_large(100, 90));
        assert!(!is_large(5, 4));
        assert!(is_large(5, 3));
        assert!(is_large(1, 0));
        assert!(!is_large(0, 0));
        assert!(!is_large(10, 20));
    }

    #[test]
    fn lost_names_and_ranks_are_told_by_kind() {
        let entry = json!({ "name": "A", "rank": "S" });
        let board = json!({ "name": "A" });
        let before = json!({ "1036": entry, "1003": entry, "fork_a": entry,
            "Lottery_A": board, "Lottery_B": board, "dice": entry });
        let now = json!({ "1036": board, "1003": board, "fork_a": board, "dice": board });
        assert_eq!(
            told(NAMES_FILE, &before, &now),
            [
                "names.json: boards went from 2 to 0",
                "names.json: entries with name went from 6 to 4",
                "names.json: entries with rank went from 4 to 0",
            ]
        );
        assert!(told(NAMES_FILE, &now, &before).is_empty());
        // The first run has nothing to compare with.
        assert!(between(NAMES_FILE, "", &now.to_string()).is_empty());
    }

    #[test]
    fn lost_values_inside_the_other_files_are_told() {
        let before = json!({ "1": { "name": "A", "ability": "B" } });
        let now = json!({ "1": { "name": "A" } });
        assert_eq!(
            told(EFFECTS_FILE, &before, &now),
            ["effects.json: entries with ability went from 1 to 0"]
        );

        let kits = |parts: Value, element: Value| {
            json!({ "characters": { "1036": { "element": element, "terms": [],
                "abilities": [{ "id": "GA_A", "parts": parts, "ratios": [] }] } },
                "reactions": [{ "name": "Nova", "elements": ["Cosmos"], "text": "x" }] })
        };
        assert_eq!(
            told(
                KITS_FILE,
                &kits(json!([{ "title": null, "text": "x" }]), json!("Cosmos")),
                &kits(json!([]), Value::Null)
            ),
            [
                "kits.json: abilities.parts went from 1 to 0",
                "kits.json: abilities.parts.text went from 1 to 0",
                "kits.json: element went from 1 to 0",
            ]
        );

        let before =
            json!({ "names": { "mon_1": "A" }, "spawners": { "a": "mon_1", "b": "mon_1" } });
        let now = json!({ "names": { "mon_1": "A" }, "spawners": {} });
        assert_eq!(
            told(MONSTERS_FILE, &before, &now),
            ["monsters.json: spawners went from 2 to 0"]
        );
    }
}
