//! Display names and ranks for the game's internal ids.
//!
//! The network data names everything by internal id (`1078`,
//! `fork_Prokaryon`). The table that turns those into what the game shows is
//! not on the wire, so it is kept here as data.
//!
//! The built-in table (`data/names.json`) is generated from the game's own
//! data files, kept in a clone outside this repository: run `nte tables` after
//! updating that folder (see the `nte-gamedata` crate for which table each
//! value comes from). Ids the game data lists but its English text does not
//! name yet take their name from the hand-kept `data/names.fallback.json`.
//! As of 2026-12-27 those are Nitsa (`1078`), her board and her cosmetics:
//! her name comes from asset paths in our own capture
//! (`/Game/Characters/Player/078_Nitsa/...`), the rest from community sites
//! (ntebuild.com, icy-veins.com), and they are the least certain entries.
//!
//! Ids are matched without regard to letter case, as the game does: the
//! pull history says `Fashion_Glide_1036` where the item table has
//! `Fashion_glide_1036`.
//!
//! Ids missing from the table are shown as they are. To add or correct
//! entries without rebuilding, put a file with the same format at
//! `<data dir>/names.json`; its entries win over the built-in ones.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::engine::EngineError;

/// File name of the optional user table inside the data directory.
pub const NAMES_FILE: &str = "names.json";

const BUILTIN: &str = include_str!("../data/names.json");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NameInfo {
    pub name: String,
    /// Rank letter as the game shows it: `S`, `A`, `B`, ...
    #[serde(default)]
    pub rank: Option<String>,
}

/// What kind of thing an id refers to, told from the shape of the id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RewardKind {
    /// All-digit ids.
    Character,
    /// `fork_*`: the equippable items the game calls Arcs.
    Arc,
    /// `Fashion_*`: outfits and glider skins.
    Cosmetic,
    /// Everything else (dice, tickets, ...).
    Item,
}

impl RewardKind {
    pub fn of(id: &str) -> Self {
        if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) {
            Self::Character
        } else if id
            .get(..5)
            .is_some_and(|start| start.eq_ignore_ascii_case("fork_"))
        {
            Self::Arc
        } else if id
            .get(..8)
            .is_some_and(|start| start.eq_ignore_ascii_case("fashion_"))
        {
            Self::Cosmetic
        } else {
            Self::Item
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::Arc => "arc",
            Self::Cosmetic => "cosmetic",
            Self::Item => "item",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Names {
    /// By id in lower case.
    entries: HashMap<String, NameInfo>,
}

fn by_lower_case_id(
    entries: HashMap<String, NameInfo>,
) -> impl Iterator<Item = (String, NameInfo)> {
    entries
        .into_iter()
        .map(|(id, info)| (id.to_ascii_lowercase(), info))
}

impl Names {
    /// An empty table: every id is shown as it is.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The table shipped with the app.
    pub fn builtin() -> Self {
        let entries: HashMap<String, NameInfo> =
            serde_json::from_str(BUILTIN).expect("the built-in names table is valid");
        Self {
            entries: by_lower_case_id(entries).collect(),
        }
    }

    /// The built-in table with the user's `names.json` from `data_dir` on top,
    /// when that file exists.
    pub fn load(data_dir: &Path) -> Result<Self, EngineError> {
        let mut names = Self::builtin();
        let path = data_dir.join(NAMES_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(names),
            Err(error) => return Err(error.into()),
        };
        let extra: HashMap<String, NameInfo> =
            serde_json::from_str(&text).map_err(|error| EngineError::Names {
                path: path.display().to_string(),
                reason: error.to_string(),
            })?;
        names.entries.extend(by_lower_case_id(extra));
        Ok(names)
    }

    pub fn get(&self, id: &str) -> Option<&NameInfo> {
        self.entries.get(&id.to_ascii_lowercase())
    }

    /// The id of the character called `name`, whatever the letter case.
    pub fn character_named(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .filter(|(id, _)| RewardKind::of(id) == RewardKind::Character)
            .find(|(_, info)| info.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| id.as_str())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_table_parses_and_covers_the_first_capture() {
        let names = Names::builtin();
        assert!(names.len() >= 20);
        let nitsa = names.get("1078").unwrap();
        assert_eq!(nitsa.name, "Nitsa");
        assert_eq!(nitsa.rank.as_deref(), Some("S"));
        assert_eq!(names.get("fork_appliance").unwrap().name, "\"Real Music\"");
        assert_eq!(names.get("1074").unwrap().name, "Exe");
        let board = names.get("Lottery_YeErMu").unwrap();
        assert_eq!(
            (board.name.as_str(), board.rank.as_deref()),
            ("Android Dreams", None)
        );
        assert_eq!(names.get("no_such_id"), None);
        // The item table and the pull history spell this id differently.
        let skin = names.get("Fashion_Glide_1036").unwrap();
        assert_eq!(skin.name, "Scarlet Sash (Zankou glider skin)");
        assert_eq!(names.get("fashion_glide_1036"), Some(skin));
        assert!(Names::empty().is_empty());
    }

    #[test]
    fn kinds_follow_the_id_shape() {
        assert_eq!(RewardKind::of("1078"), RewardKind::Character);
        assert_eq!(RewardKind::of("fork_Kite"), RewardKind::Arc);
        assert_eq!(RewardKind::of("Fork_DemonBlade"), RewardKind::Arc);
        assert_eq!(RewardKind::of("Fashion_Glide_1078"), RewardKind::Cosmetic);
        assert_eq!(RewardKind::of("Dice_ticket_01"), RewardKind::Item);
        assert_eq!(RewardKind::of(""), RewardKind::Item);
        assert_eq!(RewardKind::of("ナナリー"), RewardKind::Item);
        assert_eq!(RewardKind::Arc.label(), "arc");
    }

    #[test]
    fn user_file_overrides_and_extends() {
        let dir = std::env::temp_dir().join(format!("nte-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();

        // No file: the built-in table.
        assert_eq!(Names::load(&dir).unwrap().len(), Names::builtin().len());

        fs::write(
            dir.join(NAMES_FILE),
            r#"{ "1078": { "name": "Renamed", "rank": "A" }, "1999": { "name": "New" } }"#,
        )
        .unwrap();
        let names = Names::load(&dir).unwrap();
        assert_eq!(names.get("1078").unwrap().name, "Renamed");
        assert_eq!(names.get("1999").unwrap().rank, None);
        assert_eq!(names.get("1019").unwrap().name, "Mint");
        // The user's file is matched the same way.
        fs::write(
            dir.join(NAMES_FILE),
            r#"{ "FORK_kite": { "name": "Mine" } }"#,
        )
        .unwrap();
        assert_eq!(
            Names::load(&dir).unwrap().get("fork_Kite").unwrap().name,
            "Mine"
        );

        fs::write(dir.join(NAMES_FILE), "{ not json").unwrap();
        let error = Names::load(&dir).unwrap_err();
        assert!(matches!(error, EngineError::Names { .. }));
        assert!(error.to_string().contains(NAMES_FILE));

        fs::remove_dir_all(&dir).ok();
    }
}
