//! Monsters: what the game calls the thing a hit landed on.
//!
//! A hit names its target by the id of the spawner that made it, with a
//! group and a member number (see `nte_protocol::hits`). Nothing on the
//! wire says which monster that is; the game's data files do, in four
//! ways, written to `monsters.json` as four maps:
//!
//! | Map | Key | Value | Table | Field |
//! | --- | --- | --- | --- | --- |
//! | `names` | family | display name | `ST_ActorName` text | `<kind>_<n>_name` |
//! | | | | `DT_MonsterManualConfig` | `MonsterName` (when the text has no such key) |
//! | `spawners` | spawner id | family | `DT_MonsterManualConfig` | `ArraySpawnerID` |
//! | | | | `Monster/DT_AISpawnerRefreshConfigCollect` | `SpawnerName` (when it holds a family) |
//! | `clones` | instance stage | `[family, count]` per spawn entry | `CloneSystem/DT_CloneMonsterConfig` | `SpawnWaveEntriesOverride[0].SpawnEntries` |
//! | `stages` | Beyond the Rails stage | `[family, wave]` per row | `PackData/DT_MonsterPackData` | the row ids |
//!
//! A **family** is the kind and number every file of a monster carries:
//! `mon_23` for `mon_023_BP`, `boss_33` for `Boss_33_BP_WorldBoss`. It is
//! written in lower case without leading zeros, because the files do not
//! agree on either (`mon_016_Name`, `mon_40_Name`, `Boss_07_BP`).
//!
//! A **spawner id** is the four 32-bit numbers a monster's unit carries on
//! the wire, each as eight hexadecimal digits, in the order they are sent:
//! 32 digits, lower case. The tables write the same value as
//! `CA5FB264-4FA7B7BB-EBF4F19D-7EFC85B9` (`ArraySpawnerID`) or
//! `CA5FB2644FA7B7BBEBF4F19D7EFC85B9` (the refresh table's row id): take the
//! dashes out and lower the case. Checked on four spawners of one recorded
//! session: `ca5fb264…` (three lamps, `mon_23`), `222d0162…` (`mon_38`),
//! `b401555a…` (`mon_15`) and `4f388b5d…` (`mon_40`).
//!
//! In an instance every monster carries the id the server gave the stage
//! when the player entered, and the unit's group number is the index of its
//! spawn entry in `clones`; an entry whose blueprint holds no family keeps
//! its place with the blueprint's name. In Beyond the Rails the two halves
//! of a run share one id, so the stage decides. A part of a monster (the
//! cocoon `Boss_33_Summon`) is in no table with its owner: its family is
//! read from its own class name, the same way.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::{quoted, rows, Error, Localization};

pub const MONSTERS_FILE: &str = "monsters.json";

const ACTOR_NAMES: &str = "ST_ActorName";
const MANUAL: &str = "DT_MonsterManualConfig.json";
const REFRESH: &str = "Monster/DT_AISpawnerRefreshConfigCollect.json";
const CLONES: &str = "CloneSystem/DT_CloneMonsterConfig.json";
const PACKS: &str = "PackData/DT_MonsterPackData.json";
const STAGE_PREFIX: &str = "Abyss_";

/// A monster's kind and number: `mon_23`, `boss_33`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Family {
    pub boss: bool,
    pub number: u32,
}

impl std::fmt::Display for Family {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = if self.boss { "boss" } else { "mon" };
        write!(f, "{kind}_{}", self.number)
    }
}

impl Family {
    /// The first family a name holds: `mon_15` in
    /// `Monster_mon_015_004_001_Event`, `boss_33` in `Boss_33_Summon`,
    /// `mon_41` in `mon_41_Summon01_BP`. The kind has to start a word:
    /// `Summon_01` holds none.
    pub fn in_name(name: &str) -> Option<Self> {
        Self::found(name).map(|(family, _, _)| family)
    }

    /// The first family in `name`, where it starts and what follows its
    /// number.
    fn found(name: &str) -> Option<(Self, usize, &str)> {
        let lower = name.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        let mut first: Option<(Self, usize, usize)> = None;
        for (kind, boss) in [("mon_", false), ("boss_", true)] {
            let mut from = 0;
            while let Some(found) = lower[from..].find(kind) {
                let start = from + found;
                from = start + 1;
                if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
                    continue;
                }
                let rest = &lower[start + kind.len()..];
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                let Some(number) = rest[..digits].parse().ok().filter(|_| digits <= 6) else {
                    continue;
                };
                if first.is_none_or(|(_, earlier, _)| start < earlier) {
                    first = Some((Self { boss, number }, start, start + kind.len() + digits));
                }
                break;
            }
        }
        first.map(|(family, start, after)| (family, start, &name[after..]))
    }

    /// The family a text key names, when the key is `<kind>_<n>_name` and
    /// nothing else.
    fn of_name_key(key: &str) -> Option<Self> {
        let (family, start, rest) = Self::found(key)?;
        (start == 0 && rest.eq_ignore_ascii_case("_name")).then_some(family)
    }
}

/// The four numbers of a spawner as the app writes them: 32 hexadecimal
/// digits, lower case.
fn spawner_key(text: &str) -> Option<String> {
    let key: String = text
        .chars()
        .filter(|c| *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (key.len() == 32 && key.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(key)
}

/// What a blueprint or class path is called: `mon_029_BP_Clone` for
/// `/Game/.../mon_029_BP_Clone.mon_029_BP_Clone_C`.
fn class_name(path: &str) -> &str {
    let object = path.rsplit(['/', '.']).next().unwrap_or(path);
    object.strip_suffix("_C").unwrap_or(object)
}

#[derive(Debug, Default)]
pub struct Monsters {
    pub names: BTreeMap<Family, String>,
    /// Spawner id to family.
    pub spawners: BTreeMap<String, Family>,
    /// Instance stage to its first wave's spawn entries: the family, or the
    /// blueprint's name when it holds none, and how many it spawns.
    pub clones: BTreeMap<String, Vec<(String, u64)>>,
    /// Beyond the Rails stage to the monsters its rows list, with the wave.
    pub stages: BTreeMap<String, Vec<(Family, u32)>>,
    /// Spawners the handbook lists.
    pub from_manual: usize,
    /// Spawners named by the refresh table alone.
    pub from_refresh: usize,
    /// Spawners the two tables give different families; the handbook's is kept.
    pub disagreements: Vec<String>,
    /// Families the other maps use that have no name in this language.
    pub unnamed: Vec<String>,
}

/// `Abyss_16_12_0` and wave 1 for `Abyss_16_12_0_1_Boss_017_BP`.
fn stage_row(id: &str) -> Option<(&str, u32, Family)> {
    let rest = id.strip_prefix(STAGE_PREFIX)?;
    let mut end = STAGE_PREFIX.len();
    let mut numbers = Vec::new();
    for piece in rest.split('_') {
        if numbers.len() == 4 || piece.is_empty() || !piece.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        numbers.push((end, piece));
        end += piece.len() + 1;
    }
    let &(wave_at, wave) = numbers.get(3)?;
    let family = Family::in_name(id.get(end..)?)?;
    Some((&id[..wave_at - 1], wave.parse().ok()?, family))
}

/// Reads the assets under `assets` and lists the monsters, named in
/// `language`.
pub fn generate(assets: &Path, language: &str) -> Result<Monsters, Error> {
    let text = Localization::load(assets, language)?;
    let table = |relative: &str| rows(&assets.join("DataTable").join(relative));
    let mut monsters = Monsters::default();

    for (key, _) in text.table(ACTOR_NAMES) {
        let Some(family) = Family::of_name_key(key) else {
            continue;
        };
        if let Some(name) = text.lookup(ACTOR_NAMES, key) {
            monsters
                .names
                .entry(family)
                .or_insert_with(|| name.to_owned());
        }
    }

    for (id, row) in table(MANUAL)? {
        let Some(family) = Family::in_name(&id) else {
            continue;
        };
        if let Some(name) = row.get("MonsterName").and_then(|field| text.text(field)) {
            monsters
                .names
                .entry(family)
                .or_insert_with(|| name.to_owned());
        }
        let spawners = row.get("ArraySpawnerID").and_then(Value::as_array);
        for spawner in spawners.into_iter().flatten() {
            if let Some(key) = spawner.as_str().and_then(spawner_key) {
                monsters.spawners.insert(key, family);
            }
        }
    }
    monsters.from_manual = monsters.spawners.len();

    for (id, row) in table(REFRESH)? {
        let (Some(key), Some(family)) = (
            spawner_key(&id),
            row.get("SpawnerName")
                .and_then(Value::as_str)
                .and_then(Family::in_name),
        ) else {
            continue;
        };
        match monsters.spawners.get(&key) {
            Some(known) if *known != family => monsters.disagreements.push(key),
            Some(_) => {}
            None => {
                monsters.spawners.insert(key, family);
                monsters.from_refresh += 1;
            }
        }
    }

    for (id, row) in table(CLONES)? {
        let entries = row
            .get("SpawnWaveEntriesOverride")
            .and_then(|waves| waves.get(0)?.get("SpawnEntries")?.as_array());
        let entries: Vec<(String, u64)> = entries
            .into_iter()
            .flatten()
            .map(|entry| {
                let class = entry
                    .get("AITemplate")
                    .and_then(|template| template.get("AssetPathName")?.as_str())
                    .map(class_name)
                    .unwrap_or_default();
                let what = Family::in_name(class)
                    .map_or_else(|| class.to_owned(), |family| family.to_string());
                let count = entry.get("Count").and_then(Value::as_u64).unwrap_or(1);
                (what, count)
            })
            .collect();
        if !entries.is_empty() {
            monsters.clones.insert(id, entries);
        }
    }

    for id in table(PACKS)?.keys() {
        if let Some((stage, wave, family)) = stage_row(id) {
            monsters
                .stages
                .entry(stage.to_owned())
                .or_default()
                .push((family, wave));
        }
    }
    // The table's rows come in the order of their ids as text; by wave is
    // the order the stage plays in.
    for rows in monsters.stages.values_mut() {
        rows.sort_by_key(|&(family, wave)| (wave, family));
        rows.dedup();
    }

    let mut used: Vec<Family> = monsters.spawners.values().copied().collect();
    used.extend(
        monsters
            .clones
            .values()
            .flatten()
            .filter_map(|(what, _)| Family::in_name(what)),
    );
    used.extend(
        monsters
            .stages
            .values()
            .flatten()
            .map(|&(family, _)| family),
    );
    used.sort_unstable();
    used.dedup();
    monsters.unnamed = used
        .into_iter()
        .filter(|family| !monsters.names.contains_key(family))
        .map(|family| family.to_string())
        .collect();
    Ok(monsters)
}

/// One map of the file: its entries one per line, in the order given.
fn section(name: &str, entries: impl Iterator<Item = (String, String)>) -> String {
    let body: Vec<String> = entries
        .map(|(key, value)| format!("    {}: {value}", quoted(&key)))
        .collect();
    if body.is_empty() {
        format!("  {}: {{}}", quoted(name))
    } else {
        format!("  {}: {{\n{}\n  }}", quoted(name), body.join(",\n"))
    }
}

impl Monsters {
    /// The file's text: four maps, one entry per line, families by kind and
    /// number, everything else by id.
    pub fn render(&self) -> String {
        let pairs = |pairs: Vec<String>| format!("[{}]", pairs.join(", "));
        let sections = [
            section(
                "names",
                self.names
                    .iter()
                    .map(|(family, name)| (family.to_string(), quoted(name))),
            ),
            section(
                "spawners",
                self.spawners
                    .iter()
                    .map(|(id, family)| (id.clone(), quoted(&family.to_string()))),
            ),
            section(
                "clones",
                self.clones.iter().map(|(id, entries)| {
                    let entries = entries
                        .iter()
                        .map(|(what, count)| format!("[{}, {count}]", quoted(what)))
                        .collect();
                    (id.clone(), pairs(entries))
                }),
            ),
            section(
                "stages",
                self.stages.iter().map(|(id, rows)| {
                    let rows = rows
                        .iter()
                        .map(|(family, wave)| format!("[{}, {wave}]", quoted(&family.to_string())))
                        .collect();
                    (id.clone(), pairs(rows))
                }),
            ),
        ];
        format!("{{\n{}\n}}\n", sections.join(",\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    #[test]
    fn a_family_is_the_kind_and_number_a_name_holds() {
        let family = |name: &str| Family::in_name(name).map(|family| family.to_string());
        assert_eq!(family("mon_023_BP").as_deref(), Some("mon_23"));
        assert_eq!(family("Boss_07_BP").as_deref(), Some("boss_7"));
        assert_eq!(
            family("Monster_mon_015_004_001_Event").as_deref(),
            Some("mon_15")
        );
        assert_eq!(family("Boss_33_Summon").as_deref(), Some("boss_33"));
        assert_eq!(family("mon_41_Summon01_BP").as_deref(), Some("mon_41"));
        assert_eq!(
            family("/Game/Blueprints/Character/Monster/mon_29/Clone2nd/mon_029_BP_Clone")
                .as_deref(),
            Some("mon_29")
        );
        // The kind has to start a word, and a number has to follow.
        assert_eq!(family("Summon_01"), None);
        assert_eq!(family("GarudaBase_HTAISpawnManager2"), None);
        assert_eq!(family("mon_Lamp"), None);

        let key = |key: &str| Family::of_name_key(key).map(|family| family.to_string());
        assert_eq!(key("mon_016_Name").as_deref(), Some("mon_16"));
        assert_eq!(key("boss_33_name").as_deref(), Some("boss_33"));
        assert_eq!(key("boss_33_name_des"), None);
        assert_eq!(key("Npc_mon_016_Name"), None);
        assert_eq!(key("mon_016_02_Name"), None);
    }

    #[test]
    fn spawner_ids_are_written_as_the_wire_sends_them() {
        assert_eq!(
            spawner_key("CA5FB264-4FA7B7BB-EBF4F19D-7EFC85B9").as_deref(),
            Some("ca5fb2644fa7b7bbebf4f19d7efc85b9")
        );
        assert_eq!(
            spawner_key("B401555A410D4EE0216B5F97AE3ABD3E").as_deref(),
            Some("b401555a410d4ee0216b5f97ae3abd3e")
        );
        assert_eq!(spawner_key("None"), None);
        assert_eq!(spawner_key("CA5FB264-4FA7B7BB"), None);
    }

    #[test]
    fn a_stage_row_names_its_stage_wave_and_monster() {
        let (stage, wave, family) = stage_row("Abyss_16_12_0_1_Boss_017_BP").unwrap();
        assert_eq!(
            (stage, wave, family.to_string().as_str()),
            ("Abyss_16_12_0", 1, "boss_17")
        );
        let (stage, wave, family) = stage_row("Abyss_10_10_1_2_mon_04_BP").unwrap();
        assert_eq!(
            (stage, wave, family.to_string().as_str()),
            ("Abyss_10_10_1", 2, "mon_4")
        );
        assert!(stage_row("Abyss_16_12_0_1_BP_Turret").is_none());
        assert!(stage_row("Abyss_16_12_Boss_017_BP").is_none());
        assert!(stage_row("20001").is_none());
    }

    #[test]
    fn monsters_are_listed_with_what_names_them_and_where_they_spawn() {
        let root =
            std::env::temp_dir().join(format!("nte-gamedata-monsters-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |relative: &str, value: Value| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value.to_string()).unwrap();
        };
        let table = |relative: &str, rows: Value| {
            write(&format!("DataTable/{relative}"), json!([{ "Rows": rows }]));
        };
        write(
            "Localization/en/game.json",
            json!({
                "ST_ActorName": {
                    "mon_016_Name": "Haunted Vending Machine",
                    "mon_29_name": "Paper Bag",
                    "boss_17_Name": "Mammon",
                    "boss_17_name_des": "Not a name",
                    "mon_015_Name": "Octowpus"
                },
                "ST_Manual": { "mon_23_handbook": "Eternal Lamp" }
            }),
        );
        table(
            "DT_MonsterManualConfig.json",
            json!({
                "mon_023_BP": {
                    "MonsterName": { "TableId": "/Game/Text/ST_Manual.ST_Manual", "Key": "mon_23_handbook" },
                    "ArraySpawnerID": ["CA5FB264-4FA7B7BB-EBF4F19D-7EFC85B9", "None"]
                },
                "mon_015_BP": {
                    "MonsterName": { "TableId": "/Game/Text/ST_Manual.ST_Manual", "Key": "missing" },
                    "ArraySpawnerID": ["B401555A-410D4EE0-216B5F97-AE3ABD3E"]
                }
            }),
        );
        table(
            "Monster/DT_AISpawnerRefreshConfigCollect.json",
            json!({
                "CA5FB2644FA7B7BBEBF4F19D7EFC85B9": { "SpawnerName": "MonsterBase_Lamp_004_007_AISpawnManager2" },
                "B401555A410D4EE0216B5F97AE3ABD3E": { "SpawnerName": "Monster_mon_099_004_001_Event" },
                "4F388B5D49E7B7CA7B3582BAEACEE1F6": { "SpawnerName": "Monster_mon_40_004_001_Event" },
                "000309834F901DAFAC1319ADF598F7AC": { "SpawnerName": "HTAISpawnManager_QQ_XLNPC_D_080" }
            }),
        );
        let entry = |path: &str, count: u64| json!({ "AITemplate": { "AssetPathName": path }, "Count": count });
        table(
            "CloneSystem/DT_CloneMonsterConfig.json",
            json!({
                "EquipmentCloneMonster_001": { "SpawnWaveEntriesOverride": [
                    { "SpawnEntries": [
                        entry("/Game/Blueprints/Character/Monster/mon_29/Clone2nd/mon_029_BP_Clone.mon_029_BP_Clone_C", 3),
                        entry("/Game/Blueprints/Character/Monster/mon_016/mon_016_BP.mon_016_BP_C", 1),
                        entry("/Game/Blueprints/Props/BP_Turret.BP_Turret_C", 2)
                    ] },
                    { "SpawnEntries": [entry("/Game/X/mon_015_BP.mon_015_BP_C", 9)] }
                ] },
                "Empty_001": { "SpawnWaveEntriesOverride": [] }
            }),
        );
        table(
            "PackData/DT_MonsterPackData.json",
            json!({
                "20000": {},
                "Abyss_16_12_0_1_Boss_017_BP": {},
                "Abyss_10_10_0_2_mon_016_BP": {},
                "Abyss_10_10_0_1_mon_29_BP": {},
                "Abyss_10_10_0_1_mon_016_BP": {}
            }),
        );

        let monsters = generate(&root, "en").unwrap();
        assert_eq!((monsters.from_manual, monsters.from_refresh), (2, 1));
        assert_eq!(monsters.disagreements, ["b401555a410d4ee0216b5f97ae3abd3e"]);
        assert_eq!(monsters.unnamed, ["mon_40"]);
        assert_eq!(
            monsters.render(),
            r#"{
  "names": {
    "mon_15": "Octowpus",
    "mon_16": "Haunted Vending Machine",
    "mon_23": "Eternal Lamp",
    "mon_29": "Paper Bag",
    "boss_17": "Mammon"
  },
  "spawners": {
    "4f388b5d49e7b7ca7b3582baeacee1f6": "mon_40",
    "b401555a410d4ee0216b5f97ae3abd3e": "mon_15",
    "ca5fb2644fa7b7bbebf4f19d7efc85b9": "mon_23"
  },
  "clones": {
    "EquipmentCloneMonster_001": [["mon_29", 3], ["mon_16", 1], ["BP_Turret", 2]]
  },
  "stages": {
    "Abyss_10_10_0": [["mon_16", 1], ["mon_29", 1], ["mon_16", 2]],
    "Abyss_16_12_0": [["boss_17", 1]]
  }
}
"#
        );
        // The same every run, and JSON.
        assert_eq!(monsters.render(), generate(&root, "en").unwrap().render());
        serde_json::from_str::<Value>(&monsters.render()).unwrap();
        // Every field it reads is one the shape check knows.
        crate::shape::prune(&root);
        assert_eq!(monsters.render(), generate(&root, "en").unwrap().render());
        fs::remove_dir_all(root).ok();
    }
}
