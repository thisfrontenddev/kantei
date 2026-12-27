//! The game's text in one language: `Localization/<language>/game.json`.
//!
//! The file maps a string-table name to that table's keys and texts. A data
//! table refers to a text by table and key (`/Game/Text/ST_Item.ST_Item` +
//! `Dice_ticket_01_name`), but the extraction does not always file a key
//! under the table the data names: arc names sit in a table with an empty
//! name, vehicle skins in `NewStringTable`. So a key missing from its own
//! table is looked for in every other one.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde_json::Value;

use crate::{read_json, Error};

/// Texts kept by hand for keys the game data has no English for yet: an
/// object of key and text, next to the generated tables. A key that starts
/// with `//` is a comment.
pub const TEXT_FALLBACK_FILE: &str = "texts.fallback.json";

pub struct Localization {
    tables: BTreeMap<String, HashMap<String, String>>,
    /// Every key once, from the first table (by name) that has it.
    anywhere: HashMap<String, String>,
    english: bool,
    /// Hand-kept texts for keys this language's file has no text for.
    fallback: HashMap<String, String>,
    /// The fallback keys handed out so far.
    served: RefCell<BTreeSet<String>>,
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
            fallback: HashMap::new(),
            served: RefCell::new(BTreeSet::new()),
        }
    }

    /// Adds the texts of [`TEXT_FALLBACK_FILE`]. They stand in for keys
    /// this language's file has no text for, and only in English, the
    /// language they are written in.
    pub fn with_fallback(mut self, json: &str) -> Result<Self, Error> {
        let value: Value = serde_json::from_str(json).map_err(|source| Error::Json {
            path: TEXT_FALLBACK_FILE.to_owned(),
            source,
        })?;
        let Value::Object(entries) = value else {
            return Err(Error::shape(
                Path::new(TEXT_FALLBACK_FILE),
                "expected an object of text keys",
            ));
        };
        if self.english {
            self.fallback = entries
                .into_iter()
                .filter(|(key, _)| !key.starts_with("//"))
                .filter_map(|(key, text)| Some((key, text.as_str()?.trim().to_owned())))
                .filter(|(_, text)| !text.is_empty())
                .collect();
        }
        Ok(self)
    }

    /// How many fallback texts were handed out so far.
    pub fn served(&self) -> usize {
        self.served.borrow().len()
    }

    /// The fallback keys handed out so far, in order.
    pub fn fallbacks_used(&self) -> Vec<String> {
        self.served.borrow().iter().cloned().collect()
    }

    /// The fallback keys this language's file has a text for by now.
    pub fn fallbacks_redundant(&self) -> Vec<String> {
        let mut keys: Vec<String> = self
            .fallback
            .keys()
            .filter(|key| self.own("", key).is_some())
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    fn own(&self, table: &str, key: &str) -> Option<&str> {
        let text = self
            .tables
            .get(table)
            .and_then(|entries| entries.get(key))
            .or_else(|| self.anywhere.get(key))?
            .trim();
        (!text.is_empty() && !(self.english && has_cjk(text))).then_some(text)
    }

    /// The text for `key`, from `table` when it has the key and from any
    /// table otherwise. Blank texts count as missing, and so do texts left
    /// in Chinese, Japanese or Korean in an English file: those are entries
    /// nobody translated, mostly test content. A key with no text of its
    /// own takes the hand-kept fallback's, when there is one.
    pub fn lookup(&self, table: &str, key: &str) -> Option<&str> {
        self.own(table, key).or_else(|| {
            let text = self.fallback.get(key)?;
            self.served.borrow_mut().insert(key.to_owned());
            Some(text.as_str())
        })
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
