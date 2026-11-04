//! Which key does what: the catalog's default keys, changed by the user's
//! [shortcuts], and custom [[keys]] entries on top.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::actions::Bound;
use crate::catalog;
use crate::config::Binding;
use crate::keys::{self, Hotkey};

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A catalog function, "id" or "id@deckN".
    Function(String),
    /// A [[keys]] entry in config.toml.
    Custom,
}

pub struct Assignment {
    /// Canonical spelling, e.g. "ctrl+alt+p".
    pub key: String,
    pub hotkey: Hotkey,
    pub bound: Arc<Bound>,
    pub repeats: bool,
    pub source: Source,
}

/// Builds the key map. Custom keys win over everything, the user's shortcuts
/// over default keys; a default key someone else now uses is dropped.
/// Problems (unknown ids, bad keys, keys given twice) are returned as
/// warnings and the entry is skipped, so one mistake doesn't stop Mixxx
/// Access; an invalid custom [[keys]] entry is an error, as before.
pub fn build(
    shortcuts: &BTreeMap<String, Vec<String>>,
    custom: &[Binding],
) -> Result<(Vec<Assignment>, Vec<String>), String> {
    let mut out: Vec<Assignment> = Vec::new();
    let mut warnings = Vec::new();
    let mut taken: HashSet<Hotkey> = HashSet::new();
    // Custom keys with action = "none": the key is switched off.
    let mut blocked: HashSet<Hotkey> = HashSet::new();

    for binding in custom {
        let hotkey = keys::parse(&binding.key)?;
        if binding.action == "none" {
            blocked.insert(hotkey);
            continue;
        }
        if taken.contains(&hotkey) {
            warnings.push(format!("{} is used twice in [[keys]]; the first one counts", binding.key));
            continue;
        }
        let bound = Bound::custom(binding)?;
        let repeats = binding.repeat.unwrap_or_else(|| bound.action.repeats());
        taken.insert(hotkey);
        out.push(Assignment {
            key: hotkey.canonical(),
            hotkey,
            repeats,
            bound: Arc::new(bound),
            source: Source::Custom,
        });
    }

    let mut add = |reference: &str, key: &str, warn_if_taken: bool, out: &mut Vec<Assignment>, warnings: &mut Vec<String>| {
        let hotkey = match keys::parse(key) {
            Ok(hotkey) => hotkey,
            Err(e) => {
                warnings.push(format!("{reference}: {e}"));
                return;
            }
        };
        if blocked.contains(&hotkey) {
            return;
        }
        if taken.contains(&hotkey) {
            if warn_if_taken {
                warnings.push(format!("{key} for {reference} is already used; skipped"));
            }
            return;
        }
        let Some(bound) = Bound::function(reference) else { return };
        let repeats = catalog::resolve(reference)
            .and_then(|(f, _)| f.binding.repeat)
            .unwrap_or_else(|| bound.action.repeats());
        taken.insert(hotkey);
        out.push(Assignment {
            key: hotkey.canonical(),
            hotkey,
            repeats,
            bound: Arc::new(bound),
            source: Source::Function(reference.to_string()),
        });
    };

    for (reference, keys) in shortcuts {
        if catalog::resolve(reference).is_none() {
            warnings.push(format!("unknown function '{reference}' in [shortcuts]"));
            continue;
        }
        for key in keys {
            add(reference, key, true, &mut out, &mut warnings);
        }
    }
    for function in catalog::all() {
        if shortcuts.contains_key(&function.id) {
            continue;
        }
        for key in &function.default_keys {
            add(&function.id, key, false, &mut out, &mut warnings);
        }
    }
    Ok((out, warnings))
}

/// The keys each function reference ends up with (only references that
/// have keys, or that the user listed).
pub fn keys_by_function(assignments: &[Assignment]) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for a in assignments {
        if let Source::Function(reference) = &a.source {
            map.entry(reference.clone()).or_default().push(a.key.clone());
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(map: &'a [Assignment], key: &str) -> Option<&'a Assignment> {
        let hotkey = keys::parse(key).unwrap();
        map.iter().find(|a| a.hotkey == hotkey)
    }

    #[test]
    fn defaults_without_user_changes() {
        let (map, warnings) = build(&BTreeMap::new(), &[]).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let p = find(&map, "ctrl+alt+p").unwrap();
        assert_eq!(p.source, Source::Function("play".into()));
        assert_eq!(map.len(), catalog::all().iter().map(|f| f.default_keys.len()).sum::<usize>());
    }

    #[test]
    fn user_shortcuts_replace_defaults() {
        let mut shortcuts = BTreeMap::new();
        // Play moves to Ctrl+Alt+M, which was crossfader right's default.
        shortcuts.insert("play".to_string(), vec!["ctrl+alt+m".to_string()]);
        shortcuts.insert("eject".to_string(), vec![]);
        shortcuts.insert("play@deck2".to_string(), vec!["ctrl+alt+shift+n".to_string()]);
        shortcuts.insert("bogus".to_string(), vec!["ctrl+alt+shift+x".to_string()]);
        let (map, warnings) = build(&shortcuts, &[]).unwrap();
        assert_eq!(find(&map, "ctrl+alt+m").unwrap().source, Source::Function("play".into()));
        assert!(find(&map, "ctrl+alt+p").is_none()); // play's old default is gone
        assert!(find(&map, "ctrl+alt+e").is_none()); // eject has no key now
        let variant = find(&map, "ctrl+alt+shift+n").unwrap();
        assert_eq!(variant.bound.deck, Some(2));
        assert_eq!(warnings.len(), 1); // the unknown id
        let by_function = keys_by_function(&map);
        assert_eq!(by_function["play"], vec!["ctrl+alt+m"]);
        assert!(!by_function.contains_key("crossfader_right"));
    }

    #[test]
    fn custom_keys_win_and_none_switches_off() {
        let custom: Vec<Binding> = toml::from_str::<toml::Table>(
            r#"
            [[keys]]
            key = "Ctrl+Alt+P"
            action = "press"
            control = "cue_default"
            [[keys]]
            key = "ctrl+alt+g"
            action = "none"
            "#,
        )
        .unwrap()["keys"]
            .clone()
            .try_into()
            .unwrap();
        let (map, _) = build(&BTreeMap::new(), &custom).unwrap();
        assert_eq!(find(&map, "ctrl+alt+p").unwrap().source, Source::Custom);
        assert!(find(&map, "ctrl+alt+g").is_none());
    }
}
