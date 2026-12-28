//! The overlay's settings.
//!
//! The overlay is on until the user switches it off, so a fresh install
//! shows it the first time the game runs. The settings are one JSON value
//! in the database. Where its widgets sit is kept by the overlay's own
//! page, not here.

use nte_store::Store;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const SETTING: &str = "overlay";

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySettings {
    /// Show the overlay over the game's window.
    #[serde(default = "yes")]
    pub enabled: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl OverlaySettings {
    /// The stored settings; the defaults when nothing readable is stored.
    pub(crate) fn load(store: &Store) -> Self {
        store
            .setting(SETTING)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(&self, store: &Store) -> Result<(), crate::EngineError> {
        let json = serde_json::to_string(self).map_err(std::io::Error::from)?;
        store.set_setting(SETTING, &json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_is_on_until_switched_off() {
        let directory =
            std::env::temp_dir().join(format!("nte-overlay-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let store = Store::open(&directory.join("test.sqlite")).unwrap();

        // Nothing stored: on.
        let fresh = OverlaySettings::load(&store);
        assert_eq!(fresh, OverlaySettings::default());
        assert!(fresh.enabled);

        let chosen = OverlaySettings { enabled: false };
        chosen.save(&store).unwrap();
        assert_eq!(OverlaySettings::load(&store), chosen);

        // A value from a later version that this one cannot read.
        store
            .set_setting(SETTING, "{\"enabled\":\"maybe\"}")
            .unwrap();
        assert_eq!(OverlaySettings::load(&store), OverlaySettings::default());
        // What an earlier version stored, with settings that are gone now.
        store
            .set_setting(
                SETTING,
                "{\"enabled\":false,\"clickThrough\":true,\"position\":[40,900]}",
            )
            .unwrap();
        assert!(!OverlaySettings::load(&store).enabled);
        store.set_setting(SETTING, "{}").unwrap();
        assert!(OverlaySettings::load(&store).enabled);

        drop(store);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
