//! Where the player is: in the open world, in which instance, or in which
//! marked part of the open world (a world boss's arena).
//!
//! The server says which instance the player is in whenever that changes,
//! and in the login data (see [`nte_protocol::instance`]). Until one of
//! those has been seen, the location is not known: a capture that starts
//! in the middle of a session cannot tell. To cover the app being restarted
//! while the game runs, the last location is kept in the database with the
//! game's process id, and taken up again by a capture of that same process.
//!
//! A world boss's arena is not an instance to the game: it is part of the
//! open world's map, and the server marks it with a separate entry (see
//! [`nte_protocol::instance::gameplay_update`]). That entry is not in the
//! login data, so a capture that starts inside an arena shows the open
//! world until the player leaves and comes back. It is cleared about 5 s
//! after the player takes the exit.
//!
//! Instance names and kinds (`data/instances.json`) are generated from the
//! game's own data files, kept in a clone outside this repository: run `nte tables`
//! after updating that folder. The kind is the game's own name for the
//! group an instance is listed under ("Console", "EXP & Beetle Coins");
//! instances the game lists under no group have none. An instance newer
//! than the game data is shown by its id.

use std::collections::HashMap;
use std::net::SocketAddrV4;
use std::sync::OnceLock;

use nte_protocol::instance::{self, GameplayUpdate, InstanceUpdate};
use nte_protocol::unreal::{parse_packet, Assembler, Sender};
use nte_store::Store;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Game servers followed at once; more than one only around a server change.
const MAX_ENDPOINTS: usize = 4;

const BUILTIN: &str = include_str!("../data/instances.json");

/// Database key of the last location seen.
const MEMORY_SETTING: &str = "last_location";

#[derive(Deserialize)]
struct InstanceInfo {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    category: Option<String>,
}

/// The built-in table, by id in lower case: the game does not tell ids
/// apart by letter case.
fn instances() -> &'static HashMap<String, InstanceInfo> {
    static INSTANCES: OnceLock<HashMap<String, InstanceInfo>> = OnceLock::new();
    INSTANCES.get_or_init(|| {
        let table: HashMap<String, InstanceInfo> =
            serde_json::from_str(BUILTIN).expect("the built-in instances table is valid");
        table
            .into_iter()
            .map(|(id, info)| (id.to_ascii_lowercase(), info))
            .collect()
    })
}

fn instance(id: &str) -> Option<&'static InstanceInfo> {
    instances().get(&id.to_ascii_lowercase())
}

/// Whether the table has the instance id, named in English or not.
pub(crate) fn instance_known(id: &str) -> bool {
    instance(id).is_some()
}

/// The name the game shows for an instance id, when the table has it.
pub fn instance_name(id: &str) -> Option<&'static str> {
    instance(id)?.name.as_deref()
}

/// The game's name for the mode its ids call "Abyss".
pub const BEYOND_THE_RAILS: &str = "Beyond the Rails";

/// The game's name for the group an instance is listed under. A Beyond
/// the Rails stage newer than the table is still known by its id.
pub fn instance_category(id: &str) -> Option<&'static str> {
    instance(id)
        .and_then(|info| info.category.as_deref())
        .or_else(|| id.starts_with("Abyss_").then_some(BEYOND_THE_RAILS))
}

/// A place the player can be in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Place {
    /// In no instance: the city and everything reached without one.
    OpenWorld,
    Instance {
        /// The game's internal id, such as `DLC_equipment_001`.
        id: String,
        /// The name the game shows, when known.
        name: Option<String>,
        /// The game's name for the group the instance is listed under.
        category: Option<String>,
        /// Believed to be the difficulty chosen.
        level: i32,
    },
    /// A marked part of the open world: a world boss's arena.
    Activity {
        /// Its row in the game's `DT_GameplayEntrance` table, such as
        /// `WorldBoss_Boss33`.
        id: String,
        /// For a world boss, the boss's name, when known.
        name: Option<String>,
        /// What the game calls the fight ("Anomaly Hunt"), when known.
        category: Option<String>,
    },
}

impl Place {
    fn from_update(update: InstanceUpdate) -> Self {
        match update {
            InstanceUpdate::Out => Self::OpenWorld,
            InstanceUpdate::In { id, level } => Self::Instance {
                name: instance_name(&id).map(str::to_owned),
                category: instance_category(&id).map(str::to_owned),
                id,
                level,
            },
        }
    }

    fn activity(id: String) -> Self {
        Self::Activity {
            name: instance_name(&id).map(str::to_owned),
            category: instance_category(&id).map(str::to_owned),
            id,
        }
    }

    /// One line for logs and the command-line tool.
    pub fn label(&self) -> String {
        match self {
            Self::OpenWorld => "open world".to_owned(),
            Self::Activity { id, name, category } => {
                let name = name.as_deref().unwrap_or(id);
                match category {
                    Some(category) => format!("{name} ({category})"),
                    None => name.to_owned(),
                }
            }
            Self::Instance {
                id,
                name,
                category,
                level,
            } => {
                // What the number means there is not known.
                let word = if category.as_deref() == Some(BEYOND_THE_RAILS) {
                    "level"
                } else {
                    "difficulty"
                };
                format!("{} ({word} {level})", name.as_deref().unwrap_or(id))
            }
        }
    }
}

/// Where the player is, and since when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub place: Place,
    /// When the server said so.
    pub since_us: i64,
}

/// The last location seen, and the game process it was seen for.
#[derive(Serialize, Deserialize)]
struct Remembered {
    pid: u32,
    location: Location,
}

/// Keep `location` for a later capture of the game process `pid`.
pub(crate) fn remember(store: &Store, pid: u32, location: &Location) {
    let kept = serde_json::to_string(&Remembered {
        pid,
        location: location.clone(),
    })
    .map_err(|e| e.to_string())
    .and_then(|json| {
        store
            .set_setting(MEMORY_SETTING, &json)
            .map_err(|e| e.to_string())
    });
    if let Err(e) = kept {
        tracing::warn!("could not keep the location: {e}");
    }
}

/// The location kept for one of the game processes `pids`, if any. A game
/// that was restarted has a new process id, and a new login to learn from.
pub(crate) fn recall(store: &Store, pids: &[u32]) -> Option<Location> {
    let json = store.setting(MEMORY_SETTING).ok()??;
    let remembered: Remembered = serde_json::from_str(&json).ok()?;
    pids.contains(&remembered.pid)
        .then_some(remembered.location)
}

/// Follows the player's location from what the game server sends.
#[derive(Default)]
pub struct LocationTracker {
    assemblers: HashMap<SocketAddrV4, Assembler>,
    current: Option<Location>,
    /// The instance the player is in or the open world, once the server
    /// has said.
    base: Option<Place>,
    /// The marked part of the open world the player is in, while in one.
    activity: Option<Place>,
}

impl LocationTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// A tracker that already knows where the player is.
    pub fn starting_at(location: Option<Location>) -> Self {
        let place = location.as_ref().map(|location| location.place.clone());
        let (base, activity) = match place {
            Some(activity @ Place::Activity { .. }) => (Some(Place::OpenWorld), Some(activity)),
            other => (other, None),
        };
        Self {
            assemblers: HashMap::new(),
            current: location,
            base,
            activity,
        }
    }

    /// Where that puts the player: in the instance when in one, else in
    /// the marked part of the open world when in one.
    fn place(&self) -> Option<Place> {
        match (&self.base, &self.activity) {
            (Some(instance @ Place::Instance { .. }), _) => Some(instance.clone()),
            (_, Some(activity)) => Some(activity.clone()),
            (base, None) => base.clone(),
        }
    }

    /// The location, or `None` while the server has not said.
    pub fn current(&self) -> Option<&Location> {
        self.current.as_ref()
    }

    /// Offer one UDP payload that `remote`, a game server, sent. Returns the
    /// new location when this payload changed it.
    pub fn offer(&mut self, ts_us: i64, remote: SocketAddrV4, payload: &[u8]) -> Option<&Location> {
        if parse_packet(payload, Sender::Server).is_err() {
            return None;
        }
        if !self.assemblers.contains_key(&remote) && self.assemblers.len() >= MAX_ENDPOINTS {
            self.assemblers.clear();
        }
        let assembler = self.assemblers.entry(remote).or_default();
        let messages = assembler.offer(payload, Sender::Server).ok()?;
        let mut changed = false;
        for message in &messages {
            if let Some(update) = instance::update(message) {
                self.base = Some(Place::from_update(update));
            } else if let Some(update) = instance::gameplay_update(message) {
                self.activity = match update {
                    GameplayUpdate::In { id } => Some(Place::activity(id)),
                    GameplayUpdate::Out => None,
                };
                // The marked parts are parts of the open world's map.
                self.base.get_or_insert(Place::OpenWorld);
            } else {
                continue;
            }
            let place = self.place();
            if self.current.as_ref().map(|location| &location.place) != place.as_ref() {
                self.current = place.map(|place| Location {
                    place,
                    since_us: ts_us,
                });
                changed = true;
            }
        }
        if changed {
            self.current.as_ref()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use nte_protocol::instance::synth_update;
    use nte_protocol::unreal::{synth_packet, SynthBunch};

    use super::*;

    const SERVER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(34, 7, 182, 77), 30144);

    fn packet(sequence: u16, update: &InstanceUpdate) -> Vec<u8> {
        let (data, bits) = synth_update(update, 5);
        synth_packet(
            Sender::Server,
            sequence,
            0,
            &[SynthBunch {
                channel: 4,
                reliable: Some(sequence),
                fragment: None,
                must_map: false,
                data,
                data_bits: bits,
            }],
        )
    }

    fn gameplay_packet(sequence: u16, update: &GameplayUpdate) -> Vec<u8> {
        let (data, bits) = nte_protocol::instance::synth_gameplay_update(update, 3);
        synth_packet(
            Sender::Server,
            sequence,
            0,
            &[SynthBunch {
                channel: 4,
                reliable: Some(sequence),
                fragment: None,
                must_map: false,
                data,
                data_bits: bits,
            }],
        )
    }

    #[test]
    fn a_world_bosss_arena_is_a_place_of_its_own_in_the_open_world() {
        let mut tracker = LocationTracker::new();
        tracker.offer(1_000, SERVER, &packet(1, &InstanceUpdate::Out));
        let arena = GameplayUpdate::In {
            id: "WorldBoss_Boss33".to_owned(),
        };
        let seen = tracker
            .offer(2_000, SERVER, &gameplay_packet(2, &arena))
            .cloned()
            .expect("entering changes the location");
        assert_eq!(seen.since_us, 2_000);
        assert_eq!(
            seen.place,
            Place::Activity {
                id: "WorldBoss_Boss33".to_owned(),
                name: Some("Nestbound Bird".to_owned()),
                category: Some("Anomaly Hunt".to_owned()),
            }
        );
        assert_eq!(seen.place.label(), "Nestbound Bird (Anomaly Hunt)");
        // Leaving it is being back in the open world.
        let seen = tracker
            .offer(3_000, SERVER, &gameplay_packet(3, &GameplayUpdate::Out))
            .cloned();
        assert_eq!(
            seen,
            Some(Location {
                place: Place::OpenWorld,
                since_us: 3_000
            })
        );

        // A capture that starts mid-session learns it from the arena alone,
        // and an app restarted inside one takes it up again.
        let mut late = LocationTracker::new();
        assert!(late
            .offer(5_000, SERVER, &gameplay_packet(1, &arena))
            .is_some());
        let mut restarted = LocationTracker::starting_at(late.current().cloned());
        let seen = restarted
            .offer(6_000, SERVER, &gameplay_packet(1, &GameplayUpdate::Out))
            .cloned();
        assert_eq!(seen.map(|location| location.place), Some(Place::OpenWorld));
    }

    fn clock_tricks() -> InstanceUpdate {
        InstanceUpdate::In {
            id: "DLC_equipment_001".to_owned(),
            level: 6,
        }
    }

    #[test]
    fn follows_the_player_into_an_instance_and_out() {
        let mut tracker = LocationTracker::new();
        assert_eq!(tracker.current(), None);

        // The login data says "no instance".
        let seen = tracker
            .offer(1_000, SERVER, &packet(1, &InstanceUpdate::Out))
            .cloned();
        assert_eq!(
            seen,
            Some(Location {
                place: Place::OpenWorld,
                since_us: 1_000
            })
        );
        // Saying it again changes nothing, and keeps the time.
        assert_eq!(
            tracker.offer(2_000, SERVER, &packet(2, &InstanceUpdate::Out)),
            None
        );
        assert_eq!(tracker.current().map(|l| l.since_us), Some(1_000));

        let seen = tracker
            .offer(3_000, SERVER, &packet(3, &clock_tricks()))
            .cloned();
        assert_eq!(
            seen.map(|location| location.place),
            Some(Place::Instance {
                id: "DLC_equipment_001".to_owned(),
                name: Some("Clock Tricks".to_owned()),
                category: Some("Console".to_owned()),
                level: 6,
            })
        );
        assert_eq!(
            tracker.offer(4_000, SERVER, &packet(4, &clock_tricks())),
            None
        );

        let seen = tracker
            .offer(5_000, SERVER, &packet(5, &InstanceUpdate::Out))
            .cloned();
        assert_eq!(
            seen.map(|l| (l.place, l.since_us)),
            Some((Place::OpenWorld, 5_000))
        );
    }

    #[test]
    fn the_last_location_is_taken_up_by_a_capture_of_the_same_game() {
        let directory =
            std::env::temp_dir().join(format!("nte-location-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let store = Store::open(&directory.join("test.sqlite")).unwrap();
        assert_eq!(recall(&store, &[31044]), None);

        let location = Location {
            place: Place::from_update(clock_tricks()),
            since_us: 7_000,
        };
        remember(&store, 31044, &location);
        assert_eq!(recall(&store, &[500, 31044]), Some(location.clone()));
        // Another game process: it logs in again, so nothing is assumed.
        assert_eq!(recall(&store, &[40000]), None);
        assert_eq!(recall(&store, &[]), None);

        let mut tracker = LocationTracker::starting_at(recall(&store, &[31044]));
        assert_eq!(tracker.current(), Some(&location));
        // Hearing the same again is no change.
        assert_eq!(
            tracker.offer(9_000, SERVER, &packet(1, &clock_tricks())),
            None
        );
        drop(store);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn other_traffic_changes_nothing() {
        let mut tracker = LocationTracker::new();
        assert_eq!(tracker.offer(1, SERVER, &[0x17; 40]), None);
        assert_eq!(tracker.offer(2, SERVER, &[]), None);
        // The same data sent by the client is not the server speaking.
        let (data, bits) = synth_update(&clock_tricks(), 5);
        let from_client = synth_packet(
            Sender::Client,
            1,
            0,
            &[SynthBunch {
                channel: 4,
                reliable: Some(1),
                fragment: None,
                must_map: false,
                data,
                data_bits: bits,
            }],
        );
        assert_eq!(tracker.offer(3, SERVER, &from_client), None);
        assert_eq!(tracker.current(), None);
    }

    #[test]
    fn an_unknown_instance_is_shown_by_its_id() {
        let place = Place::from_update(InstanceUpdate::In {
            id: "Mystery_03".to_owned(),
            level: 2,
        });
        assert_eq!(
            place,
            Place::Instance {
                id: "Mystery_03".to_owned(),
                name: None,
                category: None,
                level: 2,
            }
        );
        assert_eq!(place.label(), "Mystery_03 (difficulty 2)");
        assert_eq!(Place::OpenWorld.label(), "open world");
    }

    #[test]
    fn the_names_table_loads_and_kinds_follow_the_id() {
        assert_eq!(
            instance_name("DLC_equipment_006"),
            Some("Night of the Rails")
        );
        assert_eq!(instance_name("Trailclone_exp"), Some("Collection"));
        assert_eq!(instance_name("nope"), None);
        assert_eq!(
            instance_name("dlc_EQUIPMENT_006"),
            Some("Night of the Rails")
        );
        assert!(instances().len() >= 50);
        assert_eq!(
            instance_category("Trailclone_exp"),
            Some("EXP & Beetle Coins")
        );
        assert_eq!(instance_category("DLC_equipment_001"), Some("Console"));
        assert_eq!(instance_category("DLC_talent_001"), Some("Ability Upgrade"));
        // Listed under no group in the game, or not known at all.
        assert_eq!(instance_category("DiyBossStage1"), None);
        assert_eq!(instance_category("DLC_Hotel"), None);
        // "Beyond the Rails" stages.
        assert_eq!(instance_name("Abyss_16"), Some("Heart Circle"));
        let stage = Place::from_update(InstanceUpdate::In {
            id: "Abyss_16".to_owned(),
            level: 12,
        });
        assert_eq!(stage.label(), "Heart Circle (level 12)");
        assert_eq!(instance_category("Abyss_16"), Some(BEYOND_THE_RAILS));
        // A stage newer than the table has no name yet, but its kind is known.
        assert_eq!(instance_name("Abyss_999"), None);
        assert_eq!(instance_category("Abyss_999"), Some(BEYOND_THE_RAILS));
    }

    #[test]
    fn a_place_is_written_for_the_interface_with_its_kind() {
        let json = serde_json::to_value(Place::from_update(clock_tricks())).unwrap();
        assert_eq!(json["kind"], "instance");
        assert_eq!(json["name"], "Clock Tricks");
        assert_eq!(json["level"], 6);
        assert_eq!(
            serde_json::to_value(Place::OpenWorld).unwrap(),
            serde_json::json!({ "kind": "openWorld" })
        );
    }
}
