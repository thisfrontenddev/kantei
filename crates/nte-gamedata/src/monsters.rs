//! Monsters: what the game calls the thing a hit landed on.
//!
//! A hit names its target by the id of the spawner that made it, with a
//! group and a member number (see `nte_protocol::hits`). Nothing on the
//! wire says which monster that is; the game's data files do, in five
//! ways, written to `monsters.json` as five maps:
//!
//! | Map | Key | Value | Table | Field |
//! | --- | --- | --- | --- | --- |
//! | `names` | family | display name | `ST_ActorName` text | `<kind>_<n>_name` |
//! | | | | `DT_MonsterManualConfig` | `MonsterName` (when the text has no such key) |
//! | `spawners` | spawner id | family | `DT_MonsterManualConfig` | `ArraySpawnerID` |
//! | | | | `Monster/DT_AISpawnerRefreshConfigCollect` | `SpawnerName` (when it holds a family) |
//! | `events` | spawner id | the families a city event spawns | `Monster/DT_AISpawnerRefreshConfigCollect` | `SpawnerName` (when it starts with `CityEvent_`) |
//! | | | | `PackData/DT_MonsterPackData` | the row ids that say `CityEvent` |
//! | `clones` | instance stage | `[family, count]` per spawn entry | `CloneSystem/DT_CloneMonsterConfig` | `SpawnWaveEntriesOverride[0].SpawnEntries` |
//! | `stages` | Beyond the Rails stage | `[family, wave, max health]` per row | `PackData/DT_MonsterPackData` | the row ids, `HPMaxBase` |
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
//! of a run share one id, so the stage decides; a stage with several kinds
//! of monsters tells them apart by `HPMaxBase`, the max health of each row,
//! which the client's hit reports carry. In the tables read, two rows of
//! one stage and wave share a max health only when they are one family
//! (`mon_35_Red_BP` and `mon_35_Blue_BP`); in seven stages the two waves
//! give one max health to two families, and the wire does not say the
//! wave. A part of a monster (the cocoon
//! `Boss_33_Summon`) is in no table with its owner: its family is read from
//! its own class name, the same way.
//!
//! A **city event** (the crimes the player stops in the streets) has
//! spawners of its own, `CityEvent_Gardua_SH_005_003_ModsSpawn`, which no
//! handbook row lists and whose names hold no family. The pack table has
//! rows for the monsters of a city event (`mon_038_BP_World_CityEvent_01`,
//! four of them spelt `CitryEvent`), all of two families that the game
//! shows under one name. Every city-event spawner is written with those
//! families, except the ones that say `NPC`: they spawn the people, not the
//! monsters.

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
const CITY_EVENT_SPAWNER: &str = "cityevent_";
/// How a pack row of a city event's monster says so; the second is the
/// table's own misspelling.
const CITY_EVENT_ROWS: [&str; 2] = ["cityevent", "citryevent"];
const NPC: &str = "npc";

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

/// Whether a spawner's name says it is a city event's, and spawns its
/// monsters rather than the people in it.
fn is_city_event_spawner(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(CITY_EVENT_SPAWNER) && !lower.contains(NPC)
}

/// Whether a pack row's id says it is a city event's monster.
fn is_city_event_row(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    CITY_EVENT_ROWS.iter().any(|marker| lower.contains(marker))
}

/// A row's max health, as a whole number.
fn max_health(row: &Value) -> u64 {
    row.get("HPMaxBase")
        .and_then(Value::as_f64)
        .map_or(0, |health| health.round() as u64)
}

#[derive(Debug, Default)]
pub struct Monsters {
    pub names: BTreeMap<Family, String>,
    /// Spawner id to family.
    pub spawners: BTreeMap<String, Family>,
    /// City-event spawner id to the families a city event spawns.
    pub events: BTreeMap<String, Vec<Family>>,
    /// Instance stage to its first wave's spawn entries: the family, or the
    /// blueprint's name when it holds none, and how many it spawns.
    pub clones: BTreeMap<String, Vec<(String, u64)>>,
    /// Beyond the Rails stage to the monsters its rows list, with the wave
    /// and the max health.
    pub stages: BTreeMap<String, Vec<(Family, u32, u64)>>,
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

    let mut city_spawners = Vec::new();
    for (id, row) in table(REFRESH)? {
        let name = row.get("SpawnerName").and_then(Value::as_str);
        let (Some(key), Some(family)) = (spawner_key(&id), name.and_then(Family::in_name)) else {
            if let (Some(key), Some(name)) = (spawner_key(&id), name) {
                if is_city_event_spawner(name) && !monsters.spawners.contains_key(&key) {
                    city_spawners.push(key);
                }
            }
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

    let mut city_families = Vec::new();
    for (id, row) in &table(PACKS)? {
        if let Some((stage, wave, family)) = stage_row(id) {
            monsters.stages.entry(stage.to_owned()).or_default().push((
                family,
                wave,
                max_health(row),
            ));
        }
        if is_city_event_row(id) {
            city_families.extend(Family::in_name(id));
        }
    }
    // The table's rows come in the order of their ids as text; by wave is
    // the order the stage plays in.
    for rows in monsters.stages.values_mut() {
        rows.sort_by_key(|&(family, wave, _)| (wave, family));
        rows.dedup();
    }
    city_families.sort_unstable();
    city_families.dedup();
    if !city_families.is_empty() {
        for key in city_spawners {
            monsters.events.insert(key, city_families.clone());
        }
    }

    let mut used: Vec<Family> = monsters.spawners.values().copied().collect();
    used.extend(monsters.events.values().flatten());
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
            .map(|&(family, _, _)| family),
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
    /// The file's text: five maps, one entry per line, families by kind and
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
                "events",
                self.events.iter().map(|(id, families)| {
                    let families = families
                        .iter()
                        .map(|family| quoted(&family.to_string()))
                        .collect();
                    (id.clone(), pairs(families))
                }),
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
                        .map(|(family, wave, health)| {
                            format!("[{}, {wave}, {health}]", quoted(&family.to_string()))
                        })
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
    fn a_city_events_spawner_and_monsters_are_known_by_their_names() {
        assert!(is_city_event_spawner(
            "CityEvent_Gardua_SH_005_003_ModsSpawn"
        ));
        assert!(is_city_event_spawner(
            "CityEvent_Gardua_VT_HTModsSpawnManager2"
        ));
        // The people in the event, not its monsters.
        assert!(!is_city_event_spawner(
            "CityEvent_Gardua_IB_001_002_Spawn_NPC"
        ));
        assert!(!is_city_event_spawner(
            "CityEvent_Gardua_IB_001_002_Spawn_npc"
        ));
        assert!(!is_city_event_spawner("Garuda_Street_HTModsSpawnManager2"));

        assert!(is_city_event_row("mon_038_BP_World_CityEvent_01_DataPack0"));
        assert!(is_city_event_row(
            "mon_39_2_BP_World_CitryEvent_Passive_01_DataPack2"
        ));
        assert!(!is_city_event_row("mon_038_BP_World_DataPack0"));

        assert_eq!(max_health(&json!({ "HPMaxBase": 1605157.0 })), 1_605_157);
        assert_eq!(max_health(&json!({ "HPMaxBase": 71347 })), 71_347);
        assert_eq!(max_health(&json!({})), 0);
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
                "000309834F901DAFAC1319ADF598F7AC": { "SpawnerName": "HTAISpawnManager_QQ_XLNPC_D_080" },
                "2383A94B45D2E0FE2EC1788F7FB1CF87": { "SpawnerName": "CityEvent_Gardua_SH_005_003_ModsSpawn" },
                "58D2E51847177F8AB7D6159C89A48A8C": { "SpawnerName": "CityEvent_Gardua_VT_003_003_ModsSpawn" },
                "5D64F1A54E8E1B2A8E9D2E8D6B5B7A1C": { "SpawnerName": "CityEvent_Gardua_IB_001_002_Spawn_NPC" }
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
                "20000": { "HPMaxBase": 999999.0 },
                "Abyss_16_12_0_1_Boss_017_BP": { "HPMaxBase": 5461864.0 },
                "Abyss_10_10_0_2_mon_016_BP": { "HPMaxBase": 1384113.0 },
                "Abyss_10_10_0_1_mon_29_BP": { "HPMaxBase": 384476.0 },
                "Abyss_10_10_0_1_mon_016_BP": { "HPMaxBase": 1384113.0 },
                "mon_038_BP_World_CityEvent_01_DataPack0": { "HPMaxBase": 1000.0 },
                "mon_39_BP_World_CitryEvent_Passive_02_DataPack3": { "HPMaxBase": 2000.0 },
                "mon_038_2_BP_World_CityEvent_02_DataPack7": { "HPMaxBase": 329069.0 }
            }),
        );

        let monsters = generate(&root, "en").unwrap();
        assert_eq!((monsters.from_manual, monsters.from_refresh), (2, 1));
        assert_eq!(monsters.disagreements, ["b401555a410d4ee0216b5f97ae3abd3e"]);
        assert_eq!(monsters.unnamed, ["mon_38", "mon_39", "mon_40"]);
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
  "events": {
    "2383a94b45d2e0fe2ec1788f7fb1cf87": ["mon_38", "mon_39"],
    "58d2e51847177f8ab7d6159c89a48a8c": ["mon_38", "mon_39"]
  },
  "clones": {
    "EquipmentCloneMonster_001": [["mon_29", 3], ["mon_16", 1], ["BP_Turret", 2]]
  },
  "stages": {
    "Abyss_10_10_0": [["mon_16", 1, 1384113], ["mon_29", 1, 384476], ["mon_16", 2, 1384113]],
    "Abyss_16_12_0": [["boss_17", 1, 5461864]]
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
