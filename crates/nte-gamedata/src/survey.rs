//! Looking around the extracted game data, to find which table holds a
//! value before the generator is taught to read it.
//!
//! Three questions, each answered in a few lines: which data tables have a
//! name like this ([`find`]), what is in this table ([`describe`], or one
//! whole row of it with [`row`]), and which texts mention this
//! ([`find_text`]). Nothing here writes anything.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::{read_json, rows, Error, Localization};

/// Most characters of a value shown in a description.
const SAMPLE_CHARS: usize = 90;

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: path.display().to_string(),
        source,
    }
}

fn walk(root: &Path, directory: &Path, found: &mut Vec<(String, u64)>) -> Result<(), Error> {
    for entry in fs::read_dir(directory).map_err(|e| io(directory, e))? {
        let entry = entry.map_err(|e| io(directory, e))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| io(&path, e))?;
        if kind.is_dir() {
            walk(root, &path, found)?;
        } else if path.extension().is_some_and(|ext| ext == "json") {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = entry.metadata().map_err(|e| io(&path, e))?.len();
            found.push((relative, bytes));
        }
    }
    Ok(())
}

/// A data table found by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its path under `DataTable`, without `.json`: what [`describe`] takes.
    pub table: String,
    pub bytes: u64,
}

/// The data tables whose path has every word of `words`, whatever the
/// letter case, by path. No words finds them all.
pub fn find(assets: &Path, words: &str) -> Result<Vec<Found>, Error> {
    let root = assets.join("DataTable");
    let mut all = Vec::new();
    walk(&root, &root, &mut all)?;
    let words: Vec<String> = words
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let mut found: Vec<Found> = all
        .into_iter()
        .filter(|(table, _)| {
            let lower = table.to_ascii_lowercase();
            words.iter().all(|word| lower.contains(word))
        })
        .map(|(table, bytes)| Found { table, bytes })
        .collect();
    found.sort_by(|a, b| a.table.cmp(&b.table));
    Ok(found)
}

/// One column of a data table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// How many rows have it.
    pub rows: usize,
    /// The first value that says something, shortened.
    pub sample: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub rows: usize,
    /// The first row ids.
    pub ids: Vec<String>,
    pub columns: Vec<Column>,
}

fn shorten(text: &str) -> String {
    let flat = text.replace(['\n', '\r'], " ");
    if flat.chars().count() <= SAMPLE_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(SAMPLE_CHARS).collect();
    format!("{cut}…")
}

/// A value in a few words; a text field as the text it stands for.
fn sample(value: &Value, text: &Localization) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(string) => shorten(string),
        Value::Array(items) => match items.first() {
            Some(first) => format!("[{}] {}", items.len(), sample(first, text)),
            None => String::new(),
        },
        Value::Object(fields) => {
            if let Some(key) = fields.get("Key").and_then(Value::as_str) {
                return match text.text(value) {
                    Some(found) => shorten(&format!("\"{found}\" (text {key})")),
                    None => format!("(text {key}, not in this language)"),
                };
            }
            let keys: Vec<&str> = fields.keys().map(String::as_str).collect();
            shorten(&format!("{{{}}}", keys.join(", ")))
        }
        other => other.to_string(),
    }
}

/// Whether a sample says nothing: empty, zero, `None`.
fn is_blank(sample: &str) -> bool {
    matches!(sample, "" | "0" | "0.0" | "false" | "None" | "{}")
}

/// What columns `table` (a path under `DataTable`, without `.json`) has.
pub fn describe(assets: &Path, table: &str, language: &str) -> Result<Description, Error> {
    let text = Localization::load(assets, language)?;
    let path = assets.join("DataTable").join(format!("{table}.json"));
    let rows = rows(&path)?;
    let mut columns: BTreeMap<String, Column> = BTreeMap::new();
    for row in rows.values() {
        let Value::Object(fields) = row else { continue };
        for (name, value) in fields {
            let shown = sample(value, &text);
            let column = columns.entry(name.clone()).or_insert_with(|| Column {
                name: name.clone(),
                rows: 0,
                sample: String::new(),
            });
            column.rows += 1;
            if is_blank(&column.sample) && !is_blank(&shown) {
                column.sample = shown;
            }
        }
    }
    Ok(Description {
        rows: rows.len(),
        ids: rows.keys().take(12).cloned().collect(),
        columns: columns.into_values().collect(),
    })
}

/// Replace every text field in `value` by the text it stands for.
fn resolve(value: &mut Value, text: &Localization) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| resolve(item, text)),
        Value::Object(fields) => {
            if fields.get("Key").is_some_and(Value::is_string) {
                if let Some(found) = text.text(value) {
                    *value = Value::String(found.to_owned());
                }
                return;
            }
            fields.values_mut().for_each(|field| resolve(field, text));
        }
        _ => {}
    }
}

/// One whole row of `table`, as JSON with its text fields resolved. The id
/// is matched whatever its letter case.
pub fn row(assets: &Path, table: &str, id: &str, language: &str) -> Result<Option<String>, Error> {
    let text = Localization::load(assets, language)?;
    let path = assets.join("DataTable").join(format!("{table}.json"));
    let found = rows(&path)?
        .into_iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(id));
    Ok(found.map(|(_, mut value)| {
        resolve(&mut value, &text);
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }))
}

/// A text of the game: `(string table, key, text)`.
pub type TextHit = (String, String, String);

/// The texts whose key or text has every word of `words`, whatever the
/// letter case, by table and key; at most `limit`, and how many there are.
pub fn find_text(
    assets: &Path,
    language: &str,
    words: &str,
    limit: usize,
) -> Result<(Vec<TextHit>, usize), Error> {
    let path = assets.join("Localization").join(language).join("game.json");
    let Value::Object(tables) = read_json(&path)? else {
        return Err(Error::shape(&path, "expected an object of string tables"));
    };
    let words: Vec<String> = words
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let mut hits = Vec::new();
    let mut total = 0;
    for (table, entries) in &tables {
        let Value::Object(entries) = entries else {
            continue;
        };
        for (key, text) in entries {
            let Some(text) = text.as_str() else { continue };
            let lower = format!("{key}\n{text}").to_ascii_lowercase();
            if words.iter().all(|word| lower.contains(word)) {
                total += 1;
                if hits.len() < limit {
                    hits.push((table.clone(), key.clone(), text.to_owned()));
                }
            }
        }
    }
    Ok((hits, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small game-data folder of its own for the test `name`: tests run side by side.
    fn assets(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("nte-survey-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("DataTable/Skill")).unwrap();
        fs::create_dir_all(root.join("Localization/en")).unwrap();
        fs::write(
            root.join("DataTable/Skill/DT_SkillShow.json"),
            r#"[{"Rows":{
                "skill_a":{"Name":{"TableId":"/Game/Text/ST_Skill.ST_Skill","Key":"skill_a_name"},
                           "Cooldown":0.0,"Tags":[]},
                "skill_b":{"Name":{"TableId":"/Game/Text/ST_Skill.ST_Skill","Key":"missing"},
                           "Cooldown":5.0,"Tags":["Ability.QTE","x"],"Extra":{"A":1,"B":2}}
            }}]"#,
        )
        .unwrap();
        fs::write(root.join("DataTable/DT_Other.json"), r#"[{"Rows":{}}]"#).unwrap();
        fs::write(
            root.join("Localization/en/game.json"),
            r#"{"ST_Skill":{"skill_a_name":"Feather Step","skill_a_des":"Hold to perform a Branch Attack."}}"#,
        )
        .unwrap();
        root
    }

    #[test]
    fn tables_are_found_by_the_words_in_their_path() {
        let root = assets("find");
        let names = |words: &str| -> Vec<String> {
            find(&root, words)
                .unwrap()
                .into_iter()
                .map(|found| found.table)
                .collect()
        };
        assert_eq!(names("skill"), ["Skill/DT_SkillShow"]);
        assert_eq!(names("SHOW skill"), ["Skill/DT_SkillShow"]);
        assert_eq!(names("").len(), 2);
        assert!(names("nothing").is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_table_is_described_by_its_columns_with_a_telling_sample() {
        let root = assets("describe");
        let described = describe(&root, "Skill/DT_SkillShow", "en").unwrap();
        assert_eq!(described.rows, 2);
        assert_eq!(described.ids, ["skill_a", "skill_b"]);
        let column = |name: &str| {
            described
                .columns
                .iter()
                .find(|column| column.name == name)
                .unwrap()
        };
        assert_eq!(
            column("Name").sample,
            "\"Feather Step\" (text skill_a_name)"
        );
        // The first value that says something, not the first.
        assert_eq!(column("Cooldown").sample, "5.0");
        assert_eq!(column("Tags").sample, "[2] Ability.QTE");
        assert_eq!(
            (column("Extra").rows, column("Extra").sample.as_str()),
            (1, "{A, B}")
        );

        let whole = row(&root, "Skill/DT_SkillShow", "SKILL_A", "en")
            .unwrap()
            .unwrap();
        assert!(whole.contains("\"Name\": \"Feather Step\""));
        assert_eq!(
            row(&root, "Skill/DT_SkillShow", "nope", "en").unwrap(),
            None
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn texts_are_found_by_key_or_wording() {
        let root = assets("text");
        let (hits, total) = find_text(&root, "en", "branch attack", 10).unwrap();
        assert_eq!(total, 1);
        assert_eq!(hits[0].1, "skill_a_des");
        let (hits, total) = find_text(&root, "en", "skill_a", 1).unwrap();
        assert_eq!((hits.len(), total), (1, 2));
        let _ = fs::remove_dir_all(root);
    }
}
