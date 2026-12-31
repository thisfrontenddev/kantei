//! Fights outlive the version that stored them: a record of each shape the
//! database has held still opens, with everything that was in it.
//!
//! The records are made up. When a field is added to a record, today's shape
//! becomes one more older shape here: copy it, then add the field to
//! [`today`]. The older ones are never edited.

use std::fs;
use std::path::PathBuf;

use nte_engine::{Engine, EngineConfig};
use nte_store::{NewFight, Store};
use serde_json::{json, Value};

/// The first shape stored in the database.
fn first() -> (Value, Value) {
    let summary = json!({
        "index": 4, "startedAtUs": 10_000_000, "endedAtUs": 14_000_000,
        "place": { "kind": "instance", "id": "Sample_001", "name": "Sample place",
                   "category": "Console", "level": 6 },
        "hits": 2, "damage": 5_000,
        "dealt": [{ "name": "Zankou", "damage": 5_000, "hits": 2 }],
        "pausedUs": 1_500_000, "pausedSinceUs": 13_900_000,
        "video": "fight-1.mkv", "dropped": 3,
        "enemies": [{ "name": "Sample Boss", "damage": 5_000, "hits": 2, "defeated": true }]
    });
    let entries = json!([
        { "atUs": 9_000_000, "kind": "input", "key": "LMB", "action": "Basic attack",
          "heldUs": 600_000 },
        { "atUs": 9_100_000, "kind": "skill", "part": 9_000, "character": "Zankou",
          "section": "Branch1", "abilityId": 100, "ability": "GA_Sample" },
        { "atUs": 10_000_000, "kind": "hit", "attacker": "Zankou", "reportedBy": "Nitsa",
          "target": "Sample Boss", "damage": 5_000, "effect": "GE_Sample_Damage",
          "dealtBy": "Flickering Shadow", "after": "Branch1", "defeated": true,
          "byPlayer": true },
        { "atUs": 11_000_000, "kind": "interface", "shown": true }
    ]);
    (summary, entries)
}

/// Then the start of the rate's clock was kept.
fn with_the_first_hit() -> (Value, Value) {
    let (mut summary, entries) = first();
    summary["firstHitUs"] = 10_200_000.into();
    summary["pausedBeforeHitUs"] = 200_000.into();
    (summary, entries)
}

/// Then critical hits and Break data.
fn with_rolls_and_breaks() -> (Value, Value) {
    let (summary, mut entries) = with_the_first_hit();
    entries[2]["critical"] = true.into();
    entries[2]["breakBar"] =
        json!({ "taken": 1.5, "hits": 2, "left": 30.5, "max": 40.0, "emptied": true });
    (summary, entries)
}

/// Then the ability and the element of a hit.
fn with_the_ability_and_element() -> (Value, Value) {
    let (summary, mut entries) = with_rolls_and_breaks();
    entries[2]["ability"] = "GA_Sample_Branch".into();
    entries[2]["element"] = 4.into();
    (summary, entries)
}

/// The shape of today: also the end of the rate's clock.
fn today() -> (Value, Value) {
    let (mut summary, entries) = with_the_ability_and_element();
    summary["lastHitUs"] = 10_200_000.into();
    summary["pausedAfterHitUs"] = 300_000.into();
    (summary, entries)
}

/// What `whole` has and `part` lacks or tells differently, by its path.
fn lost(path: &str, whole: &Value, part: &Value, found: &mut Vec<String>) {
    match (whole, part) {
        (Value::Object(fields), Value::Object(others)) => {
            for (name, value) in fields {
                let path = format!("{path}.{name}");
                match others.get(name) {
                    Some(other) => lost(&path, value, other, found),
                    None => found.push(format!("{path} is missing")),
                }
            }
        }
        (Value::Array(items), Value::Array(others)) if items.len() == others.len() => {
            for (index, (item, other)) in items.iter().zip(others).enumerate() {
                lost(&format!("{path}[{index}]"), item, other, found);
            }
        }
        _ if whole == part => {}
        _ => found.push(format!("{path} was {whole} and is {part}")),
    }
}

/// The fields of a type in the pages' `wire.ts`, or of one kind of it. That
/// file is checked against the Rust types by the desktop app's tests.
fn fields_of(declared: &str) -> Vec<String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/desktop/src/lib/wire.ts"
    );
    let text = fs::read_to_string(path).unwrap();
    let (name, kind) = declared.split_once(' ').unwrap_or((declared, ""));
    let (mut in_type, mut now) = (false, String::new());
    let mut fields = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("export type ") {
            in_type = rest.starts_with(&format!("{name} "));
            now.clear();
        } else if let Some(rest) = line.strip_prefix("\"kind\": \"") {
            now = rest.split('"').next().unwrap_or_default().to_owned();
        } else if let Some((field, _)) = line.split_once(": ") {
            let field = field.trim_end_matches('?');
            let is_name = field.chars().all(char::is_alphanumeric);
            // A field before any kind is one of them all.
            if in_type && is_name && (now.is_empty() || now == kind) {
                fields.push(field.to_owned());
            }
        }
    }
    fields
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let name = format!("nte-stored-fights-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Store one record as that version did, and open it through the engine: the
/// summary from the list, and the timeline.
fn opened(name: &str, (summary, entries): &(Value, Value)) -> (Value, Value) {
    let directory = TempDir::new(name);
    let store = Store::open(&directory.0.join("companion.sqlite")).unwrap();
    // The capture file is gone, as it may well be for an old fight.
    let session = store.create_session(1, "gone.pcap").unwrap();
    let fight = NewFight {
        started_at_us: summary["startedAtUs"].as_i64().unwrap(),
        ended_at_us: summary["endedAtUs"].as_i64(),
        session_id: Some(session),
        summary: summary.to_string(),
        entries: entries.to_string(),
    };
    assert!(store.add_fight(&fight, 1).unwrap());
    let engine = Engine::new(EngineConfig::new(directory.0.clone())).unwrap();

    let listed = match engine.fights(10, None) {
        Ok(list) => list.unwrap().fights.remove(0),
        Err(error) => panic!("the list with a fight of the shape `{name}`: {error}"),
    };
    let detail = match engine.fight(listed.id) {
        Ok(detail) => detail,
        Err(error) => panic!("a fight of the shape `{name}`: {error}"),
    };
    assert_eq!(detail.stored, listed);
    // Reading it again gets as far as the capture: the record is understood.
    let report = engine.reread_fights(None).unwrap();
    let reason = &report.failed[0].reason;
    assert!(
        reason.starts_with("its capture could not be read"),
        "{name}: {reason}"
    );
    // Through text, as the page gets it.
    let sent = |text: Result<String, _>| serde_json::from_str(&text.unwrap()).unwrap();
    (
        sent(serde_json::to_string(&listed.fight)),
        sent(serde_json::to_string(&detail.entries)),
    )
}

#[test]
fn a_fight_of_every_older_shape_opens_with_all_it_holds() {
    let shapes = [
        ("first", first()),
        ("with the first hit", with_the_first_hit()),
        ("with rolls and breaks", with_rolls_and_breaks()),
        (
            "with the ability and element",
            with_the_ability_and_element(),
        ),
        ("today", today()),
    ];
    for (name, stored) in shapes {
        let sent = opened(name, &stored);
        let mut found = Vec::new();
        lost("summary", &stored.0, &sent.0, &mut found);
        lost("entries", &stored.1, &sent.1, &mut found);
        assert!(
            found.is_empty(),
            "a fight stored in the shape `{name}` loses data. A renamed field needs \
             `#[serde(alias)]` with its old name:\n  {}",
            found.join("\n  ")
        );
    }
}

/// What a record does not say stays unsaid: the page tells "not critical"
/// from "not known" by it.
#[test]
fn what_an_old_fight_lacks_is_not_made_up() {
    let (_, entries) = opened("lacks", &first());
    for field in ["critical", "breakBar", "ability", "element"] {
        assert_eq!(entries[2].get(field), None, "{field}");
    }
}

/// The clock of damage per second is not a fact of the fight but a reading
/// of its timeline: an old fight gets it when the app first lists it. With
/// its first lines lost, the clock runs from the fight's start; its end is
/// still the last hit, with the hide after it (the interface's return at
/// 11 s, 1 s after the hit) kept apart.
#[test]
fn an_old_fight_gets_the_clock_of_its_rate_from_its_timeline() {
    let (summary, _) = opened("clock", &first());
    assert_eq!(summary["firstHitUs"], 10_000_000);
    assert_eq!(summary["pausedBeforeHitUs"], 0);
    assert_eq!(summary["lastHitUs"], 10_000_000);
    assert_eq!(summary["pausedAfterHitUs"], 1_000_000);
    // A start that was kept stays; only the end is added.
    let (summary, _) = opened("end", &with_the_first_hit());
    assert_eq!(summary["firstHitUs"], 10_200_000);
    assert_eq!(summary["pausedBeforeHitUs"], 200_000);
    assert_eq!(summary["lastHitUs"], 10_000_000);
}

#[test]
fn todays_shape_is_the_whole_shape() {
    let stored = today();
    let sent = opened("whole", &stored);
    let mut found = Vec::new();
    lost("summary", &sent.0, &stored.0, &mut found);
    lost("entries", &sent.1, &stored.1, &mut found);
    // A field that is left out when empty is missing on both sides above, so
    // the types the pages are given are gone through as well.
    let (summary, entries) = &stored;
    let bar = &entries[2]["breakBar"];
    for (declared, sample) in [
        ("FightSummary", summary),
        ("Dealt", &summary["dealt"][0]),
        ("EnemyTaken", &summary["enemies"][0]),
        ("BreakTaken", bar),
        ("FightEntry input", &entries[0]),
        ("FightEntry skill", &entries[1]),
        ("FightEntry hit", &entries[2]),
        ("FightEntry interface", &entries[3]),
        ("Place instance", &summary["place"]),
    ] {
        let fields = fields_of(declared);
        assert!(!fields.is_empty(), "wire.ts has no {declared}");
        for field in fields {
            if sample.get(&field).is_none() {
                found.push(format!("{declared}.{field} is missing"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "records have a field `today()` does not know. Keep the shape of now as an \
         older one, then add the field to `today()`:\n  {}",
        found.join("\n  ")
    );
}
