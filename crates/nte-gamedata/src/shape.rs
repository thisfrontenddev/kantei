//! The shape of the game data the generator depends on, checked before
//! anything is read from it.
//!
//! The generator passes over what it cannot read: a row without a name is
//! normal, so a game update that renames `ItemName` would look like 2000
//! unnamed items, not like a mistake. This module lists every table and
//! field the generator reads, with the kind of value it expects ([`TABLES`]
//! and [`TEXTS`]), and [`check`] says all that does not fit at once.
//!
//! In the extracted tables every row carries every column, so a field has
//! to be there in every row. **When the generator learns to read another
//! field, add it here.** The tests of the reading modules hold them to that:
//! each generates from its made-up tables a second time after `prune` has
//! taken out every field that is not listed, and has to get the same.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde_json::{Map, Value};

use crate::{enum_value, read_json, rows, Error};

/// What a field has to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A text the game shows: a link by `Key` into the string table its
    /// `TableId` names (or a `Namespace`, for a few), or a fixed string.
    Text,
    /// An id or a name: any string.
    Id,
    /// One of the game's constants, by what its name starts with:
    /// `EItemQuality::ITEM_QUALITY_ORANGE` starts with `ITEM_QUALITY_`.
    Constant(&'static str),
    /// A whole number. Below zero is the game's "none".
    Number,
    /// A figure of the game's balance: a number, whole or not.
    Amount,
    /// A picture or a blueprint: an object with an `AssetPathName`.
    Asset,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => f.write_str("a game text (an object with a Key and a TableId)"),
            Self::Id => f.write_str("a string"),
            Self::Constant(prefix) => write!(f, "a constant {prefix}..."),
            Self::Number => f.write_str("a whole number"),
            Self::Amount => f.write_str("a number"),
            Self::Asset => f.write_str("an asset (an object with an AssetPathName)"),
        }
    }
}

impl Kind {
    fn fits(self, value: &Value) -> bool {
        match self {
            Self::Text => match value.get("Key") {
                Some(key) => {
                    let named = |field| value.get(field).is_some_and(Value::is_string);
                    key.is_string() && (named("TableId") || named("Namespace"))
                }
                None => value
                    .get("CultureInvariantString")
                    .is_some_and(|fixed| fixed.is_string() || fixed.is_null()),
            },
            Self::Id => value.is_string(),
            Self::Constant(prefix) => {
                enum_value(value).is_some_and(|name| name.starts_with(prefix))
            }
            Self::Number => value.is_i64() || value.is_u64(),
            Self::Amount => value.is_number(),
            Self::Asset => value.get("AssetPathName").is_some_and(Value::is_string),
        }
    }
}

/// Where a field has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    /// In every row, or in every item of the list it sits in, and that
    /// list is not empty in every row.
    Always,
    /// The same, but its list may be empty in every row.
    IfListed,
    /// In one row at least: the object it sits in differs by row, or is null.
    Somewhere,
}

/// A field: its path in a row, where `[]` stands for each item of a list.
type Field = (&'static str, Kind, Need);

use Kind::{Amount, Asset, Constant, Id, Number, Text};
use Need::{Always, IfListed, Somewhere};

/// Every data table the generator reads (a path under `DataTable`, without
/// `.json`) and the fields it reads there. No fields: only the row ids are
/// used.
const TABLES: [(&str, &[Field]); 20] = [
    (
        "Character/DT_Character",
        &[
            ("ItemName", Text, Always),
            ("ItemQuality", Constant("ITEM_QUALITY_"), Always),
            ("ItemIconBig", Asset, Always),
            (
                "ElementData.CharacterElementType",
                Constant("CHARACTER_ELEMENT_TYPE_"),
                Always,
            ),
        ],
    ),
    (
        "Fork/DT_ForkItemData",
        &[
            ("ItemName", Text, Always),
            ("ItemQuality", Constant("ITEM_QUALITY_"), Always),
        ],
    ),
    (
        "Inventory/DT_ItemConfig",
        &[
            ("ItemName", Text, Always),
            ("ItemQuality", Constant("ITEM_QUALITY_"), Always),
        ],
    ),
    ("Inventory/DT_ItemQuality", &[("QualityText", Text, Always)]),
    (
        "Monopoly/DT_MonopolyCellDataTable",
        &[("PoolDropDatas[].Key", Id, Always)],
    ),
    (
        "CloneSystem/CloneSystemDataTable",
        &[
            ("CloneName", Text, Always),
            ("CloneType", Constant(""), Always),
        ],
    ),
    (
        "CloneSystem/DT_CloneOverviewRow",
        &[
            ("TypeText", Text, Always),
            ("CloneType[]", Constant(""), Always),
        ],
    ),
    ("DT_GameplayEntrance", &[]),
    (
        "Character/DT_CharacterAbilityConfig",
        &[
            ("CharacterAbilityList[].Key", Id, Always),
            ("PassiveAbilityList[].Key", Id, Always),
            ("PeculiarityList[].Key", Id, IfListed),
            ("BeginningList[].Key", Id, IfListed),
            ("CommonList[].Key", Id, IfListed),
        ],
    ),
    (
        "Skill/DT_GameplayAbilityTipsData",
        &[
            ("Name", Text, Always),
            ("icon", Asset, Always),
            (
                "AbilityDescription[].AbilityDesType",
                Constant("ADT_"),
                Always,
            ),
            ("AbilityDescription[].DescriptionTitle", Text, Always),
            ("AbilityDescription[].Description", Text, Always),
            ("GALevelUpArray[].Desc", Text, Always),
            ("GALevelUpArray[].DescValue", Text, Always),
            // The formula where the language has no text for it.
            ("GALevelUpArray[].DescValue.SourceString", Id, Somewhere),
            // A figure that is no damage (a cooldown) has other fields.
            ("GALevelUpArray[].LevelUpData.DamageGEList[]", Id, Somewhere),
        ],
    ),
    (
        "NounsExplanation/DT_NounsExplanation",
        &[("Title", Text, Always), ("Explanation", Text, Always)],
    ),
    (
        "Reaction/DT_ReactionElementTypeData",
        &[
            ("ElementText", Text, Always),
            ("ActiveReactionImage", Asset, Always),
        ],
    ),
    (
        "Reaction/DT_ReactionDetailUIData",
        &[
            ("ReactionResultName", Text, Always),
            ("ReactionResultDesc", Text, Always),
            (
                "ReactionElementArray[]",
                Constant("CHARACTER_ELEMENT_TYPE_"),
                Always,
            ),
        ],
    ),
    (
        "Skill/Buffer/GameplayEffectTipsDataTable",
        &[
            ("icon", Asset, Always),
            ("GEParamName", Id, Always),
            ("Name", Text, Always),
            ("Desc", Text, Always),
            ("BuffType", Constant(""), Always),
        ],
    ),
    (
        "Skill/DT_GameplayEffectMappingData",
        &[("UniqueIndex", Number, Always)],
    ),
    (
        "Skill/DT_SkillDamageData",
        &[
            ("GAName", Id, Always),
            (
                "DamageSourceCategory",
                Constant("DAMAGE_SOURCE_CATEGORY_"),
                Always,
            ),
            ("DamageTypeEX", Constant("DAMAGE_TYPE_"), Always),
        ],
    ),
    (
        "DT_MonsterManualConfig",
        &[
            ("MonsterName", Text, Always),
            ("ArraySpawnerID[]", Id, Always),
        ],
    ),
    (
        "Monster/DT_AISpawnerRefreshConfigCollect",
        &[("SpawnerName", Id, Always)],
    ),
    (
        "CloneSystem/DT_CloneMonsterConfig",
        &[
            (
                "SpawnWaveEntriesOverride[].SpawnEntries[].AITemplate",
                Asset,
                Always,
            ),
            (
                "SpawnWaveEntriesOverride[].SpawnEntries[].Count",
                Number,
                Always,
            ),
        ],
    ),
    (
        "PackData/DT_MonsterPackData",
        &[("HPMaxBase", Amount, Always)],
    ),
];

/// The string tables the generator reads by key: the table, and how the
/// keys it looks for start and end, whatever their letter case.
const TEXTS: [(&str, &str, &str); 5] = [
    ("ST_Ui", "lottery_kachimingcheng_", ""),
    ("ST_AbyssBattle", "abyss_", "_name"),
    ("ST_ActorName", "boss_", "_name"),
    ("ST_ActorName", "mon_", "_name"),
    ("ST_Output", "worldboss_", "_drop"),
];

/// Most field names listed when nothing has a similar name.
const LISTED_FIELDS: usize = 12;
/// Most characters of a value shown in a message.
const SHOWN_CHARS: usize = 60;

/// One thing in the game data that is not as the generator expects it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The data table (`Character/DT_Character`) or `text table ST_Ui`.
    pub table: String,
    /// The field's path in a row, when one field is the matter.
    pub field: Option<String>,
    pub expected: String,
    pub found: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.table)?;
        if let Some(field) = &self.field {
            write!(f, ", field {field}")?;
        }
        write!(f, ": expected {}, found {}", self.expected, self.found)
    }
}

fn shown(value: &Value) -> String {
    match value {
        Value::Null => "nothing (null)".to_owned(),
        Value::Bool(flag) => format!("{flag}"),
        Value::Number(number) => format!("the number {number}"),
        Value::String(text) => {
            let mut short: String = text.chars().take(SHOWN_CHARS).collect();
            if short.len() < text.len() {
                short.push_str("...");
            }
            format!("the string {short:?}")
        }
        Value::Array(items) => format!("a list of {}", items.len()),
        Value::Object(fields) => {
            let names: BTreeSet<&str> = fields.keys().map(String::as_str).collect();
            format!("an object with {}", listed(&names))
        }
    }
}

fn listed(names: &BTreeSet<&str>) -> String {
    if names.is_empty() {
        return "no fields".to_owned();
    }
    let first: Vec<&str> = names.iter().take(LISTED_FIELDS).copied().collect();
    let more = names.len() - first.len();
    let rest = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!("the fields {}{rest}", first.join(", "))
}

/// How alike two names are, from 0 to 1: the share of letter pairs they
/// have in common.
fn likeness(a: &str, b: &str) -> f64 {
    let pairs = |name: &str| -> BTreeSet<(char, char)> {
        let lower = name.to_ascii_lowercase();
        lower.chars().zip(lower.chars().skip(1)).collect()
    };
    let (a, b) = (pairs(a), pairs(b));
    let total = a.len() + b.len();
    if total == 0 {
        return 0.0;
    }
    2.0 * a.intersection(&b).count() as f64 / total as f64
}

/// "no such field", with the names it may have now.
fn no_such_field(name: &str, others: &BTreeSet<String>) -> String {
    let mut alike: Vec<(f64, &str)> = others
        .iter()
        .map(|other| (likeness(name, other), other.as_str()))
        .filter(|(likeness, _)| *likeness >= 0.5)
        .collect();
    alike.sort_by(|a, b| b.0.total_cmp(&a.0));
    if alike.is_empty() {
        let names = others.iter().map(String::as_str).collect();
        return format!("no such field (there: {})", listed(&names));
    }
    let names: Vec<&str> = alike.iter().take(3).map(|&(_, name)| name).collect();
    format!("no such field (similar names there: {})", names.join(", "))
}

/// What went wrong at one path, over all rows.
#[derive(Default)]
struct Fault {
    expected: String,
    /// What was there instead, the first time; `None` when the field is missing.
    instead: Option<String>,
    /// The fields next to the missing one.
    beside: BTreeSet<String>,
    rows: BTreeSet<String>,
}

/// One field's walk through the rows of its table.
struct Walk<'a> {
    kind: Kind,
    need: Need,
    row: &'a str,
    /// Values found that fit.
    good: usize,
    faults: BTreeMap<String, Fault>,
}

impl<'a> Walk<'a> {
    fn fault(&mut self, path: &str, expected: String) -> &mut Fault {
        let fault = self.faults.entry(path.to_owned()).or_default();
        fault.expected = expected;
        fault.rows.insert(self.row.to_owned());
        fault
    }

    fn wrong(&mut self, path: &str, expected: String, value: &Value) {
        self.fault(path, expected)
            .instead
            .get_or_insert_with(|| shown(value));
    }

    /// Follows `rest`, the steps still to go, from `value`, which is at `path`.
    fn step(&mut self, value: &Value, path: &str, rest: &str) {
        if rest.is_empty() {
            if self.kind.fits(value) {
                self.good += 1;
            } else {
                self.wrong(path, self.kind.to_string(), value);
            }
        } else if let Some(rest) = rest.strip_prefix("[]") {
            let Value::Array(items) = value else {
                return self.wrong(path, "a list".to_owned(), value);
            };
            for item in items {
                self.step(item, &format!("{path}[]"), rest);
            }
        } else {
            let rest = rest.trim_start_matches('.');
            let end = rest.find(['.', '[']).unwrap_or(rest.len());
            let (name, rest) = rest.split_at(end);
            let Value::Object(fields) = value else {
                return self.wrong(path, format!("an object with {name}"), value);
            };
            let path = if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path}.{name}")
            };
            match fields.get(name) {
                Some(value) => self.step(value, &path, rest),
                None => {
                    let expected = match rest {
                        "" => self.kind.to_string(),
                        rest if rest.starts_with('[') => "a list".to_owned(),
                        _ => "an object".to_owned(),
                    };
                    self.fault(&path, expected)
                        .beside
                        .extend(fields.keys().cloned());
                }
            }
        }
    }

    fn problems(mut self, table: &str, field: &str, rows: usize) -> Vec<Problem> {
        if self.need == Somewhere && self.good > 0 {
            // Not there, or empty, where another row has it: normal.
            let empty = shown(&Value::Null);
            self.faults
                .retain(|_, fault| fault.instead.as_ref().is_some_and(|found| *found != empty));
        }
        if self.faults.is_empty() && self.good == 0 && self.need != IfListed {
            return vec![Problem {
                table: table.to_owned(),
                field: Some(field.to_owned()),
                expected: self.kind.to_string(),
                found: format!("only empty lists, in all {rows} rows"),
            }];
        }
        self.faults
            .into_iter()
            .map(|(path, fault)| {
                let name = path.rsplit('.').next().unwrap_or(&path);
                let found = fault
                    .instead
                    .unwrap_or_else(|| no_such_field(name, &fault.beside));
                Problem {
                    found: format!(
                        "{found}, in {} of {rows} rows (first: {})",
                        fault.rows.len(),
                        fault.rows.first().map_or("", String::as_str)
                    ),
                    table: table.to_owned(),
                    field: (!path.is_empty()).then_some(path),
                    expected: fault.expected,
                }
            })
            .collect()
    }
}

fn check_table(table: &str, rows: &Map<String, Value>, fields: &[Field]) -> Vec<Problem> {
    if rows.is_empty() {
        return vec![Problem {
            table: table.to_owned(),
            field: None,
            expected: "rows".to_owned(),
            found: "none".to_owned(),
        }];
    }
    let mut problems: Vec<Problem> = Vec::new();
    for &(field, kind, need) in fields {
        let mut walk = Walk {
            kind,
            need,
            row: "",
            good: 0,
            faults: BTreeMap::new(),
        };
        for (id, row) in rows {
            walk.row = id;
            walk.step(row, "", field);
        }
        for problem in walk.problems(table, field, rows.len()) {
            // Two fields of a lost list are one problem: the list.
            if !problems.iter().any(|known| known.field == problem.field) {
                problems.push(problem);
            }
        }
    }
    problems
}

/// Checks `Localization/<language>/game.json`: string tables of texts, and
/// the keys the generator looks for by name.
fn check_texts(assets: &Path, language: &str) -> Vec<Problem> {
    let file = format!("Localization/{language}/game.json");
    let unreadable = |found: String| {
        vec![Problem {
            table: file.clone(),
            field: None,
            expected: "an object of string tables".to_owned(),
            found,
        }]
    };
    let tables = match read_json(&assets.join(&file)) {
        Ok(Value::Object(tables)) => tables,
        Ok(other) => return unreadable(shown(&other)),
        Err(error) => return unreadable(why(&error)),
    };
    let problem = |table: &str, field: Option<&str>, expected: String, found: String| Problem {
        table: format!("text table {table}"),
        field: field.map(str::to_owned),
        expected,
        found,
    };
    let mut problems = Vec::new();
    for (table, texts) in &tables {
        match texts {
            Value::Object(texts) => {
                if let Some((key, text)) = texts.iter().find(|(_, text)| !text.is_string()) {
                    problems.push(problem(table, Some(key), Id.to_string(), shown(text)));
                }
            }
            // A note of the extraction, not a string table.
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
            Value::Array(_) => problems.push(problem(
                table,
                None,
                "an object of keys and texts".to_owned(),
                shown(texts),
            )),
        }
    }
    for (table, start, end) in TEXTS {
        let expected = format!("keys like {start}...{end}");
        match tables.get(table) {
            Some(Value::Object(texts)) => {
                let wanted = |key: &String| {
                    let key = key.to_ascii_lowercase();
                    key.starts_with(start) && key.ends_with(end)
                };
                if !texts.keys().any(wanted) {
                    let found = format!("none among its {} keys", texts.len());
                    problems.push(problem(table, None, expected, found));
                }
            }
            // Told above.
            Some(Value::Array(_)) => {}
            _ => problems.push(problem(table, None, expected, "no such table".to_owned())),
        }
    }
    problems
}

/// What is there instead of a file that can be read.
fn why(error: &Error) -> String {
    match error {
        Error::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            "no such file".to_owned()
        }
        Error::Io { source, .. } => format!("a file that cannot be read ({source})"),
        Error::Json { source, .. } => format!("a file that is not valid JSON ({source})"),
        Error::Shape { .. } | Error::Changed(_) => "a file without one".to_owned(),
    }
}

/// Checks everything the generator reads under `assets`, tables, pictures'
/// fields and the texts of `language`, and fails with all that does not
/// fit. Call it before generating anything.
pub fn check(assets: &Path, language: &str) -> Result<(), Error> {
    let root = assets.join("DataTable");
    if !root.is_dir() {
        return Err(Error::shape(
            &root,
            "no such folder; is this the extracted game data?",
        ));
    }
    let mut problems = Vec::new();
    for (table, fields) in TABLES {
        let path = root.join(format!("{table}.json"));
        match rows(&path) {
            Ok(rows) => problems.extend(check_table(table, &rows, fields)),
            Err(error) => problems.push(Problem {
                table: table.to_owned(),
                field: None,
                expected: "a data table with a Rows object".to_owned(),
                found: why(&error),
            }),
        }
    }
    problems.extend(check_texts(assets, language));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::Changed(problems))
    }
}

/// Takes everything out of the made-up tables under `assets` that is not in
/// [`TABLES`]. What the generator makes of them has to stay the same: a
/// difference is a field it reads that is not listed.
#[cfg(test)]
pub(crate) fn prune(assets: &Path) {
    use std::fs;

    fn keep(value: &Value, fields: &[(&str, Kind)]) -> Value {
        match value {
            Value::Array(items) => {
                let inside: Vec<_> = fields
                    .iter()
                    .filter_map(|&(path, kind)| Some((path.strip_prefix("[]")?, kind)))
                    .collect();
                items.iter().map(|item| keep(item, &inside)).collect()
            }
            Value::Object(object) => {
                let mut kept = Map::new();
                for (name, value) in object {
                    let inside: Vec<_> = fields
                        .iter()
                        .filter_map(|&(path, kind)| {
                            let path = path.trim_start_matches('.');
                            let end = path.find(['.', '[']).unwrap_or(path.len());
                            (path[..end] == **name).then_some((&path[end..], kind))
                        })
                        .collect();
                    let own = fields.iter().any(|&(path, kind)| {
                        path.is_empty()
                            && match kind {
                                Text => matches!(
                                    name.as_str(),
                                    "Key" | "TableId" | "Namespace" | "CultureInvariantString"
                                ),
                                Asset => name == "AssetPathName",
                                Id | Constant(_) | Number | Amount => false,
                            }
                    });
                    if own {
                        kept.insert(name.clone(), value.clone());
                    } else if !inside.is_empty() {
                        kept.insert(name.clone(), keep(value, &inside));
                    }
                }
                Value::Object(kept)
            }
            other => other.clone(),
        }
    }

    let tables = crate::survey::find(assets, "").unwrap();
    assert!(!tables.is_empty());
    for found in tables {
        let (table, fields) = TABLES
            .iter()
            .find(|(table, _)| *table == found.table)
            .unwrap_or_else(|| panic!("{} is not listed in shape::TABLES", found.table));
        let fields: Vec<_> = fields.iter().map(|&(path, kind, _)| (path, kind)).collect();
        let path = assets.join("DataTable").join(format!("{table}.json"));
        let pruned: Map<String, Value> = rows(&path)
            .unwrap()
            .iter()
            .map(|(id, row)| (id.clone(), keep(row, &fields)))
            .collect();
        let file = serde_json::json!([{ "Rows": pruned }]);
        fs::write(path, file.to_string()).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    fn write(root: &Path, relative: &str, value: &Value) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value.to_string()).unwrap();
    }

    fn write_table(root: &Path, table: &str, rows: Value) {
        write(
            root,
            &format!("DataTable/{table}.json"),
            &json!([{ "Rows": rows }]),
        );
    }

    /// Puts `leaf` at `path` in `row`, with one item in each list.
    fn put(row: &mut Value, path: &str, leaf: Value) {
        if path.is_empty() {
            *row = leaf;
        } else if let Some(rest) = path.strip_prefix("[]") {
            if !row.is_array() {
                *row = json!([null]);
            }
            put(&mut row[0], rest, leaf);
        } else {
            let path = path.trim_start_matches('.');
            let end = path.find(['.', '[']).unwrap_or(path.len());
            let (name, rest) = path.split_at(end);
            put(&mut row[name], rest, leaf);
        }
    }

    fn good_row(fields: &[Field]) -> Value {
        let mut row = json!({});
        for &(path, kind, _) in fields {
            let leaf = match kind {
                Text => json!({ "TableId": "/Game/Text/ST.ST", "Key": "a" }),
                Id => json!("GA_A"),
                Constant(prefix) => json!(format!("EKind::{prefix}A")),
                Number => json!(3),
                Amount => json!(1.5),
                Asset => json!({ "AssetPathName": "/Game/UI/A.A" }),
            };
            put(&mut row, path, leaf);
        }
        row
    }

    fn good_texts() -> Value {
        json!({
            "ST_Ui": { "Lottery_Kachimingcheng_a": "A" },
            "ST_AbyssBattle": { "Abyss_1_name": "A" },
            "ST_ActorName": { "boss_1_name": "A", "mon_1_Name": "B" },
            "ST_Output": { "worldboss_1_drop": "A" }
        })
    }

    /// A folder with every table as it should be, two rows each.
    fn assets(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("nte-shape-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (table, fields) in TABLES {
            let row = good_row(fields);
            write_table(&root, table, json!({ "1": row, "2": row }));
        }
        write(&root, "Localization/en/game.json", &good_texts());
        root
    }

    /// The good rows of `table`, changed by `change` in both rows.
    fn changed(table: &str, change: impl Fn(&mut Map<String, Value>)) -> Value {
        let (_, fields) = TABLES.iter().find(|(name, _)| *name == table).unwrap();
        let mut row = good_row(fields);
        change(row.as_object_mut().unwrap());
        json!({ "1": row, "2": row })
    }

    /// What `check` says when `table` holds `rows` instead.
    fn told(name: &str, table: &str, rows: Value) -> Vec<String> {
        let root = assets(name);
        write_table(&root, table, rows);
        let told = problems(&root);
        fs::remove_dir_all(root).ok();
        told
    }

    fn problems(root: &Path) -> Vec<String> {
        match check(root, "en") {
            Ok(()) => Vec::new(),
            Err(Error::Changed(problems)) => problems.iter().map(ToString::to_string).collect(),
            Err(other) => panic!("{other}"),
        }
    }

    #[test]
    fn data_in_the_expected_shape_passes() {
        let root = assets("good");
        assert_eq!(problems(&root), Vec::<String>::new());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_missing_field_is_named_with_what_is_there() {
        let rows = changed("Skill/DT_GameplayEffectMappingData", |row| {
            row.clear();
            row.insert("Tag".to_owned(), json!("x"));
        });
        assert_eq!(
            told("missing", "Skill/DT_GameplayEffectMappingData", rows),
            [
                "Skill/DT_GameplayEffectMappingData, field UniqueIndex: expected a whole number, \
              found no such field (there: the fields Tag), in 2 of 2 rows (first: 1)"
            ]
        );
    }

    #[test]
    fn a_renamed_field_is_told_with_its_likely_new_name() {
        let rows = changed("Character/DT_Character", |row| {
            let name = row.remove("ItemName").unwrap();
            row.insert("ItemDisplayName".to_owned(), name);
        });
        assert_eq!(
            told("renamed", "Character/DT_Character", rows),
            [
                "Character/DT_Character, field ItemName: expected a game text (an object with a \
              Key and a TableId), found no such field (similar names there: ItemDisplayName), in 2 of 2 rows \
              (first: 1)"
            ]
        );
    }

    #[test]
    fn a_changed_kind_is_told_with_the_value_found() {
        let rows = changed("Skill/DT_GameplayEffectMappingData", |row| {
            row.insert("UniqueIndex".to_owned(), json!("5253"));
        });
        assert_eq!(
            told("kind", "Skill/DT_GameplayEffectMappingData", rows),
            [
                "Skill/DT_GameplayEffectMappingData, field UniqueIndex: expected a whole number, \
              found the string \"5253\", in 2 of 2 rows (first: 1)"
            ]
        );
        // The game's constants are held to their names.
        let rows = changed("Fork/DT_ForkItemData", |row| {
            row.insert("ItemQuality".to_owned(), json!("EItemRarity::RARITY_5"));
        });
        assert_eq!(
            told("constant", "Fork/DT_ForkItemData", rows),
            [
                "Fork/DT_ForkItemData, field ItemQuality: expected a constant ITEM_QUALITY_..., \
              found the string \"EItemRarity::RARITY_5\", in 2 of 2 rows (first: 1)"
            ]
        );
        // A text link without its Key resolves to nothing.
        let rows = changed("Fork/DT_ForkItemData", |row| {
            row.insert("ItemName".to_owned(), json!({ "TextId": "a" }));
        });
        assert_eq!(
            told("text", "Fork/DT_ForkItemData", rows),
            [
                "Fork/DT_ForkItemData, field ItemName: expected a game text (an object with a \
              Key and a TableId), found an object with the fields TextId, in 2 of 2 rows (first: 1)"
            ]
        );
    }

    #[test]
    fn one_bad_row_is_enough() {
        let table = "Skill/DT_GameplayEffectMappingData";
        let rows = json!({ "1": { "UniqueIndex": 3 }, "2": { "UniqueIndex": 1.5 } });
        assert_eq!(
            told("one-row", table, rows),
            [format!(
                "{table}, field UniqueIndex: expected a whole number, found the number 1.5, \
                 in 1 of 2 rows (first: 2)"
            )]
        );
    }

    #[test]
    fn a_text_needs_what_names_its_string_table() {
        let table = "Fork/DT_ForkItemData";
        let with = |name: Value| {
            changed(table, move |row| {
                row.insert("ItemName".to_owned(), name.clone());
            })
        };
        let lost = with(json!({ "Table": "/Game/Text/ST.ST", "Key": "a" }));
        assert!(told("table-id", table, lost)[0]
            .contains("expected a game text (an object with a Key and a TableId), found an object with the fields Key, Table,"));
        let few = with(json!({ "Namespace": "", "Key": "a" }));
        assert_eq!(told("namespace", table, few), Vec::<String>::new());
    }

    #[test]
    fn a_source_text_lost_everywhere_is_told() {
        let table = "Skill/DT_GameplayAbilityTipsData";
        let rows = changed(table, |row| {
            let value = &mut row["GALevelUpArray"][0]["DescValue"];
            value.as_object_mut().unwrap().remove("SourceString");
        });
        let told = told("source", table, rows);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("field GALevelUpArray[].DescValue.SourceString: expected a string, found no such field"), "{told:?}");
    }

    #[test]
    fn an_unreadable_file_is_told_with_the_others_and_a_note_is_passed_over() {
        let root = assets("unreadable");
        fs::write(root.join("DataTable/DT_GameplayEntrance.json"), "<<<<").unwrap();
        fs::write(root.join("Localization/en/game.json"), "").unwrap();
        let told = problems(&root);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].starts_with("DT_GameplayEntrance: expected a data table with a Rows object, found a file that is not valid JSON"));
        assert!(told[1].starts_with("Localization/en/game.json: expected an object of string tables, found a file that is not valid JSON"));
        fs::remove_dir_all(root).ok();

        let root = assets("note");
        let mut texts = good_texts();
        texts["_exported"] = json!("1.7.0");
        write(&root, "Localization/en/game.json", &texts);
        assert_eq!(problems(&root), Vec::<String>::new());
        texts["ST_Ui"] = json!("moved");
        write(&root, "Localization/en/game.json", &texts);
        assert_eq!(problems(&root), ["text table ST_Ui: expected keys like lottery_kachimingcheng_..., found no such table"]);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_lost_list_is_one_problem_not_one_per_field() {
        let table = "Skill/DT_GameplayAbilityTipsData";
        let rows = changed(table, |row| {
            let list = row.remove("AbilityDescription").unwrap();
            row.insert("AbilityDescriptions".to_owned(), list);
        });
        let told = told("list", table, rows);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].starts_with(&format!(
                "{table}, field AbilityDescription: expected a list, found no such field \
                 (similar names there: AbilityDescriptions)"
            )),
            "{told:?}"
        );
    }

    #[test]
    fn empty_lists_and_fields_that_differ_by_row_are_allowed_where_they_are_normal() {
        let table = "Skill/DT_GameplayAbilityTipsData";
        let good = changed(table, |_| {})["1"].clone();
        let mut cooldown = good.clone();
        cooldown["GALevelUpArray"][0]["LevelUpData"] = json!({ "SkillCDName": "GA_A" });
        cooldown["AbilityDescription"] = json!([]);
        let rows = json!({ "1": good, "2": cooldown });
        assert_eq!(told("normal", table, rows), Vec::<String>::new());
        let mut none = good.clone();
        none["GALevelUpArray"][0]["LevelUpData"] = Value::Null;
        let rows = json!({ "1": good, "2": none });
        assert_eq!(told("null", table, rows), Vec::<String>::new());

        // In no row at all, it is a problem.
        let rows = json!({ "1": cooldown });
        let told_of = told("never", table, rows);
        assert_eq!(told_of.len(), 4, "{told_of:?}");
        assert!(told_of[0].contains("found only empty lists, in all 1 rows"));
        assert!(told_of[3].contains("field GALevelUpArray[].LevelUpData.DamageGEList"));

        // Two of a character's lists are empty for everyone today.
        let table = "Character/DT_CharacterAbilityConfig";
        let rows = changed(table, |row| {
            row.insert("BeginningList".to_owned(), json!([]));
        });
        assert_eq!(told("if-listed", table, rows), Vec::<String>::new());
    }

    #[test]
    fn lost_tables_and_text_keys_are_all_told_at_once() {
        let root = assets("lost");
        fs::remove_file(root.join("DataTable/DT_GameplayEntrance.json")).unwrap();
        write_table(&root, "PackData/DT_MonsterPackData", json!({}));
        write(
            &root,
            "DataTable/DT_MonsterManualConfig.json",
            &json!([{ "Lines": {} }]),
        );
        let mut texts = good_texts();
        texts["ST_Ui"] = json!({ "Board_a": "A", "b": 3 });
        texts.as_object_mut().unwrap().remove("ST_Output");
        write(&root, "Localization/en/game.json", &texts);
        assert_eq!(
            problems(&root),
            [
                "DT_GameplayEntrance: expected a data table with a Rows object, found no such file",
                "DT_MonsterManualConfig: expected a data table with a Rows object, found a file without one",
                "PackData/DT_MonsterPackData: expected rows, found none",
                "text table ST_Ui, field b: expected a string, found the number 3",
                "text table ST_Ui: expected keys like lottery_kachimingcheng_..., found none among its 2 keys",
                "text table ST_Output: expected keys like worldboss_..._drop, found no such table",
            ]
        );
        fs::remove_dir_all(root).ok();
    }
}
