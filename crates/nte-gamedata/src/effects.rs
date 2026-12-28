//! Damage effects: what the game itself calls the thing that dealt a hit.
//!
//! A hit report names the gameplay effect that dealt the hit by a number
//! (see `nte_protocol::hits`). This module lists those numbers with the
//! effect's name and, for effects that deal damage, the ability they belong
//! to, into `effects.json`.
//!
//! Where each value comes from:
//!
//! | Value | Table | Field |
//! | --- | --- | --- |
//! | an effect's number | `Skill/DT_GameplayEffectMappingData` | `UniqueIndex` |
//! | its ability | `Skill/DT_SkillDamageData` | `GAName` |
//! | what kind of attack it counts as | the same | `DamageSourceCategory` |
//! | its element | the same | `DamageTypeEX` |
//!
//! The kind is the last letter of the game's own constant
//! (`DAMAGE_SOURCE_CATEGORY_A`), the element the end of its constant
//! (`DAMAGE_TYPE_INCANTATION` is `INCANTATION`). What the letters stand for
//! is not written in the data.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::kits::field_text;
use crate::{enum_value, render_object, rows, Error, Localization};

pub const EFFECTS_FILE: &str = "effects.json";

const SOURCE_PREFIX: &str = "DAMAGE_SOURCE_CATEGORY_";
const ELEMENT_PREFIX: &str = "DAMAGE_TYPE_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    /// The effect's name in the game's files: `GE_Player_Zankou_Branch1_Damage`.
    pub name: String,
    pub ability: Option<String>,
    /// What the game calls that ability: "Sanguine Dash".
    pub ability_name: Option<String>,
    pub source: Option<String>,
    pub element: Option<String>,
}

#[derive(Debug, Default)]
pub struct Effects {
    /// By the number hit reports use.
    pub by_number: BTreeMap<u32, Effect>,
    /// Effects that deal damage, of those.
    pub with_damage: usize,
}

/// Reads the assets under `assets` and lists the gameplay effects.
pub fn generate(assets: &Path) -> Result<Effects, Error> {
    build(assets, None)
}

/// The same, with what the game calls each effect's ability in the
/// language of `text` (`Skill/DT_GameplayAbilityTipsData`, `Name`).
pub fn generate_named(assets: &Path, text: &Localization) -> Result<Effects, Error> {
    build(assets, Some(text))
}

fn build(assets: &Path, text: Option<&Localization>) -> Result<Effects, Error> {
    let table = |relative: &str| rows(&assets.join("DataTable").join(relative));
    let damage = table("Skill/DT_SkillDamageData.json")?;
    let tips = match text {
        Some(_) => table("Skill/DT_GameplayAbilityTipsData.json")?,
        None => Default::default(),
    };
    let named = |ability: &str| {
        let (_, row) = tips
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(ability))?;
        field_text(row.get("Name")?, text?).map(str::to_owned)
    };
    let mut effects = Effects::default();
    for (name, row) in table("Skill/DT_GameplayEffectMappingData.json")? {
        let Some(number) = row
            .get("UniqueIndex")
            .and_then(Value::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            .filter(|&number| number > 0)
        else {
            continue;
        };
        let dealt = damage.get(&name);
        effects.with_damage += usize::from(dealt.is_some());
        let field = |field: &str, prefix: &str| {
            dealt
                .and_then(|row| row.get(field))
                .and_then(enum_value)
                .and_then(|value| value.strip_prefix(prefix))
                .map(str::to_owned)
        };
        let ability = dealt
            .and_then(|row| row.get("GAName")?.as_str())
            .filter(|ability| !ability.is_empty() && *ability != "None")
            .map(str::to_owned);
        effects.by_number.insert(
            number,
            Effect {
                ability_name: ability.as_deref().and_then(named),
                ability,
                source: field("DamageSourceCategory", SOURCE_PREFIX),
                element: field("DamageTypeEX", ELEMENT_PREFIX),
                name,
            },
        );
    }
    Ok(effects)
}

impl Effects {
    /// The file's text: one effect per line, by number.
    pub fn render(&self) -> String {
        // Numbers in order, not as text: 1000 after 999.
        let lines = self.by_number.iter().map(|(number, effect)| {
            let mut fields = vec![("name", effect.name.clone())];
            fields.extend(effect.ability.clone().map(|ability| ("ability", ability)));
            fields.extend(
                effect
                    .ability_name
                    .clone()
                    .map(|name| ("abilityName", name)),
            );
            fields.extend(effect.source.clone().map(|source| ("source", source)));
            fields.extend(effect.element.clone().map(|element| ("element", element)));
            (number.to_string(), fields)
        });
        render_object(lines)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    #[test]
    fn effects_are_listed_by_number_with_what_the_damage_table_says() {
        let root =
            std::env::temp_dir().join(format!("nte-gamedata-effects-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |relative: &str, value: Value| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, json!([{ "Rows": value }]).to_string()).unwrap();
        };
        write(
            "DataTable/Skill/DT_GameplayEffectMappingData.json",
            json!({
                "GE_Player_Zankou_Branch1_Damage": { "UniqueIndex": 5253 },
                "GE_Common_Break": { "UniqueIndex": 749 },
                "GE_Unnumbered": { "UniqueIndex": 0 }
            }),
        );
        write(
            "DataTable/Skill/DT_SkillDamageData.json",
            json!({
                "GE_Player_Zankou_Branch1_Damage": {
                    "GAName": "GA_Zankou_Melee",
                    "DamageSourceCategory": "EExecutionDamageSourceCategory::DAMAGE_SOURCE_CATEGORY_A",
                    "DamageTypeEX": "EExecutionDamageTypeEX::DAMAGE_TYPE_INCANTATION"
                }
            }),
        );
        write(
            "DataTable/Skill/DT_GameplayAbilityTipsData.json",
            json!({ "GA_Zankou_Melee": { "Name": { "CultureInvariantString": "Dreambound Blade" } } }),
        );
        let effects = generate(&root).unwrap();
        assert_eq!(effects.by_number.len(), 2);
        assert_eq!(effects.with_damage, 1);
        assert_eq!(
            effects.by_number[&5253],
            Effect {
                name: "GE_Player_Zankou_Branch1_Damage".to_owned(),
                ability: Some("GA_Zankou_Melee".to_owned()),
                ability_name: None,
                source: Some("A".to_owned()),
                element: Some("INCANTATION".to_owned()),
            }
        );
        assert_eq!(
            effects.render(),
            "{\n  \"749\": { \"name\": \"GE_Common_Break\" },\n  \"5253\": { \"name\": \"GE_Player_Zankou_Branch1_Damage\", \"ability\": \"GA_Zankou_Melee\", \"source\": \"A\", \"element\": \"INCANTATION\" }\n}\n"
        );
        let text = Localization::from_tables(BTreeMap::new(), "en");
        let named = generate_named(&root, &text).unwrap();
        assert_eq!(
            named.by_number[&5253].ability_name.as_deref(),
            Some("Dreambound Blade")
        );
        // Every field it reads is one the shape check knows.
        crate::shape::prune(&root);
        let pruned = generate_named(&root, &text).unwrap();
        assert_eq!(named.render(), pruned.render());
        fs::remove_dir_all(root).ok();
    }
}
