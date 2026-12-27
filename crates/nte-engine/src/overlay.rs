//! The overlay's settings.
//!
//! The overlay is on until the user switches it off, so a fresh install
//! shows it the first time the game runs. The settings are one JSON value
//! in the database.

use nte_store::Store;
use serde::{Deserialize, Serialize};

const SETTING: &str = "overlay";

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySettings {
    /// Show the overlay while the game's window is up.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Let the mouse pass through the overlay to the game. Off to drag it.
    #[serde(default = "yes")]
    pub click_through: bool,
    /// Where the user dragged it to: its top-left corner on the desktop, in
    /// physical pixels. `None` for the default place.
    #[serde(default)]
    pub position: Option<(i32, i32)>,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            click_through: true,
            position: None,
        }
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

        // Nothing stored: on, and click-through.
        let fresh = OverlaySettings::load(&store);
        assert_eq!(fresh, OverlaySettings::default());
        assert!(fresh.enabled && fresh.click_through);

        let chosen = OverlaySettings {
            enabled: false,
            click_through: false,
            position: Some((-1200, 40)),
        };
        chosen.save(&store).unwrap();
        assert_eq!(OverlaySettings::load(&store), chosen);

        // A value from a later version that this one cannot read.
        store
            .set_setting(SETTING, "{\"enabled\":\"maybe\"}")
            .unwrap();
        assert_eq!(OverlaySettings::load(&store), OverlaySettings::default());
        // A partial value keeps the defaults for the rest.
        store.set_setting(SETTING, "{\"enabled\":false}").unwrap();
        let partial = OverlaySettings::load(&store);
        assert!(!partial.enabled && partial.click_through && partial.position.is_none());

        drop(store);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
