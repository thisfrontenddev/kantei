//! The game's text in one language: `Localization/<language>/game.json`.
//!
//! The file maps a string-table name to that table's keys and texts. A data
//! table refers to a text by table and key (`/Game/Text/ST_Item.ST_Item` +
//! `Dice_ticket_01_name`), but the extraction does not always file a key
//! under the table the data names: arc names sit in a table with an empty
//! name, vehicle skins in `NewStringTable`. So a key missing from its own
//! table is looked for in every other one.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::Value;

use crate::{read_json, Error};

pub struct Localization {
    tables: BTreeMap<String, HashMap<String, String>>,
    /// Every key once, from the first table (by name) that has it.
    anywhere: HashMap<String, String>,
    english: bool,
}

impl Localization {
    pub fn load(assets: &Path, language: &str) -> Result<Self, Error> {
        let path = assets.join("Localization").join(language).join("game.json");
        let value = read_json(&path)?;
        let Value::Object(tables) = value else {
            return Err(Error::shape(&path, "expected an object of string tables"));
        };
        let tables = tables
            .into_iter()
            .map(|(name, entries)| {
                let entries = match entries {
                    Value::Object(entries) => entries
                        .into_iter()
                        .filter_map(|(key, text)| Some((key, text.as_str()?.to_owned())))
                        .collect(),
                    _ => HashMap::new(),
                };
                (name, entries)
            })
            .collect();
        Ok(Self::from_tables(tables, language))
    }

    pub fn from_tables(tables: BTreeMap<String, HashMap<String, String>>, language: &str) -> Self {
        let mut anywhere = HashMap::new();
        for entries in tables.values() {
            for (key, text) in entries {
                anywhere.entry(key.clone()).or_insert_with(|| text.clone());
            }
        }
        Self {
            tables,
            anywhere,
            english: language.to_ascii_lowercase().starts_with("en"),
        }
    }

    /// The text for `key`, from `table` when it has the key and from any
    /// table otherwise. Blank texts count as missing, and so do texts left
    /// in Chinese, Japanese or Korean in an English file: those are entries
    /// nobody translated, mostly test content.
    pub fn lookup(&self, table: &str, key: &str) -> Option<&str> {
        let text = self
            .tables
            .get(table)
            .and_then(|entries| entries.get(key))
            .or_else(|| self.anywhere.get(key))?
            .trim();
        (!text.is_empty() && !(self.english && has_cjk(text))).then_some(text)
    }

    /// The text a data table's text field stands for. Such a field names
    /// its string table by asset path and gives the key:
    /// `{ "TableId": "/Game/Text/ST_Item.ST_Item", "Key": "..." }`. Fields
    /// that carry a fixed, untranslated string have no key and give nothing.
    pub fn text(&self, field: &Value) -> Option<&str> {
        let key = field.get("Key")?.as_str()?;
        let table = field
            .get("TableId")
            .and_then(Value::as_str)
            .and_then(|id| id.rsplit('.').next())
            .unwrap_or_default();
        self.lookup(table, key)
    }

    /// The keys and texts of one table, in key order.
    pub fn table(&self, table: &str) -> Vec<(&str, &str)> {
        let mut entries: Vec<_> = self
            .tables
            .get(table)
            .into_iter()
            .flatten()
            .map(|(key, text)| (key.as_str(), text.as_str()))
            .collect();
        entries.sort_unstable();
        entries
    }
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(u32::from(c),
            0x3040..=0x30FF | 0x3400..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(language: &str) -> Localization {
        let table = |entries: &[(&str, &str)]| {
            entries
                .iter()
                .map(|&(key, text)| (key.to_owned(), text.to_owned()))
                .collect::<HashMap<_, _>>()
        };
        Localization::from_tables(
            BTreeMap::from([
                (
                    String::new(),
                    table(&[
                        ("fork_a_name", "Umbrella"),
                        ("shared", "from the unnamed table"),
                    ]),
                ),
                (
                    "ST_Item".to_owned(),
                    table(&[
                        ("shared", "from ST_Item"),
                        ("blank", "  "),
                        ("test", "测试"),
                    ]),
                ),
            ]),
            language,
        )
    }

    #[test]
    fn a_key_is_taken_from_its_table_first_and_from_any_table_otherwise() {
        let text = sample("en");
        assert_eq!(text.lookup("ST_Item", "shared"), Some("from ST_Item"));
        assert_eq!(
            text.lookup("ST_Other", "shared"),
            Some("from the unnamed table")
        );
        assert_eq!(text.lookup("ST_Fork", "fork_a_name"), Some("Umbrella"));
        assert_eq!(text.lookup("ST_Item", "missing"), None);
    }

    #[test]
    fn blank_and_untranslated_texts_count_as_missing() {
        assert_eq!(sample("en").lookup("ST_Item", "blank"), None);
        assert_eq!(sample("en").lookup("ST_Item", "test"), None);
        assert_eq!(sample("zh-Hans").lookup("ST_Item", "test"), Some("测试"));
    }

    #[test]
    fn a_text_field_names_its_table_by_asset_path() {
        let text = sample("en");
        let field = json!({ "TableId": "/Game/Text/ST_Item.ST_Item", "Key": "shared", "SourceString": "x" });
        assert_eq!(text.text(&field), Some("from ST_Item"));
        assert_eq!(
            text.text(&json!({ "CultureInvariantString": "fixed" })),
            None
        );
        assert_eq!(text.text(&json!(null)), None);
    }
}
