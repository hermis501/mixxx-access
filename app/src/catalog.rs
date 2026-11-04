//! Every function Mixxx Access offers (functions.toml): what the key editor
//! lists, where the default keys come from, and what config.toml's
//! [shortcuts] ids refer to.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::actions::Action;
use crate::config::Binding;

const FUNCTIONS: &str = include_str!("functions.toml");
/// Decks a deck function can be tied to with "id@deckN".
pub const DECKS: u8 = 4;

pub struct Function {
    pub id: String,
    pub name: String,
    pub category: String,
    pub default_keys: Vec<String>,
    pub binding: Binding,
    pub action: Action,
    /// Acts on the current deck, so "id@deckN" variants exist.
    pub per_deck: bool,
}

#[derive(Deserialize)]
struct File {
    function: Vec<RawFunction>,
}

#[derive(Deserialize)]
struct RawFunction {
    id: String,
    name: String,
    category: String,
    #[serde(default)]
    keys: Vec<String>,
    #[serde(default)]
    values: Vec<String>,
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    values2: Vec<String>,
    #[serde(default)]
    keys_each: Vec<String>,
    #[serde(flatten)]
    binding: Binding,
}

pub fn all() -> &'static [Function] {
    static ALL: OnceLock<Vec<Function>> = OnceLock::new();
    ALL.get_or_init(|| parse(FUNCTIONS).expect("functions.toml is valid"))
}

fn parse(text: &str) -> Result<Vec<Function>, String> {
    let file: File = toml::from_str(text).map_err(|e| format!("functions.toml: {e}"))?;
    let mut functions = Vec::new();
    for raw in file.function {
        functions.extend(expand(raw)?);
    }
    Ok(functions)
}

/// One function, or one per template value.
fn expand(raw: RawFunction) -> Result<Vec<Function>, String> {
    // (n, name, i, m) for every copy.
    let mut copies: Vec<(String, String, usize, String)> = Vec::new();
    if raw.values.is_empty() {
        copies.push((String::new(), String::new(), 0, String::new()));
    } else {
        for (index, value) in raw.values.iter().enumerate() {
            let name = raw.names.get(index).cloned().unwrap_or_else(|| value.clone());
            if raw.values2.is_empty() {
                copies.push((value.clone(), name, index + 1, String::new()));
            } else {
                for m in &raw.values2 {
                    copies.push((value.clone(), name.clone(), index + 1, m.clone()));
                }
            }
        }
    }
    let mut out = Vec::new();
    for (copy, (n, name, i, m)) in copies.iter().enumerate() {
        let fill = |text: &str| {
            text.replace("{n}", n)
                .replace("{name}", name)
                .replace("{i}", &i.to_string())
                .replace("{m}", m)
        };
        let mut binding = raw.binding.clone();
        binding.map_strings(fill);
        let id = fill(&raw.id);
        binding.key = id.clone();
        let mut default_keys = raw.keys.clone();
        if let Some(key) = raw.keys_each.get(copy).filter(|k| !k.is_empty()) {
            default_keys.push(key.clone());
        }
        let action = Action::from_binding(&binding)?;
        out.push(Function {
            per_deck: action.uses_deck(),
            id,
            name: fill(&raw.name),
            category: raw.category.clone(),
            default_keys,
            binding,
            action,
        });
    }
    Ok(out)
}

pub fn by_id(id: &str) -> Option<&'static Function> {
    all().iter().find(|f| f.id == id)
}

/// "play" -> (play, None); "play@deck2" -> (play, Some(2)).
pub fn resolve(reference: &str) -> Option<(&'static Function, Option<u8>)> {
    match reference.split_once("@deck") {
        None => by_id(reference).map(|f| (f, None)),
        Some((id, deck)) => {
            let deck: u8 = deck.parse().ok().filter(|d| (1..=DECKS).contains(d))?;
            by_id(id).filter(|f| f.per_deck).map(|f| (f, Some(deck)))
        }
    }
}

pub fn reference(id: &str, deck: Option<u8>) -> String {
    match deck {
        Some(deck) => format!("{id}@deck{deck}"),
        None => id.to_string(),
    }
}

/// "Play / pause", or "Play / pause, deck 2" for a fixed-deck variant.
pub fn display_name(function: &Function, deck: Option<u8>) -> String {
    match deck {
        Some(deck) => format!("{}, deck {deck}", function.name),
        None => function.name.clone(),
    }
}

/// Categories in catalog order.
pub fn categories() -> Vec<&'static str> {
    let mut out: Vec<&str> = Vec::new();
    for f in all() {
        if !out.contains(&f.category.as_str()) {
            out.push(&f.category);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn catalog_parses_and_ids_are_unique() {
        let mut ids = HashSet::new();
        for f in all() {
            assert!(ids.insert(f.id.clone()), "duplicate id {}", f.id);
            assert!(!f.id.contains('{') && !f.name.contains('{'), "unfilled template: {}", f.id);
            let b = &f.binding;
            for text in [&b.group, &b.control, &b.label, &b.report, &b.confirm].into_iter().flatten() {
                // {deck} is resolved when the function runs.
                assert!(!text.replace("{deck}", "").contains('{'), "{}: {text}", f.id);
            }
            assert!(!f.id.contains('@'), "{}", f.id);
        }
        assert!(all().len() > 300);
    }

    #[test]
    fn templates_expand() {
        let f = by_id("sampler_16_start").unwrap();
        assert_eq!(f.binding.group.as_deref(), Some("[Sampler16]"));
        assert_eq!(by_id("sampler_4_start").unwrap().default_keys, vec!["ctrl+alt+shift+8"]);
        assert!(by_id("sampler_5_start").unwrap().default_keys.is_empty());
        assert_eq!(by_id("mid_kill").unwrap().binding.control.as_deref(), Some("button_parameter2"));
        assert_eq!(by_id("microphone_1").unwrap().binding.group.as_deref(), Some("[Microphone]"));
        assert_eq!(by_id("microphone_2").unwrap().binding.group.as_deref(), Some("[Microphone2]"));
        let next = by_id("effect_2_1_next").unwrap();
        assert_eq!(next.binding.group.as_deref(), Some("[EffectRack1_EffectUnit2_Effect1]"));
        assert_eq!(next.default_keys, vec!["ctrl+alt+shift+backquote"]);
        assert!(by_id("effect_1_2_next").unwrap().default_keys.is_empty());
        assert_eq!(by_id("beatloop_0.125").unwrap().name, "Loop of 1/8 beat on / off");
    }

    #[test]
    fn deck_variants_resolve() {
        assert!(by_id("play").unwrap().per_deck);
        assert!(!by_id("autodj").unwrap().per_deck);
        assert!(by_id("low_up").unwrap().per_deck);
        assert!(by_id("effect_unit_1_deck").unwrap().per_deck);
        assert!(!by_id("load_to_deck_2").unwrap().per_deck);
        let (f, deck) = resolve("play@deck2").unwrap();
        assert_eq!((f.id.as_str(), deck), ("play", Some(2)));
        assert!(resolve("play@deck9").is_none());
        assert!(resolve("autodj@deck1").is_none());
        assert!(resolve("nonsense").is_none());
        assert_eq!(reference("play", Some(3)), "play@deck3");
    }

    #[test]
    fn default_keys_are_valid_unique_and_free_for_the_screen_reader() {
        // NVDA starts with Ctrl+Alt+N and navigates tables (the Mixxx
        // library) with Ctrl+Alt+arrows.
        let reserved = ["ctrl+alt+n", "ctrl+alt+up", "ctrl+alt+down", "ctrl+alt+left", "ctrl+alt+right"]
            .map(|k| crate::keys::parse(k).unwrap());
        let mut seen = HashMap::new();
        for f in all() {
            for key in &f.default_keys {
                let hotkey = crate::keys::parse(key).unwrap();
                assert_eq!(&hotkey.canonical(), key, "write keys in canonical form");
                assert!(!reserved.contains(&hotkey), "{key} is reserved by the screen reader");
                if let Some(first) = seen.insert(hotkey, f.id.clone()) {
                    panic!("{first} and {} both use {key}", f.id);
                }
            }
        }
    }
}
