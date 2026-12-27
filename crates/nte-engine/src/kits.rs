//! Character kits: what the game says each ability does.
//!
//! Generated from the game's data by `nte tables` (see
//! `nte_gamedata::kits` for where each value comes from) and shipped with
//! the tools. A capture names an attack by its animation section; the kit
//! says what that attack is meant to do, so read the kit of a character
//! before reading its network calls.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

const BUILTIN: &str = include_str!("../data/kits.json");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KitPart {
    pub title: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KitRatio {
    pub label: String,
    /// How the figures add up, as the game shows it: `{0}% *4 + {1}%`.
    pub formula: String,
    /// The gameplay effects that carry the damage, one per `{n}`.
    pub effects: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KitAbility {
    /// The game's id, such as `GA_Zankou_Skill`.
    pub id: String,
    /// `active`, `passive`, `trait`, `opening` or `common`.
    pub group: String,
    /// Empty when the game data has no text for it in this language yet.
    pub parts: Vec<KitPart>,
    pub ratios: Vec<KitRatio>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KitTerm {
    pub id: String,
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Kit {
    pub element: Option<String>,
    pub abilities: Vec<KitAbility>,
    /// The glossary terms the ability texts use.
    pub terms: Vec<KitTerm>,
    /// Some of its text is not the game data's own: the data had it in
    /// Chinese only, and `texts.fallback.json` supplied the English.
    #[serde(default)]
    pub unofficial: bool,
}

/// What switching in a character of a matching element does when the Cycle
/// gauge is full.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Reaction {
    pub name: String,
    pub elements: Vec<String>,
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct Kits {
    characters: BTreeMap<String, Kit>,
    reactions: Vec<Reaction>,
}

impl Kits {
    /// The kits shipped with the tools.
    pub fn builtin() -> &'static Kits {
        static KITS: OnceLock<Kits> = OnceLock::new();
        KITS.get_or_init(|| serde_json::from_str(BUILTIN).expect("the built-in kits are valid"))
    }

    /// The kit of a character, by its id in the game data (`1036`).
    pub fn get(&self, character: &str) -> Option<&Kit> {
        self.characters.get(character)
    }

    /// The ids of the characters that have a kit.
    pub fn characters(&self) -> impl Iterator<Item = &str> {
        self.characters.keys().map(String::as_str)
    }

    /// The Esper Cycle reactions `element` takes part in.
    pub fn reactions_with<'a>(&'a self, element: &'a str) -> impl Iterator<Item = &'a Reaction> {
        self.reactions
            .iter()
            .filter(move |reaction| reaction.elements.iter().any(|known| known == element))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_kits_load_and_say_what_an_ability_does() {
        let kits = Kits::builtin();
        let zankou = kits.get("1036").expect("Zankou has a kit");
        assert_eq!(zankou.element.as_deref(), Some("Incantation"));
        let skill = zankou
            .abilities
            .iter()
            .find(|ability| ability.id == "GA_Zankou_Skill")
            .expect("Zankou has a skill");
        assert_eq!(skill.group, "active");
        assert!(skill.parts.iter().any(|part| part
            .title
            .as_deref()
            .is_some_and(|title| title.starts_with("Redirect Skill"))));
        // Damage ratios name the gameplay effects that carry them.
        assert!(skill
            .ratios
            .iter()
            .any(|ratio| ratio.effects.iter().any(|effect| effect.starts_with("GE_"))));
        // The texts carry no markup.
        assert!(skill.parts.iter().all(|part| !part.text.contains("</>")));
        assert!(kits.reactions_with("Incantation").count() > 0);
        assert!(kits.get("0").is_none());
        assert!(kits.characters().count() > 20);
    }
}
