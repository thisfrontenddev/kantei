//! Which picture the game shows for a character, an ability or a buff.
//!
//! | Picture of | Table | Field |
//! | --- | --- | --- |
//! | a character's face | `Character/DT_Character` | `ItemIconBig` |
//! | a character's ability | `Skill/DT_GameplayAbilityTipsData` | `icon` |
//! | a buff | `Skill/Buffer/GameplayEffectTipsDataTable` | `icon` |
//! | an element | `Reaction/DT_ReactionElementTypeData` | `ActiveReactionImage` |
//!
//! The game has one picture per ability, not per attack: every attack of
//! `GA_Zankou_Skill` shares one. A field names an asset
//! (`/Game/UI/UI_Icon/Skill/Zankou_Skill1.Zankou_Skill1`), whose picture is
//! `UI_Icon/Skill/Zankou_Skill1.png` in the extracted files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::{rows, Error};

/// The pictures found, and the ids that name one the files do not have.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Icons {
    /// Where each id's picture is.
    pub files: BTreeMap<String, PathBuf>,
    pub missing: Vec<String>,
}

/// `/Game/UI/UI_Icon/Skill/A.A` -> `UI_Icon/Skill/A.png`.
fn picture(asset: &str) -> Option<String> {
    let path = asset.strip_prefix("/Game/UI/")?;
    let plain = path.rsplit_once('.').map_or(path, |(path, _)| path);
    // Only a path inside the folder: no step up, no empty step.
    let steps = |step: &str| !step.is_empty() && step != "." && step != "..";
    plain.split('/').all(steps).then(|| format!("{plain}.png"))
}

fn collect(
    assets: &Path,
    table: &Map<String, Value>,
    field: &str,
    wanted: impl Fn(&str) -> bool,
) -> Icons {
    let mut icons = Icons::default();
    for (id, row) in table {
        let asset = row
            .get(field)
            .and_then(|icon| icon.get("AssetPathName")?.as_str())
            .unwrap_or_default();
        if !wanted(id) || asset.is_empty() || asset == "None" {
            continue;
        }
        match picture(asset).map(|relative| assets.join(relative)) {
            Some(file) if file.is_file() => {
                icons.files.insert(id.clone(), file);
            }
            _ => icons.missing.push(id.clone()),
        }
    }
    icons
}

/// The characters' faces, by the character's id (`1036`).
pub fn faces(assets: &Path, wanted: impl Fn(&str) -> bool) -> Result<Icons, Error> {
    let table = rows(&assets.join("DataTable/Character/DT_Character.json"))?;
    Ok(collect(assets, &table, "ItemIconBig", wanted))
}

/// The pictures of the characters' abilities, by ability (`GA_Zankou_Skill`).
pub fn abilities(assets: &Path, wanted: impl Fn(&str) -> bool) -> Result<Icons, Error> {
    let table = rows(&assets.join("DataTable/Skill/DT_GameplayAbilityTipsData.json"))?;
    Ok(collect(assets, &table, "icon", wanted))
}

/// The pictures of buffs, by effect (`Buff_Reaction_5_new`).
pub fn buffs(assets: &Path, wanted: impl Fn(&str) -> bool) -> Result<Icons, Error> {
    let table = rows(&assets.join("DataTable/Skill/Buffer/GameplayEffectTipsDataTable.json"))?;
    Ok(collect(assets, &table, "icon", wanted))
}

/// The signs of the elements, by the game's id for the element
/// (`CHARACTER_ELEMENT_TYPE_NATURE`, which it shows as "Anima").
pub fn elements(assets: &Path) -> Result<Icons, Error> {
    let table = rows(&assets.join("DataTable/Reaction/DT_ReactionElementTypeData.json"))?;
    Ok(collect(assets, &table, "ActiveReactionImage", |_| true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn an_asset_path_gives_a_picture_inside_the_folder_only() {
        assert_eq!(
            picture("/Game/UI/UI_Icon/Skill/A_1.A_1").as_deref(),
            Some("UI_Icon/Skill/A_1.png")
        );
        assert_eq!(picture("/Game/UI/../../secret.secret"), None);
        assert_eq!(picture("/Game/Blueprints/A.A"), None);
    }

    #[test]
    fn a_picture_is_found_by_ability_and_a_lost_one_is_told() {
        let root = std::env::temp_dir().join(format!("nte-icons-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for folder in ["Skill/Buffer", "Character", "Reaction"] {
            fs::create_dir_all(root.join("DataTable").join(folder)).unwrap();
        }
        fs::create_dir_all(root.join("UI_Icon/Skill")).unwrap();
        fs::write(root.join("UI_Icon/Skill/A.png"), "png").unwrap();
        fs::write(
            root.join("DataTable/Skill/DT_GameplayAbilityTipsData.json"),
            r#"[{"Rows":{
                "GA_A":{"icon":{"AssetPathName":"/Game/UI/UI_Icon/Skill/A.A"}},
                "GA_B":{"icon":{"AssetPathName":"/Game/UI/UI_Icon/Skill/B.B"}},
                "GA_C":{"icon":{"AssetPathName":""}},
                "GA_D":{"icon":{"AssetPathName":"/Game/UI/UI_Icon/Skill/A.A"}}
            }}]"#,
        )
        .unwrap();
        let icons = abilities(&root, |id| id != "GA_D").unwrap();
        assert_eq!(
            icons.files.into_iter().collect::<Vec<_>>(),
            [("GA_A".to_owned(), root.join("UI_Icon/Skill/A.png"))]
        );
        assert_eq!(icons.missing, ["GA_B"]);

        for (table, field) in [
            ("Character/DT_Character", "ItemIconBig"),
            ("Skill/Buffer/GameplayEffectTipsDataTable", "icon"),
            ("Reaction/DT_ReactionElementTypeData", "ActiveReactionImage"),
        ] {
            let icon = serde_json::json!({ "AssetPathName": "/Game/UI/UI_Icon/Skill/A.A" });
            let rows = serde_json::json!([{ "Rows": { "1": { field: icon } } }]);
            let path = root.join(format!("DataTable/{table}.json"));
            fs::write(path, rows.to_string()).unwrap();
        }
        // Every field it reads is one the shape check knows.
        crate::shape::prune(&root);
        assert_eq!(abilities(&root, |_| true).unwrap().files.len(), 2);
        assert_eq!(faces(&root, |_| true).unwrap().files.len(), 1);
        assert_eq!(buffs(&root, |_| true).unwrap().files.len(), 1);
        assert_eq!(elements(&root).unwrap().files.len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }
}
