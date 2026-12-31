//! Buffs: what the game calls the gameplay effects it shows on a character.
//!
//! The traffic names an active effect by its class (`Buff_Fork_Nitsa_CritDmg`,
//! see `nte_protocol::buffs`). The game's own table of buff tips gives some
//! of those classes a name and a description for the player, into
//! `buffs.json`. An effect the table does not list is one the game never
//! shows: a cooldown, a counter, a passive's inner state.
//!
//! Where each value comes from:
//!
//! | Value | Table | Field |
//! | --- | --- | --- |
//! | the effect's class | `Skill/Buffer/GameplayEffectTipsDataTable` | `GEParamName` |
//! | its name | the same | `Name` |
//! | its description | the same | `Desc` |
//! | whether it helps or harms | the same | `BuffType` |
//!
//! The kind is the end of the game's constant (`BuffInfoType::PositiveBuff`
//! is `PositiveBuff`). The description keeps the game's own placeholders
//! (`{0}`): the values they stand for are read from curves this module does
//! not follow.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::kits::{field_text, plain};
use crate::{enum_value, render_object, rows, Error, Localization};

pub const BUFFS_FILE: &str = "buffs.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buff {
    /// What the game calls it: "Decisive Move".
    pub name: String,
    pub desc: Option<String>,
    /// `PositiveBuff`, `NegativeBuff`, as the game's constant ends.
    pub kind: Option<String>,
}

#[derive(Debug, Default)]
pub struct Buffs {
    /// By the effect's class.
    pub by_class: BTreeMap<String, Buff>,
    /// Rows the text does not name, by class.
    pub unnamed: Vec<String>,
}

/// Reads the assets under `assets` and lists the buffs the game shows, with
/// their texts in the language of `text`.
pub fn generate(assets: &Path, text: &Localization) -> Result<Buffs, Error> {
    let table = rows(&assets.join("DataTable/Skill/Buffer/GameplayEffectTipsDataTable.json"))?;
    let mut buffs = Buffs::default();
    for (_, row) in table {
        let Some(class) = row
            .get("GEParamName")
            .and_then(|value| value.as_str())
            .filter(|class| !class.is_empty() && *class != "None")
        else {
            continue;
        };
        let Some(name) = row.get("Name").and_then(|field| field_text(field, text)) else {
            buffs.unnamed.push(class.to_owned());
            continue;
        };
        // The same class can have several tips rows; the first one named
        // is kept, so the file is the same every run.
        buffs
            .by_class
            .entry(class.to_owned())
            .or_insert_with(|| Buff {
                name: plain(name, &mut BTreeSet::new()),
                desc: row
                    .get("Desc")
                    .and_then(|field| field_text(field, text))
                    .map(|desc| plain(desc, &mut BTreeSet::new())),
                kind: row
                    .get("BuffType")
                    .and_then(enum_value)
                    .filter(|kind| *kind != "None")
                    .map(str::to_owned),
            });
    }
    buffs.unnamed.sort();
    buffs.unnamed.dedup();
    Ok(buffs)
}

impl Buffs {
    /// The file's text: one buff per line, by class.
    pub fn render(&self) -> String {
        let lines = self.by_class.iter().map(|(class, buff)| {
            let mut fields = vec![("name", buff.name.clone())];
            fields.extend(buff.desc.clone().map(|desc| ("desc", desc)));
            fields.extend(buff.kind.clone().map(|kind| ("kind", kind)));
            (class.clone(), fields)
        });
        render_object(lines)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;

    use serde_json::json;

    use super::*;

    #[test]
    fn buffs_are_listed_by_class_with_the_texts_of_the_language() {
        let root = std::env::temp_dir().join(format!("nte-gamedata-buffs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let path = root.join("DataTable/Skill/Buffer/GameplayEffectTipsDataTable.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = |key: &str| json!({ "Key": key, "TableId": "/Game/Text/ST_BuffDes.ST_BuffDes" });
        fs::write(
            &path,
            json!([{ "Rows": {
                "Buff_Fork_Nitsa_CritDmg": {
                    "GEParamName": "Buff_Fork_Nitsa_CritDmg",
                    "Name": text("Buff_Fork_Nitsa_CritDmg_name"),
                    "Desc": text("Buff_Fork_Nitsa_CritDmg_des"),
                    "BuffType": "BuffInfoType::PositiveBuff"
                },
                "Buff_Fork_Nitsa_CritDmg_Again": {
                    "GEParamName": "Buff_Fork_Nitsa_CritDmg",
                    "Name": text("Buff_Fork_Nitsa_CritDmg_name"),
                    "Desc": text("Buff_Fork_Nitsa_CritDmg_des"),
                    "BuffType": "BuffInfoType::PositiveBuff"
                },
                "Buff_Unnamed": {
                    "GEParamName": "Buff_Unnamed",
                    "Name": text("Buff_Unnamed_name"),
                    "Desc": text("Buff_Unnamed_des"),
                    "BuffType": "BuffInfoType::NegativeBuff"
                },
                "Buff_Plain": {
                    "GEParamName": "Buff_Plain",
                    "Name": { "CultureInvariantString": "Plain" },
                    "Desc": { "CultureInvariantString": "" },
                    "BuffType": "BuffInfoType::None"
                },
                "No_Class": {
                    "GEParamName": "None",
                    "Name": { "CultureInvariantString": "Nothing" },
                    "Desc": { "CultureInvariantString": "" },
                    "BuffType": "BuffInfoType::None"
                }
            } }])
            .to_string(),
        )
        .unwrap();
        let strings = HashMap::from([
            (
                "Buff_Fork_Nitsa_CritDmg_name".to_owned(),
                "Decisive Move".to_owned(),
            ),
            (
                "Buff_Fork_Nitsa_CritDmg_des".to_owned(),
                "CRIT DMG up by {0} for 25 s.".to_owned(),
            ),
        ]);
        let text =
            Localization::from_tables(BTreeMap::from([("ST_BuffDes".to_owned(), strings)]), "en");
        let buffs = generate(&root, &text).unwrap();
        assert_eq!(buffs.unnamed, ["Buff_Unnamed"]);
        assert_eq!(
            buffs.by_class["Buff_Fork_Nitsa_CritDmg"],
            Buff {
                name: "Decisive Move".to_owned(),
                desc: Some("CRIT DMG up by {0} for 25 s.".to_owned()),
                kind: Some("PositiveBuff".to_owned()),
            }
        );
        assert_eq!(
            buffs.render(),
            "{\n  \"Buff_Fork_Nitsa_CritDmg\": { \"name\": \"Decisive Move\", \"desc\": \"CRIT DMG up by {0} for 25 s.\", \"kind\": \"PositiveBuff\" },\n  \"Buff_Plain\": { \"name\": \"Plain\" }\n}\n"
        );
        // Every field it reads is one the shape check knows.
        crate::shape::prune(&root);
        let pruned = generate(&root, &text).unwrap();
        assert_eq!(buffs.render(), pruned.render());
        fs::remove_dir_all(root).ok();
    }
}
