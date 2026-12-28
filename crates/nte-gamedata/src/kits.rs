//! Character kits: what the game says each ability does.
//!
//! The network data names an attack by its animation section (`Skill2`,
//! `Branch1`), which says nothing about what the attack is meant to do. The
//! game's own ability texts do: which input casts it, in which form, what
//! it inflicts and how its damage is built up. This module collects them
//! per character into `kits.json`, to be read next to a capture.
//!
//! Where each value comes from:
//!
//! | Value | Table | Field |
//! | --- | --- | --- |
//! | a character's abilities | `Character/DT_CharacterAbilityConfig` | the `…List` columns |
//! | an ability's texts | `Skill/DT_GameplayAbilityTipsData` | `AbilityDescription` |
//! | its damage ratios | the same | `GALevelUpArray` |
//! | a character's element | `Character/DT_Character` | `ElementData.CharacterElementType` |
//! | an element's name | `Reaction/DT_ReactionElementTypeData` | `ElementText` |
//! | Esper Cycle reactions | `Reaction/DT_ReactionDetailUIData` | name, text, the two elements |
//! | the terms a text links to | `NounsExplanation/DT_NounsExplanation` | `Title`, `Explanation` |
//!
//! A damage ratio lists the gameplay effects that carry it
//! (`GE_Player_Zankou_Skill2_Damage`): the game's own names for the hits.
//!
//! The texts are stripped of the game's markup. City abilities are left
//! out: they are not used in fights.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::{enum_value, rows, Error, Localization};

pub const KITS_FILE: &str = "kits.json";

/// The ability lists of a character, and what each is called in the file.
const GROUPS: [(&str, &str); 5] = [
    ("CharacterAbilityList", "active"),
    ("PassiveAbilityList", "passive"),
    ("PeculiarityList", "trait"),
    ("BeginningList", "opening"),
    ("CommonList", "common"),
];

/// A description that is flavour text, not rules.
const FLAVOUR: &str = "ADT_AFFIX";
/// How a text links a term of the glossary: `param="nouns&ZankouDot"`.
const TERM_LINK: &str = "nouns&";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub title: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ratio {
    pub label: String,
    /// How the figures add up, as the game shows it: `{0}% *4 + {1}%`.
    pub formula: String,
    /// The gameplay effects that carry the damage, one per `{n}`.
    pub effects: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ability {
    pub id: String,
    pub group: &'static str,
    pub parts: Vec<Part>,
    pub ratios: Vec<Ratio>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub id: String,
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kit {
    pub element: Option<String>,
    pub abilities: Vec<Ability>,
    /// The glossary terms the ability texts link to.
    pub terms: Vec<Term>,
    /// Some of its text is the hand-kept fallback's, not the game data's.
    pub unofficial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub name: String,
    pub elements: Vec<String>,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Kits {
    pub characters: BTreeMap<String, Kit>,
    pub reactions: Vec<Reaction>,
    /// Abilities a character lists that have no row of texts:
    /// `character/ability`.
    pub without_text: Vec<String>,
    /// Characters whose abilities have rows but no text in this language
    /// yet: the extraction's text lags behind its data tables.
    pub untranslated: Vec<String>,
    /// The fallback text keys the kits use.
    pub fallbacks_used: Vec<String>,
    /// The fallback text keys the game data has a text for by now.
    pub fallbacks_redundant: Vec<String>,
}

/// The text without the game's markup: `<NumGreen>4th</>` is `4th`, an
/// image is its id in brackets. Terms the text links to are added to `terms`.
pub fn plain(text: &str, terms: &mut BTreeSet<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let is_tag = after
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '/');
        let Some(close) = after.find('>').filter(|_| is_tag) else {
            // A plain "less than".
            out.push('<');
            rest = after;
            continue;
        };
        let tag = &after[..close];
        if let Some(id) = attribute(tag, "id").filter(|_| tag.starts_with("img")) {
            out.push('[');
            out.push_str(id);
            out.push(']');
        }
        if let Some(term) = attribute(tag, "param").and_then(|link| link.strip_prefix(TERM_LINK)) {
            terms.insert(term.to_owned());
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out.replace("\r\n", "\n").trim().to_owned()
}

/// The value of `name="…"` inside a tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

/// A field that holds a text: a string, a link to the game's text, or a
/// fixed string. Blank and `None` count as nothing.
pub(crate) fn field_text<'a>(field: &'a Value, text: &'a Localization) -> Option<&'a str> {
    let found = match field {
        Value::String(string) => Some(string.as_str()),
        Value::Object(fields) if fields.contains_key("Key") => text.text(field),
        Value::Object(fields) => fields.get("CultureInvariantString").and_then(Value::as_str),
        _ => None,
    }?;
    let found = found.trim();
    (!found.is_empty() && found != "None").then_some(found)
}

/// The formula of a figure this language has no text for: the game data's
/// own source text when it is figures and signs only, with the Chinese
/// for seconds as `s`.
fn source_formula(field: &Value) -> Option<String> {
    let source = field.get("SourceString")?.as_str()?.trim();
    let source = source.replace('秒', "s");
    (!source.is_empty() && source.is_ascii()).then_some(source)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| enum_value(item).map(str::to_owned))
        .collect()
}

fn ability(
    id: &str,
    group: &'static str,
    tips: &Map<String, Value>,
    text: &Localization,
    terms: &mut BTreeSet<String>,
) -> Option<Ability> {
    let row = tips
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(id))
        .map(|(_, row)| row)?;
    let descriptions = row.get("AbilityDescription").and_then(Value::as_array);
    let parts = descriptions
        .into_iter()
        .flatten()
        .filter(|part| part.get("AbilityDesType").and_then(enum_value) != Some(FLAVOUR))
        .filter_map(|part| {
            let body = field_text(part.get("Description")?, text)?;
            let title = part
                .get("DescriptionTitle")
                .and_then(|field| field_text(field, text))
                .map(|title| plain(title, terms));
            Some(Part {
                title,
                text: plain(body, terms),
            })
        })
        .collect();
    let levels = row.get("GALevelUpArray").and_then(Value::as_array);
    let ratios = levels
        .into_iter()
        .flatten()
        .filter_map(|level| {
            let label = field_text(level.get("Desc")?, text)?;
            let formula = level
                .get("DescValue")
                .and_then(|field| {
                    field_text(field, text)
                        .map(str::to_owned)
                        .or_else(|| source_formula(field))
                })
                .unwrap_or_default();
            Some(Ratio {
                label: plain(label, terms),
                formula,
                effects: strings(
                    level
                        .get("LevelUpData")
                        .and_then(|data| data.get("DamageGEList")),
                ),
            })
        })
        .collect();
    Some(Ability {
        id: id.to_owned(),
        group,
        parts,
        ratios,
    })
}

/// Reads the assets under `assets` and collects the kits in `language`.
pub fn generate(assets: &Path, language: &str) -> Result<Kits, Error> {
    generate_from(assets, &Localization::load(assets, language)?)
}

/// Reads the assets under `assets` and collects the kits, in the language
/// of `text`.
pub fn generate_from(assets: &Path, text: &Localization) -> Result<Kits, Error> {
    let table = |relative: &str| rows(&assets.join("DataTable").join(relative));
    let tips = table("Skill/DT_GameplayAbilityTipsData.json")?;
    let glossary = table("NounsExplanation/DT_NounsExplanation.json")?;
    let characters = table("Character/DT_Character.json")?;
    let element_names: BTreeMap<String, String> =
        table("Reaction/DT_ReactionElementTypeData.json")?
            .iter()
            .filter_map(|(id, row)| {
                let name = field_text(row.get("ElementText")?, text)?;
                Some((id.clone(), name.to_owned()))
            })
            .collect();
    let element = |value: &Value| {
        enum_value(value)
            .and_then(|id| element_names.get(id))
            .cloned()
    };

    let mut kits = Kits::default();
    for (character, row) in table("Character/DT_CharacterAbilityConfig.json")? {
        let mut linked = BTreeSet::new();
        let served = text.served();
        let mut kit = Kit {
            element: characters
                .get(&character)
                .and_then(|row| row.get("ElementData")?.get("CharacterElementType"))
                .and_then(element),
            ..Kit::default()
        };
        for (list, group) in GROUPS {
            let entries = row.get(list).and_then(Value::as_array);
            for id in entries
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.get("Key")?.as_str())
            {
                match ability(id, group, &tips, text, &mut linked) {
                    Some(found) => kit.abilities.push(found),
                    None => kits.without_text.push(format!("{character}/{id}")),
                }
            }
        }
        kit.terms = linked
            .iter()
            .filter_map(|id| {
                let (_, row) = glossary
                    .iter()
                    .find(|(known, _)| known.eq_ignore_ascii_case(id))?;
                let name = field_text(row.get("Title")?, text)?;
                let body = field_text(row.get("Explanation")?, text)?;
                Some(Term {
                    id: id.clone(),
                    name: plain(name, &mut BTreeSet::new()),
                    text: plain(body, &mut BTreeSet::new()),
                })
            })
            .collect();
        kit.unofficial = text.served() > served;
        let silent = |ability: &Ability| ability.parts.is_empty() && ability.ratios.is_empty();
        if !kit.abilities.is_empty() && kit.abilities.iter().all(silent) {
            kits.untranslated.push(character.clone());
        }
        kits.characters.insert(character, kit);
    }

    for row in table("Reaction/DT_ReactionDetailUIData.json")?.values() {
        let name = row
            .get("ReactionResultName")
            .and_then(|field| field_text(field, text));
        let body = row
            .get("ReactionResultDesc")
            .and_then(|field| field_text(field, text));
        let (Some(name), Some(body)) = (name, body) else {
            continue;
        };
        let elements = row.get("ReactionElementArray").and_then(Value::as_array);
        kits.reactions.push(Reaction {
            name: name.to_owned(),
            elements: elements.into_iter().flatten().filter_map(element).collect(),
            text: plain(body, &mut BTreeSet::new()),
        });
    }
    kits.reactions.sort_by(|a, b| a.name.cmp(&b.name));
    kits.without_text.sort();
    kits.fallbacks_used = text.fallbacks_used();
    kits.fallbacks_redundant = text.fallbacks_redundant();
    Ok(kits)
}

impl Kits {
    /// The file's text: the same every run for the same game data.
    pub fn render(&self) -> String {
        let characters: Map<String, Value> = self
            .characters
            .iter()
            .map(|(id, kit)| {
                let abilities: Vec<Value> = kit
                    .abilities
                    .iter()
                    .map(|ability| {
                        json!({
                            "id": ability.id,
                            "group": ability.group,
                            "parts": ability.parts.iter().map(|part| json!({
                                "title": part.title,
                                "text": part.text,
                            })).collect::<Vec<_>>(),
                            "ratios": ability.ratios.iter().map(|ratio| json!({
                                "label": ratio.label,
                                "formula": ratio.formula,
                                "effects": ratio.effects,
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                let terms: Vec<Value> = kit
                    .terms
                    .iter()
                    .map(|term| json!({ "id": term.id, "name": term.name, "text": term.text }))
                    .collect();
                let mut entry =
                    json!({ "element": kit.element, "abilities": abilities, "terms": terms });
                if kit.unofficial {
                    entry["unofficial"] = json!(true);
                }
                (id.clone(), entry)
            })
            .collect();
        let reactions: Vec<Value> = self
            .reactions
            .iter()
            .map(|reaction| {
                json!({
                    "name": reaction.name,
                    "elements": reaction.elements,
                    "text": reaction.text,
                })
            })
            .collect();
        let file = json!({ "characters": characters, "reactions": reactions });
        let mut text = serde_json::to_string_pretty(&file).expect("plain JSON always serialises");
        text.push('\n');
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, relative: &str, text: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn assets(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("nte-kits-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write(
            &root,
            "Localization/en/game.json",
            r#"{"ST":{
                "skill_title":"<Title>Redirect Skill: Sanguine Dash</>",
                "skill_des":"Inflicts <hot textstyle=\"TextEXPL\" param=\"nouns&ZankouDot\">Heartwrench</> after the <NumGreen>4th</> stage.\r\nHold [x] if HP < 50%.",
                "flavour":"<Italic>No need to wake up yet.</>",
                "ratio":"Sanguine Dash DMG Ratio",
                "dot_name":"Heartwrench",
                "dot_des":"Deals <Zhou>Incantation DMG</> per second.",
                "el_inc":"Incantation", "el_cos":"Cosmos",
                "nova":"Nova", "nova_des":"Switch with <img id=\"1001\"/> to explode."
            }}"#,
        );
        write(
            &root,
            "DataTable/Character/DT_CharacterAbilityConfig.json",
            r#"[{"Rows":{"1036":{
                "CharacterAbilityList":[{"Key":"GA_Zankou_Skill","Value":{"AbilityIndex":2}},
                                        {"Key":"GA_Zankou_Gone","Value":{"AbilityIndex":3}}],
                "PassiveAbilityList":[{"Key":"ga_zankou_passive1","Value":{"AbilityIndex":1}}],
                "CityList":[{"Key":"City_Ability_Zankou_01","Value":{}}],
                "BeginningList":[],"CommonList":[],"PeculiarityList":[]
            }}}]"#,
        );
        write(
            &root,
            "DataTable/Skill/DT_GameplayAbilityTipsData.json",
            r#"[{"Rows":{
              "GA_Zankou_Skill":{
                "AbilityDescription":[
                  {"AbilityDesType":"EAbilityDesType::ADT_DES",
                   "DescriptionTitle":{"TableId":"/Game/Text/ST.ST","Key":"skill_title"},
                   "Description":{"TableId":"/Game/Text/ST.ST","Key":"skill_des"}},
                  {"AbilityDesType":"EAbilityDesType::ADT_AFFIX",
                   "DescriptionTitle":{"CultureInvariantString":null},
                   "Description":{"TableId":"/Game/Text/ST.ST","Key":"flavour"}}],
                "GALevelUpArray":[
                  {"Desc":{"TableId":"/Game/Text/ST.ST","Key":"ratio"},
                   "DescValue":{"CultureInvariantString":"{0}% *4 + {1}%"},
                   "LevelUpData":{"DamageGEList":["GE_Player_Zankou_Skill2_Damage","GE_Player_Zankou_Skill2_1_Damage"]}},
                  {"Desc":{"TableId":"/Game/Text/ST.ST","Key":"ratio"},
                   "DescValue":{"TableId":"/Game/Text/ST.ST","Key":"not_in_en","SourceString":"{0}秒"},
                   "LevelUpData":null}]},
              "GA_Zankou_Passive1":{"AbilityDescription":[],"GALevelUpArray":[]}
            }}]"#,
        );
        write(
            &root,
            "DataTable/NounsExplanation/DT_NounsExplanation.json",
            r#"[{"Rows":{"ZankouDot":{
                "Title":{"TableId":"/Game/Text/ST.ST","Key":"dot_name"},
                "Explanation":{"TableId":"/Game/Text/ST.ST","Key":"dot_des"}}}}]"#,
        );
        write(
            &root,
            "DataTable/Character/DT_Character.json",
            r#"[{"Rows":{"1036":{"ElementData":{
                "CharacterElementType":"ECharacterElementType::CHARACTER_ELEMENT_TYPE_INCANTATION"}}}}]"#,
        );
        write(
            &root,
            "DataTable/Reaction/DT_ReactionElementTypeData.json",
            r#"[{"Rows":{
                "CHARACTER_ELEMENT_TYPE_INCANTATION":{"ElementText":{"TableId":"/Game/Text/ST.ST","Key":"el_inc"}},
                "CHARACTER_ELEMENT_TYPE_COSMOS":{"ElementText":{"TableId":"/Game/Text/ST.ST","Key":"el_cos"}}}}]"#,
        );
        write(
            &root,
            "DataTable/Reaction/DT_ReactionDetailUIData.json",
            r#"[{"Rows":{"1":{
                "ReactionElementArray":["ECharacterElementType::CHARACTER_ELEMENT_TYPE_COSMOS","CHARACTER_ELEMENT_TYPE_INCANTATION"],
                "ReactionResultName":{"TableId":"/Game/Text/ST.ST","Key":"nova"},
                "ReactionResultDesc":{"TableId":"/Game/Text/ST.ST","Key":"nova_des"}}}}]"#,
        );
        root
    }

    #[test]
    fn markup_is_stripped_and_linked_terms_are_noted() {
        let mut terms = BTreeSet::new();
        assert_eq!(
            plain(
                "Deals <Zhou>Incantation DMG</> and <hot textstyle=\"TextEXPL\" param=\"nouns&ZankouDot\">Heartwrench</>.",
                &mut terms
            ),
            "Deals Incantation DMG and Heartwrench."
        );
        assert_eq!(terms.into_iter().collect::<Vec<_>>(), ["ZankouDot"]);
        let mut none = BTreeSet::new();
        assert_eq!(
            plain("Press <img id=\"1001\"/> now", &mut none),
            "Press [1001] now"
        );
        // A "less than" is not a tag, with or without a ">" later on.
        assert_eq!(
            plain("HP < 50% and <b>ATK</> > 3", &mut none),
            "HP < 50% and ATK > 3"
        );
        assert_eq!(plain("a <", &mut none), "a <");
        assert!(none.is_empty());
    }

    #[test]
    fn a_kit_lists_what_each_ability_does_and_how_its_damage_adds_up() {
        let root = assets("kit");
        let kits = generate(&root, "en").unwrap();
        let kit = &kits.characters["1036"];
        assert_eq!(kit.element.as_deref(), Some("Incantation"));
        // The city ability is left out; the passive is found whatever its letter case.
        let ids: Vec<_> = kit
            .abilities
            .iter()
            .map(|ability| (ability.id.as_str(), ability.group))
            .collect();
        assert_eq!(
            ids,
            [
                ("GA_Zankou_Skill", "active"),
                ("ga_zankou_passive1", "passive")
            ]
        );
        let skill = &kit.abilities[0];
        // The flavour text is not a part.
        assert_eq!(skill.parts.len(), 1);
        assert_eq!(
            skill.parts[0].title.as_deref(),
            Some("Redirect Skill: Sanguine Dash")
        );
        assert_eq!(
            skill.parts[0].text,
            "Inflicts Heartwrench after the 4th stage.\nHold [x] if HP < 50%."
        );
        assert_eq!(skill.ratios[0].label, "Sanguine Dash DMG Ratio");
        assert_eq!(skill.ratios[0].formula, "{0}% *4 + {1}%");
        assert_eq!(skill.ratios[0].effects.len(), 2);
        // No text in this language: the figures of the source text.
        assert_eq!(skill.ratios[1].formula, "{0}s");
        assert_eq!(
            kit.terms,
            [Term {
                id: "ZankouDot".to_owned(),
                name: "Heartwrench".to_owned(),
                text: "Deals Incantation DMG per second.".to_owned(),
            }]
        );
        assert_eq!(kits.without_text, ["1036/GA_Zankou_Gone"]);
        assert_eq!(
            kits.reactions,
            [Reaction {
                name: "Nova".to_owned(),
                elements: vec!["Cosmos".to_owned(), "Incantation".to_owned()],
                text: "Switch with [1001] to explode.".to_owned(),
            }]
        );
        // The same text every run, and valid JSON.
        let rendered = kits.render();
        assert_eq!(rendered, generate(&root, "en").unwrap().render());
        let parsed: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(
            parsed["characters"]["1036"]["abilities"][0]["ratios"][0]["effects"][1],
            "GE_Player_Zankou_Skill2_1_Damage"
        );
        // Every field it reads is one the shape check knows.
        crate::shape::prune(&root);
        assert_eq!(rendered, generate(&root, "en").unwrap().render());
        let _ = fs::remove_dir_all(root);
    }
}
