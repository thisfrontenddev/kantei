//! Builds the app's lookup tables from the game's own data files.
//!
//! The network data names everything by internal id. What the game shows
//! for an id is in its data tables and text, which the community project
//! github.com/Waifus-Grace/NTE_Assets extracts after each patch. A clone of
//! it is kept outside this repository (see [`default_assets`]). This crate
//! reads that folder and writes the tables the engine embeds:
//!
//! - `names.json`: characters, arcs, items and pull boards, by id, with
//!   the rank the game gives them.
//! - `instances.json`: instances by id, with the game's name for their kind.
//! - `source.json`: which commit of the game data, game version and
//!   language the two came from.
//! - `kits.json`: what the game says each character's abilities do; see
//!   [`kits`].
//! - `effects.json`: the gameplay effects hit reports name by number; see
//!   [`effects`].
//! - `buffs.json`: the buffs the game shows, by the class the traffic names;
//!   see [`buffs`].
//! - `monsters.json`: what names the target of a hit; see [`monsters`].
//!
//! Where each value comes from:
//!
//! | Ids | Table | Name | Rank |
//! | --- | --- | --- | --- |
//! | characters | `Character/DT_Character` | `ItemName` | `ItemQuality` |
//! | arcs | `Fork/DT_ForkItemData` | `ItemName` | `ItemQuality` |
//! | items | `Inventory/DT_ItemConfig` | `ItemName` | `ItemQuality` |
//! | boards | `Monopoly/DT_MonopolyCellDataTable` | `ST_Ui` text | none |
//! | instances | `CloneSystem/CloneSystemDataTable` | `CloneName` | |
//! | Beyond the Rails | `ST_AbyssBattle` text | `Abyss_<n>_name` | |
//! | world bosses | `DT_GameplayEntrance` rows `WorldBoss_Boss<n>` | `ST_ActorName` text `boss_<n>_name` | |
//!
//! A rank is the letter `Inventory/DT_ItemQuality` gives a quality (`S`,
//! `A`, `B`, ...). An instance's kind is the `TypeText` of the
//! `CloneSystem/DT_CloneOverviewRow` row that lists its `CloneType`. A
//! world boss is not an instance to the game: its arena is a marked part of
//! the open world, listed in `DT_GameplayEntrance`. The row holds no name;
//! the boss's is the text `boss_<n>_name`, and the kind is what the game's
//! reward texts (`ST_Output`, `worldboss_<m>_drop`) put before that name:
//! "Anomaly Hunt: Nestbound Bird".
//!
//! The extraction can lag behind the game, and its text can lag behind its
//! data tables: an id the tables know but the text does not name yet is
//! reported, and takes its name from the hand-kept `names.fallback.json`
//! when that has one (its rank still comes from the data table when the id
//! has a row there). A fallback the game data has caught up with is
//! reported too, so it can be deleted.
//!
//! A row the generator cannot read is passed over, so it has to be sure of
//! the shape of what it reads: call [`shape::check`] first, which names every
//! table and field that is not as expected. [`drops`] then tells what a run
//! found much less of than the one before.

pub mod buffs;
pub mod drops;
pub mod effects;
pub mod icons;
pub mod kits;
pub mod monsters;
pub mod shape;
pub mod survey;
mod text;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

pub use text::{Localization, TEXT_FALLBACK_FILE};

/// File names inside the engine's data directory.
pub const NAMES_FILE: &str = "names.json";
pub const INSTANCES_FILE: &str = "instances.json";
pub const SOURCE_FILE: &str = "source.json";
pub const FALLBACK_FILE: &str = "names.fallback.json";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not valid JSON: {source}")]
    Json {
        path: String,
        source: serde_json::Error,
    },
    #[error("{path}: {what}")]
    Shape { path: String, what: String },
    #[error("the game data is not in the shape the generator reads:{}", bullets(.0))]
    Changed(Vec<shape::Problem>),
}

fn bullets(problems: &[shape::Problem]) -> String {
    problems
        .iter()
        .map(|problem| format!("\n- {problem}"))
        .collect()
}

impl Error {
    fn shape(path: &Path, what: &str) -> Self {
        Self::Shape {
            path: path.display().to_string(),
            what: what.to_owned(),
        }
    }
}

fn read_json(path: &Path) -> Result<Value, Error> {
    let text = fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    // Some extracted files start with a byte-order mark.
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|source| Error::Json {
        path: path.display().to_string(),
        source,
    })
}

/// The rows of an extracted data table: `[ { "Rows": { "<id>": { ... } } } ]`.
fn rows(path: &Path) -> Result<Map<String, Value>, Error> {
    let mut value = read_json(path)?;
    let table = match &mut value {
        Value::Array(parts) => parts.first_mut(),
        other => Some(other),
    };
    match table
        .and_then(|table| table.get_mut("Rows"))
        .map(Value::take)
    {
        Some(Value::Object(rows)) => Ok(rows),
        _ => Err(Error::shape(
            path,
            "expected a data table with a Rows object",
        )),
    }
}

/// `EItemQuality::ITEM_QUALITY_ORANGE` -> `ITEM_QUALITY_ORANGE`.
fn enum_value(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(|text| text.rsplit("::").next().unwrap_or(text))
}

/// One id's entry in `names.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameEntry {
    pub name: String,
    pub rank: Option<String>,
}

/// One id's entry in `instances.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceEntry {
    pub name: Option<String>,
    pub category: Option<String>,
}

/// What a run found, for the person running it.
#[derive(Debug, Default)]
pub struct Report {
    /// The commit the assets' clone is at, when the folder is a git clone.
    pub commit: Option<String>,
    /// The `Version:` line of the assets' README, such as `1.6.6 (CN)`.
    pub version: Option<String>,
    pub language: String,
    pub characters: usize,
    pub arcs: usize,
    pub items: usize,
    pub boards: usize,
    /// Characters, arcs and boards the tables list but the text does not
    /// name, after the fallbacks. Shown by id in the app.
    pub unnamed: Vec<String>,
    /// How many plain items have no name in this language.
    pub unnamed_items: usize,
    /// Fallback ids that supplied a name.
    pub fallbacks_used: Vec<String>,
    /// Fallback ids the game data now names itself: `(id, fallback, game)`.
    pub fallbacks_redundant: Vec<(String, String, String)>,
    /// Ids that differ only in letter case from one already taken.
    pub collisions: Vec<String>,
}

#[derive(Debug)]
pub struct Tables {
    pub names: BTreeMap<String, NameEntry>,
    pub instances: BTreeMap<String, InstanceEntry>,
    pub report: Report,
}

/// The three files, as text.
#[derive(Debug, PartialEq, Eq)]
pub struct Files {
    pub names: String,
    pub instances: String,
    pub source: String,
}

impl Files {
    pub fn each(&self) -> [(&'static str, &str); 3] {
        [
            (NAMES_FILE, &self.names),
            (INSTANCES_FILE, &self.instances),
            (SOURCE_FILE, &self.source),
        ]
    }
}

/// Ids are compared without regard to letter case, as the game does: the
/// item table has `Fashion_glide_1036` where the pull history says
/// `Fashion_Glide_1036`.
#[derive(Default)]
struct NameTable {
    entries: BTreeMap<String, NameEntry>,
    taken: HashSet<String>,
    collisions: Vec<String>,
}

impl NameTable {
    fn has(&self, id: &str) -> bool {
        self.taken.contains(&id.to_ascii_lowercase())
    }

    fn get(&self, id: &str) -> Option<&NameEntry> {
        self.entries
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(id))
            .map(|(_, entry)| entry)
    }

    /// Adds an entry unless the id is taken; says whether it was added.
    fn add(&mut self, id: &str, entry: NameEntry) -> bool {
        if !self.taken.insert(id.to_ascii_lowercase()) {
            if !self.entries.contains_key(id) {
                self.collisions.push(id.to_owned());
            }
            return false;
        }
        self.entries.insert(id.to_owned(), entry);
        true
    }
}

/// Board ids whose text key does not use the id's own suffix.
const BOARD_KEY_ALIASES: [(&str, &str); 2] = [("permanent", "changzhu"), ("anhunqu", "ahq")];
const BOARD_ID_PREFIX: &str = "Lottery_";
const BOARD_KEY_PREFIX: &str = "lottery_kachimingcheng_";

/// What a cosmetic is, from its id: `Fashion_glide_1036` belongs to
/// character 1036. The item's own name ("Scarlet Sash") says neither.
const COSMETIC_KINDS: [(&str, &str); 2] = [
    ("fashion_glide_", "glider skin"),
    ("fashion_character_", "outfit"),
];

/// Named rows by id, and the rows without a name: their ids and ranks.
type ItemRows = (Vec<(String, NameEntry)>, Vec<(String, Option<String>)>);

struct Assets<'a> {
    root: &'a Path,
    text: Localization,
}

impl Assets<'_> {
    fn table(&self, relative: &str) -> PathBuf {
        self.root.join("DataTable").join(relative)
    }

    /// Quality id (`ITEM_QUALITY_ORANGE`) to rank letter (`S`).
    fn ranks(&self) -> Result<HashMap<String, String>, Error> {
        Ok(rows(&self.table("Inventory/DT_ItemQuality.json"))?
            .iter()
            .filter_map(|(id, row)| {
                let letter = self.text.text(row.get("QualityText")?)?;
                Some((id.clone(), letter.to_owned()))
            })
            .collect())
    }

    /// The named rows of an item-like table, and the ids left without a name.
    fn item_rows(
        &self,
        relative: &str,
        ranks: &HashMap<String, String>,
    ) -> Result<ItemRows, Error> {
        let mut named = Vec::new();
        let mut unnamed = Vec::new();
        for (id, row) in rows(&self.table(relative))? {
            let name = row.get("ItemName").and_then(|field| self.text.text(field));
            let rank = row
                .get("ItemQuality")
                .and_then(enum_value)
                .and_then(|quality| ranks.get(quality))
                .cloned();
            match name {
                Some(name) => {
                    named.push((
                        id,
                        NameEntry {
                            name: name.to_owned(),
                            rank,
                        },
                    ));
                }
                None => unnamed.push((id, rank)),
            }
        }
        Ok((named, unnamed))
    }

    /// Every board id the board's cells hand out rewards for.
    fn board_ids(&self) -> Result<BTreeSet<String>, Error> {
        let mut ids = BTreeSet::new();
        for row in rows(&self.table("Monopoly/DT_MonopolyCellDataTable.json"))?.values() {
            let pools = row.get("PoolDropDatas").and_then(Value::as_array);
            for pool in pools.into_iter().flatten() {
                if let Some(id) = pool.get("Key").and_then(Value::as_str) {
                    if id.starts_with(BOARD_ID_PREFIX) {
                        ids.insert(id.to_owned());
                    }
                }
            }
        }
        Ok(ids)
    }

    /// Board names by lower-case key suffix: `yeermu` -> `Android Dreams`.
    fn board_names(&self) -> HashMap<String, String> {
        self.text
            .table("ST_Ui")
            .into_iter()
            .filter_map(|(key, _)| {
                let lower = key.to_ascii_lowercase();
                let suffix = lower.strip_prefix(BOARD_KEY_PREFIX)?;
                let name = self.text.lookup("ST_Ui", key)?;
                Some((suffix.to_owned(), name.to_owned()))
            })
            .collect()
    }

    fn version(&self) -> Option<String> {
        let readme = fs::read_to_string(self.root.join("README.md")).ok()?;
        readme.lines().find_map(|line| {
            let rest = line
                .trim_start_matches(['>', ' '])
                .strip_prefix("Version:")?;
            Some(rest.trim().to_owned())
        })
    }
}

/// The upstream repository of the game data, as `source.json` names it.
pub const UPSTREAM: &str = "https://github.com/Waifus-Grace/NTE_Assets";

/// Names the folder of the game data when `--assets` does not.
pub const ASSETS_VARIABLE: &str = "KANTEI_ASSETS";

/// Where the game data is when nobody says: the folder `KANTEI_ASSETS`
/// names, else `Projects/nte-assets` in the user's home folder. One clone
/// there serves the main checkout and every worktree.
pub fn default_assets() -> PathBuf {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(folder) = set(ASSETS_VARIABLE) {
        return PathBuf::from(folder);
    }
    let home = set("USERPROFILE")
        .or_else(|| set("HOME"))
        .unwrap_or_default();
    PathBuf::from(home).join("Projects").join("nte-assets")
}

/// The commit a git clone at `assets` has checked out, read from its `.git`
/// folder. `None` when the folder is no clone of its own.
pub fn commit(assets: &Path) -> Option<String> {
    let git = assets.join(".git");
    let is_commit = |text: &str| text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit());
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(branch) = head.strip_prefix("ref: ") else {
        return is_commit(head).then(|| head.to_owned());
    };
    if let Ok(text) = fs::read_to_string(git.join(branch)) {
        let text = text.trim();
        return is_commit(text).then(|| text.to_owned());
    }
    // A branch that git has packed is a line of this file: `<commit> <name>`.
    let packed = fs::read_to_string(git.join("packed-refs")).ok()?;
    packed.lines().find_map(|line| {
        let (id, name) = line.split_once(' ')?;
        (name == branch && is_commit(id)).then(|| id.to_owned())
    })
}

/// Reads the assets under `assets` and builds the tables in `language`.
/// `fallback` is the text of `names.fallback.json`, when there is one.
pub fn generate(assets: &Path, language: &str, fallback: Option<&str>) -> Result<Tables, Error> {
    let assets = Assets {
        root: assets,
        text: Localization::load(assets, language)?,
    };
    let mut report = Report {
        commit: commit(assets.root),
        version: assets.version(),
        language: language.to_owned(),
        ..Report::default()
    };
    let ranks = assets.ranks()?;
    let mut names = NameTable::default();
    let mut unnamed = Vec::new();
    // Ranks of the rows the text does not name, by id in lower case: a
    // fallback supplies the name, the game data still knows the rank.
    let mut unnamed_ranks = HashMap::new();
    let mut note_unnamed = |missing: &[(String, Option<String>)]| {
        for (id, rank) in missing {
            if let Some(rank) = rank {
                unnamed_ranks.insert(id.to_ascii_lowercase(), rank.clone());
            }
        }
    };

    let (characters, missing) = assets.item_rows("Character/DT_Character.json", &ranks)?;
    note_unnamed(&missing);
    unnamed.extend(missing.into_iter().map(|(id, _)| id));
    for (id, entry) in characters {
        report.characters += usize::from(names.add(&id, entry));
    }

    let (arcs, missing) = assets.item_rows("Fork/DT_ForkItemData.json", &ranks)?;
    note_unnamed(&missing);
    unnamed.extend(missing.into_iter().map(|(id, _)| id));
    for (id, entry) in arcs {
        report.arcs += usize::from(names.add(&id, entry));
    }

    let (items, missing) = assets.item_rows("Inventory/DT_ItemConfig.json", &ranks)?;
    note_unnamed(&missing);
    report.unnamed_items = missing.iter().filter(|(id, _)| !names.has(id)).count();
    for (id, mut entry) in items {
        if let Some(owner) = cosmetic_owner(&id, &names) {
            entry.name = format!("{} ({owner})", entry.name);
        }
        report.items += usize::from(names.add(&id, entry));
    }

    let board_names = assets.board_names();
    let mut named_suffixes = HashSet::new();
    for id in assets.board_ids()? {
        let suffix = id[BOARD_ID_PREFIX.len()..].to_ascii_lowercase();
        let key = BOARD_KEY_ALIASES
            .iter()
            .find(|(from, _)| *from == suffix)
            .map_or(suffix.as_str(), |&(_, to)| to);
        match board_names.get(key) {
            Some(name) => {
                named_suffixes.insert(key.to_owned());
                let entry = NameEntry {
                    name: name.clone(),
                    rank: None,
                };
                report.boards += usize::from(names.add(&id, entry));
            }
            None => unnamed.push(id),
        }
    }
    // Boards the text names but no cell lists (the permanent board is one):
    // their ids follow from the text key.
    let mut rest: Vec<_> = board_names
        .iter()
        .filter(|(suffix, _)| !named_suffixes.contains(*suffix))
        .collect();
    rest.sort();
    for (suffix, name) in rest {
        let suffix = BOARD_KEY_ALIASES
            .iter()
            .find(|(_, to)| to == suffix)
            .map_or(suffix.as_str(), |&(from, _)| from);
        let id = format!("{BOARD_ID_PREFIX}{}", capitalised(suffix));
        let entry = NameEntry {
            name: name.clone(),
            rank: None,
        };
        report.boards += usize::from(names.add(&id, entry));
    }

    if let Some(fallback) = fallback {
        apply_fallback(fallback, &unnamed_ranks, &mut names, &mut report)?;
    }
    report.unnamed = unnamed.into_iter().filter(|id| !names.has(id)).collect();
    report.unnamed.sort();
    report.collisions = std::mem::take(&mut names.collisions);

    Ok(Tables {
        names: names.entries,
        instances: instances(&assets)?,
        report,
    })
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// "Zankou glider skin" for `Fashion_glide_1036` when 1036 is a known
/// character.
fn cosmetic_owner(id: &str, names: &NameTable) -> Option<String> {
    let lower = id.to_ascii_lowercase();
    let (rest, kind) = COSMETIC_KINDS
        .iter()
        .find_map(|&(prefix, kind)| Some((lower.strip_prefix(prefix)?, kind)))?;
    let character: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let owner = names.get(&character)?;
    Some(format!("{} {kind}", owner.name))
}

fn apply_fallback(
    text: &str,
    game_ranks: &HashMap<String, String>,
    names: &mut NameTable,
    report: &mut Report,
) -> Result<(), Error> {
    let path = Path::new(FALLBACK_FILE);
    let value: Value = serde_json::from_str(text).map_err(|source| Error::Json {
        path: FALLBACK_FILE.to_owned(),
        source,
    })?;
    let Value::Object(entries) = value else {
        return Err(Error::shape(path, "expected an object of ids"));
    };
    for (id, entry) in entries {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            return Err(Error::shape(path, &format!("\"{id}\" has no name")));
        };
        if let Some(known) = names.get(&id) {
            report
                .fallbacks_redundant
                .push((id, name.to_owned(), known.name.clone()));
            continue;
        }
        // The game's rank for the id wins over the fallback's.
        let rank = game_ranks
            .get(&id.to_ascii_lowercase())
            .cloned()
            .or_else(|| entry.get("rank").and_then(Value::as_str).map(str::to_owned));
        names.add(
            &id,
            NameEntry {
                name: name.to_owned(),
                rank,
            },
        );
        report.fallbacks_used.push(id);
    }
    Ok(())
}

const ABYSS_TABLE: &str = "ST_AbyssBattle";
const ABYSS_TYPE: &str = "Abyss";
const WORLD_BOSS_PREFIX: &str = "WorldBoss_Boss";
const ACTOR_NAMES: &str = "ST_ActorName";
const REWARD_TEXTS: &str = "ST_Output";

/// What a reward text puts before a boss's name: `Anomaly Hunt` in
/// `Anomaly Hunt: Nestbound Bird` and in `Anomaly Hunt "Serenetti"`.
fn activity_before<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let before = text
        .trim()
        .trim_end_matches('"')
        .strip_suffix(name)?
        .trim_end_matches(|c: char| c == '"' || c == ':' || c.is_whitespace());
    (!before.is_empty()).then_some(before)
}

/// The world bosses: rows `WorldBoss_Boss<n>` of the table of marked parts
/// of the open world.
fn world_bosses(
    assets: &Assets,
    instances: &mut BTreeMap<String, InstanceEntry>,
) -> Result<(), Error> {
    let names = assets.text.table(ACTOR_NAMES);
    let rewards: Vec<&str> = assets
        .text
        .table(REWARD_TEXTS)
        .into_iter()
        .filter(|(key, _)| {
            let key = key.to_ascii_lowercase();
            key.starts_with("worldboss_") && key.ends_with("_drop")
        })
        .map(|(_, text)| text)
        .collect();
    for id in rows(&assets.table("DT_GameplayEntrance.json"))?.keys() {
        let Some(number) = id
            .strip_prefix(WORLD_BOSS_PREFIX)
            .filter(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let key = format!("boss_{number}_name");
        let Some(name) = names
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(&key))
            .map(|(_, name)| name.trim())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let category = rewards.iter().find_map(|text| activity_before(text, name));
        instances.insert(
            id.clone(),
            InstanceEntry {
                name: Some(name.to_owned()),
                category: category.map(str::to_owned),
            },
        );
    }
    Ok(())
}

fn instances(assets: &Assets) -> Result<BTreeMap<String, InstanceEntry>, Error> {
    // Clone type (`Trial_Clone`) to the game's name for that kind.
    let mut categories = HashMap::new();
    for row in rows(&assets.table("CloneSystem/DT_CloneOverviewRow.json"))?.values() {
        let Some(label) = row
            .get("TypeText")
            .and_then(|field| assets.text.text(field))
        else {
            continue;
        };
        let types = row.get("CloneType").and_then(Value::as_array);
        for kind in types.into_iter().flatten().filter_map(enum_value) {
            categories.insert(kind.to_owned(), label.to_owned());
        }
    }

    let mut instances = BTreeMap::new();
    for (id, row) in rows(&assets.table("CloneSystem/CloneSystemDataTable.json"))? {
        let name = row
            .get("CloneName")
            .and_then(|field| assets.text.text(field));
        let category = row
            .get("CloneType")
            .and_then(enum_value)
            .and_then(|kind| categories.get(kind));
        if name.is_some() || category.is_some() {
            instances.insert(
                id,
                InstanceEntry {
                    name: name.map(str::to_owned),
                    category: category.cloned(),
                },
            );
        }
    }

    // Beyond the Rails stages have no data table in the extraction; their
    // names are the text keys `Abyss_<n>_name`.
    for (key, _) in assets.text.table(ABYSS_TABLE) {
        let Some(id) = key.get(..key.len().saturating_sub(5)).filter(|id| {
            key[id.len()..].eq_ignore_ascii_case("_name")
                && id.strip_prefix("Abyss_").is_some_and(|number| {
                    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
                })
        }) else {
            continue;
        };
        if let Some(name) = assets.text.lookup(ABYSS_TABLE, key) {
            instances.insert(
                id.to_owned(),
                InstanceEntry {
                    name: Some(name.to_owned()),
                    category: categories.get(ABYSS_TYPE).cloned(),
                },
            );
        }
    }
    world_bosses(assets, &mut instances)?;
    Ok(instances)
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a string always serialises")
}

/// One entry per line, ids in order, so a patch shows up as a small diff.
fn render_object(lines: impl Iterator<Item = (String, Vec<(&'static str, String)>)>) -> String {
    let body: Vec<String> = lines
        .map(|(id, fields)| {
            let fields: Vec<String> = fields
                .into_iter()
                .map(|(field, value)| format!("{}: {}", quoted(field), quoted(&value)))
                .collect();
            format!("  {}: {{ {} }}", quoted(&id), fields.join(", "))
        })
        .collect();
    format!("{{\n{}\n}}\n", body.join(",\n"))
}

impl Tables {
    pub fn render(&self) -> Files {
        let names = render_object(self.names.iter().map(|(id, entry)| {
            let mut fields = vec![("name", entry.name.clone())];
            fields.extend(entry.rank.clone().map(|rank| ("rank", rank)));
            (id.clone(), fields)
        }));
        let instances = render_object(self.instances.iter().map(|(id, entry)| {
            let mut fields = Vec::new();
            fields.extend(entry.name.clone().map(|name| ("name", name)));
            fields.extend(
                entry
                    .category
                    .clone()
                    .map(|category| ("category", category)),
            );
            (id.clone(), fields)
        }));
        let source = format!(
            "{{\n  \"assets\": {},\n  \"commit\": {},\n  \"gameVersion\": {},\n  \"language\": {},\n  \"names\": {},\n  \"instances\": {}\n}}\n",
            quoted(UPSTREAM),
            self.report.commit.as_deref().map_or("null".to_owned(), quoted),
            self.report.version.as_deref().map_or("null".to_owned(), quoted),
            quoted(&self.report.language),
            self.names.len(),
            self.instances.len(),
        );
        Files {
            names,
            instances,
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A small assets folder with one of everything the generator reads.
    fn assets(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("nte-gamedata-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |relative: &str, value: Value| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
        };
        let text = |table: &str, key: &str| json!({ "TableId": format!("/Game/Text/{table}.{table}"), "Key": key, "SourceString": "源" });
        let table = |rows: Value| json!([{ "Type": "DataTable", "Rows": rows }]);
        let item = |table_name: &str, key: &str, quality: &str| json!({ "ItemName": text(table_name, key), "ItemQuality": format!("EItemQuality::{quality}") });

        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("README.md"),
            "# NTE_Assets\n\n> Version: 9.9.9 (CN)\n",
        )
        .unwrap();
        write(
            "Localization/en/game.json",
            json!({
                "": { "fork_Kite_name": "Watch Your Heads!" },
                "ST_Common": { "Q_S": "S", "Q_A": "A" },
                "ST_Player": { "Role_Name_036": "Zankou", "Role_Name_044": " " },
                "ST_Item": { "Dice_ticket_01_name": "Warp Piece", "Glide_7_Name": "Scarlet Sash", "untranslated": "测试道具" },
                "ST_Ui": {
                    "Lottery_Kachimingcheng_yeermu": "Android Dreams",
                    "Lottery_Kachimingcheng_changzhu": "Strange Encounters",
                    "Lottery_kachimingcheng_kaesi": "Forsaken Path",
                    "Overview_Console": "Console",
                    "Overview_Abyss": "Beyond the Rails"
                },
                "ST_Clone": { "DLC_equipment_001_Name": "Clock Tricks" },
                "ST_AbyssBattle": { "Abyss_16_name": "Heart Circle", "Abyss_16_des": "not a name", "Abyss_tip_name": "not a stage" },
                "ST_ActorName": { "boss_33_name": "Nestbound Bird", "boss_08_Name": "Swallowtail" },
                "ST_Output": { "worldboss_06_drop": "Anomaly Hunt: Nestbound Bird", "worldboss_02_drop": "Anomaly Hunt \"Swallowtail\"", "WorldBoss_33_name": "Anomaly Commission: Call of the Lost" }
            }),
        );
        write(
            "DataTable/Inventory/DT_ItemQuality.json",
            table(json!({
                "ITEM_QUALITY_ORANGE": { "QualityText": text("ST_Common", "Q_S") },
                "ITEM_QUALITY_PURPLE": { "QualityText": text("ST_Common", "Q_A") }
            })),
        );
        write(
            "DataTable/Character/DT_Character.json",
            table(json!({
                "1036": item("ST_Player", "Role_Name_036", "ITEM_QUALITY_ORANGE"),
                "1044": item("ST_Player", "Role_Name_044", "ITEM_QUALITY_ORANGE"),
                "1078": item("ST_Player", "Role_Name_078", "ITEM_QUALITY_ORANGE")
            })),
        );
        write(
            "DataTable/Fork/DT_ForkItemData.json",
            table(json!({ "fork_Kite": item("ST_Fork", "fork_Kite_name", "ITEM_QUALITY_PURPLE") })),
        );
        write(
            "DataTable/Inventory/DT_ItemConfig.json",
            table(json!({
                "Dice_ticket_01": item("ST_Item", "Dice_ticket_01_name", "ITEM_QUALITY_ORANGE"),
                "Fashion_glide_1036": item("ST_Item", "Glide_7_Name", "ITEM_QUALITY_PURPLE"),
                "FORK_KITE": item("ST_Item", "Dice_ticket_01_name", "ITEM_QUALITY_ORANGE"),
                "test_item": item("ST_Item", "untranslated", "ITEM_QUALITY_UNKNOWN")
            })),
        );
        write(
            "DataTable/Monopoly/DT_MonopolyCellDataTable.json",
            table(json!({
                "0": { "PoolDropDatas": [] },
                "1": { "PoolDropDatas": [
                    { "Key": "Lottery_YeErMu", "Value": {} },
                    { "Key": "Lottery_Nixia", "Value": {} },
                    { "Key": "NotABoard", "Value": {} }
                ] }
            })),
        );
        write(
            "DataTable/CloneSystem/DT_CloneOverviewRow.json",
            table(json!({
                "4": { "TypeText": text("ST_Ui", "Overview_Console"), "CloneType": ["ECloneType::AirCurtain_Clone"] },
                "6": { "TypeText": text("ST_Ui", "Overview_Abyss"), "CloneType": ["ECloneType::Abyss"] }
            })),
        );
        write(
            "DataTable/CloneSystem/CloneSystemDataTable.json",
            table(json!({
                "DLC_equipment_001": { "CloneName": text("ST_Clone", "DLC_equipment_001_Name"), "CloneType": "ECloneType::AirCurtain_Clone" },
                "DLC_equipment_009": { "CloneName": text("ST_Clone", "DLC_equipment_009_Name"), "CloneType": "ECloneType::AirCurtain_Clone" },
                "TeachClone": { "CloneName": { "CultureInvariantString": null }, "CloneType": "ECloneType::Trial_Player_Clone" }
            })),
        );
        write(
            "DataTable/DT_GameplayEntrance.json",
            table(json!({
                "WorldBoss_Boss33": { "EntryTeleportID": "WorldBoss_33_Entrance" },
                "WorldBoss_Boss08": { "EntryTeleportID": "None" },
                "WorldBoss_Boss99": { "EntryTeleportID": "None" },
                "BusStop": { "EntryTeleportID": "None" }
            })),
        );
        root
    }

    fn entry(name: &str, rank: Option<&str>) -> NameEntry {
        NameEntry {
            name: name.to_owned(),
            rank: rank.map(str::to_owned),
        }
    }

    #[test]
    fn names_and_ranks_come_from_the_game_tables() {
        let root = assets("names");
        let tables = generate(&root, "en", None).unwrap();
        let names = &tables.names;

        assert_eq!(names["1036"], entry("Zankou", Some("S")));
        // Found although the data names a table the text does not have.
        assert_eq!(names["fork_Kite"], entry("Watch Your Heads!", Some("A")));
        assert_eq!(names["Dice_ticket_01"], entry("Warp Piece", Some("S")));
        // A cosmetic says whose it is and what it is.
        assert_eq!(
            names["Fashion_glide_1036"],
            entry("Scarlet Sash (Zankou glider skin)", Some("A"))
        );
        // Boards: by the cells' ids, then the ones only the text knows.
        assert_eq!(names["Lottery_YeErMu"], entry("Android Dreams", None));
        assert_eq!(
            names["Lottery_Permanent"],
            entry("Strange Encounters", None)
        );
        assert_eq!(names["Lottery_Kaesi"], entry("Forsaken Path", None));

        let report = &tables.report;
        assert_eq!(report.version.as_deref(), Some("9.9.9 (CN)"));
        assert_eq!(
            (report.characters, report.arcs, report.items, report.boards),
            (1, 1, 2, 3)
        );
        // Blank, missing and untranslated names leave the id unnamed.
        assert_eq!(report.unnamed, ["1044", "1078", "Lottery_Nixia"]);
        assert_eq!(report.unnamed_items, 1);
        assert!(!names.contains_key("test_item"));
        // The same id in other letter case is one id: the first wins.
        assert_eq!(report.collisions, ["FORK_KITE"]);
        assert!(!names.contains_key("FORK_KITE"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn fallbacks_fill_gaps_and_are_flagged_once_the_game_data_catches_up() {
        let root = assets("fallback");
        let fallback = r#"{
            "1078": { "name": "Nitsa", "rank": "B" },
            "lottery_nixia": { "name": "Theory of Fluidity" },
            "9999": { "name": "Nobody", "rank": "B" },
            "1036": { "name": "Old Name", "rank": "S" }
        }"#;
        let tables = generate(&root, "en", Some(fallback)).unwrap();
        // The data table lists 1078 with a rank, which wins; it knows
        // nothing of 9999, which keeps the fallback's.
        assert_eq!(tables.names["1078"], entry("Nitsa", Some("S")));
        assert_eq!(tables.names["9999"], entry("Nobody", Some("B")));
        assert_eq!(
            tables.names["lottery_nixia"],
            entry("Theory of Fluidity", None)
        );
        assert_eq!(tables.names["1036"].name, "Zankou");

        let report = &tables.report;
        assert_eq!(report.fallbacks_used, ["1078", "9999", "lottery_nixia"]);
        assert_eq!(
            report.fallbacks_redundant,
            [(
                "1036".to_owned(),
                "Old Name".to_owned(),
                "Zankou".to_owned()
            )]
        );
        assert_eq!(report.unnamed, ["1044"]);

        let error = generate(&root, "en", Some(r#"{ "1": {} }"#)).unwrap_err();
        assert!(error.to_string().contains("has no name"), "{error}");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn the_commit_of_the_game_data_is_written() {
        let root = assets("commit");
        // No clone of its own: nothing is known.
        assert_eq!(commit(&root), None);
        let files = generate(&root, "en", None).unwrap().render();
        assert!(
            files.source.contains("\"commit\": null"),
            "{}",
            files.source
        );

        let (one, two) = ("1".repeat(40), "2".repeat(40));
        let git = root.join(".git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(
            git.join("packed-refs"),
            format!("# pack-refs with: peeled\n{two} refs/heads/other\n{one} refs/heads/main\n"),
        )
        .unwrap();
        assert_eq!(commit(&root), Some(one.clone()));
        // The branch's own file is newer than the packed one.
        fs::write(git.join("refs/heads/main"), format!("{two}\n")).unwrap();
        assert_eq!(commit(&root), Some(two.clone()));
        // No branch: the commit itself.
        fs::write(git.join("HEAD"), format!("{one}\n")).unwrap();
        assert_eq!(commit(&root), Some(one.clone()));
        let files = generate(&root, "en", None).unwrap().render();
        assert!(
            files.source.contains(&format!("\"commit\": \"{one}\"")),
            "{}",
            files.source
        );
        assert!(files.source.contains(UPSTREAM));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn instances_carry_the_games_name_for_their_kind() {
        let root = assets("instances");
        let tables = generate(&root, "en", None).unwrap();
        let instance = |name: Option<&str>, category: Option<&str>| InstanceEntry {
            name: name.map(str::to_owned),
            category: category.map(str::to_owned),
        };
        assert_eq!(
            tables.instances["DLC_equipment_001"],
            instance(Some("Clock Tricks"), Some("Console"))
        );
        // Known kind, no name yet.
        assert_eq!(
            tables.instances["DLC_equipment_009"],
            instance(None, Some("Console"))
        );
        assert_eq!(
            tables.instances["Abyss_16"],
            instance(Some("Heart Circle"), Some("Beyond the Rails"))
        );
        // A world boss takes its name from the boss, and its kind from
        // what the reward texts call the fight.
        assert_eq!(
            tables.instances["WorldBoss_Boss33"],
            instance(Some("Nestbound Bird"), Some("Anomaly Hunt"))
        );
        assert_eq!(
            tables.instances["WorldBoss_Boss08"],
            instance(Some("Swallowtail"), Some("Anomaly Hunt"))
        );
        // Nothing known about it: left out.
        assert_eq!(tables.instances.len(), 5);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn files_are_one_entry_per_line_and_the_same_every_run() {
        let root = assets("render");
        let files = generate(&root, "en", None).unwrap().render();
        assert_eq!(files, generate(&root, "en", None).unwrap().render());
        assert!(files
            .names
            .starts_with("{\n  \"1036\": { \"name\": \"Zankou\", \"rank\": \"S\" },\n"));
        assert!(files.names.ends_with("}\n"));
        assert!(files
            .instances
            .contains("  \"DLC_equipment_009\": { \"category\": \"Console\" },\n"));
        assert!(files.instances.ends_with(
            "  \"WorldBoss_Boss33\": { \"name\": \"Nestbound Bird\", \"category\": \"Anomaly Hunt\" }\n}\n"
        ));
        assert!(files.source.contains("\"gameVersion\": \"9.9.9 (CN)\""));
        // Every file is JSON the engine can read back.
        for (name, text) in files.each() {
            serde_json::from_str::<Value>(text).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
        // Every field it reads is one the shape check knows.
        crate::shape::prune(&root);
        assert_eq!(files, generate(&root, "en", None).unwrap().render());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_missing_assets_folder_is_named_in_the_error() {
        let error = generate(Path::new("no-such-assets-folder"), "en", None).unwrap_err();
        assert!(
            error.to_string().contains("no-such-assets-folder"),
            "{error}"
        );
    }
}
