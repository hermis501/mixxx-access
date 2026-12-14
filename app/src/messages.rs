//! Every text Mixxx Access speaks (messages.toml), with the user's changes
//! from config.toml's [announcements]: another text, or switched off.
//!
//! Code asks for a message with `crate::msg!("deck_playing")` or
//! `crate::msg!("deck_loaded", track = summary)`, which gives None when the
//! user switched it off.

use std::collections::BTreeMap;
use std::sync::{OnceLock, RwLock};

use serde::Deserialize;

const MESSAGES: &str = include_str!("messages.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub id: String,
    pub category: String,
    pub name: String,
    pub text: String,
    /// Used instead of `text` when {n} is 1.
    #[serde(default)]
    pub one: Option<String>,
}

/// A user's change of one message. The defaults apply where a field is None.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Change {
    pub off: bool,
    pub text: Option<String>,
    pub one: Option<String>,
}

/// How a change is written in config.toml: `id = false`, `id = "text"`, or
/// `id = { speak = false, text = "...", one = "..." }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RawChange {
    Speak(bool),
    Text(String),
    Full {
        #[serde(default = "yes")]
        speak: bool,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        one: Option<String>,
    },
}

fn yes() -> bool {
    true
}

impl From<RawChange> for Change {
    fn from(raw: RawChange) -> Change {
        match raw {
            RawChange::Speak(speak) => Change { off: !speak, ..Change::default() },
            RawChange::Text(text) => Change { text: Some(text), ..Change::default() },
            RawChange::Full { speak, text, one } => Change { off: !speak, text, one },
        }
    }
}

impl Change {
    pub fn is_empty(&self) -> bool {
        !self.off && self.text.is_none() && self.one.is_none()
    }

    /// The value for config.toml (TOML syntax).
    pub fn to_toml(&self) -> String {
        match (self.off, &self.text, &self.one) {
            (true, None, None) => "false".into(),
            (false, Some(text), None) => toml_string(text),
            _ => {
                let mut parts = Vec::new();
                if self.off {
                    parts.push("speak = false".to_string());
                }
                if let Some(text) = &self.text {
                    parts.push(format!("text = {}", toml_string(text)));
                }
                if let Some(one) = &self.one {
                    parts.push(format!("one = {}", toml_string(one)));
                }
                format!("{{ {} }}", parts.join(", "))
            }
        }
    }
}

fn toml_string(text: &str) -> String {
    toml::Value::String(text.to_string()).to_string()
}

#[derive(Deserialize)]
struct File {
    message: Vec<Message>,
}

pub fn all() -> &'static [Message] {
    static ALL: OnceLock<Vec<Message>> = OnceLock::new();
    ALL.get_or_init(|| toml::from_str::<File>(MESSAGES).expect("messages.toml is valid").message)
}

pub fn by_id(id: &str) -> Option<&'static Message> {
    all().iter().find(|m| m.id == id)
}

/// Categories in catalog order.
pub fn categories() -> Vec<&'static str> {
    let mut out: Vec<&str> = Vec::new();
    for m in all() {
        if !out.contains(&m.category.as_str()) {
            out.push(&m.category);
        }
    }
    out
}

fn changes_lock() -> &'static RwLock<BTreeMap<String, Change>> {
    static CHANGES: OnceLock<RwLock<BTreeMap<String, Change>>> = OnceLock::new();
    CHANGES.get_or_init(Default::default)
}

/// Uses these changes from now on (at start, and after the editor saved).
pub fn set_changes(changes: BTreeMap<String, Change>) {
    *changes_lock().write().unwrap() = changes;
}

/// The text and singular text a message has now.
pub fn current(message: &Message, change: Option<&Change>) -> (String, Option<String>) {
    let text = change.and_then(|c| c.text.clone()).unwrap_or_else(|| message.text.clone());
    let one = change.and_then(|c| c.one.clone()).or_else(|| message.one.clone());
    (text, one)
}

/// The message `id` with its {placeholders} filled, or None if the user
/// switched it off. Use the `msg!` macro.
pub fn text(id: &str, args: &[(&str, String)]) -> Option<String> {
    let Some(message) = by_id(id) else {
        debug_assert!(false, "unknown message {id}");
        return Some(id.to_string());
    };
    let changes = changes_lock().read().unwrap();
    let change = changes.get(id);
    if change.is_some_and(|c| c.off) {
        return None;
    }
    let (text, one) = current(message, change);
    let is_one = args.iter().any(|(k, v)| *k == "n" && v == "1");
    let template = if is_one { one.unwrap_or(text) } else { text };
    Some(render(&template, args))
}

/// Fills {name} placeholders. Empty values leave no doubled spaces or
/// dangling separators behind.
pub fn render(template: &str, args: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (key, value) in args {
        out = out.replace(&format!("{{{key}}}", key = key), value);
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    words.join(" ").trim_matches(|c: char| c == ',' || c.is_whitespace()).to_string()
}

/// A message about `deck`: as it is for the selected deck, wrapped in
/// "deck_other" (or `wrapper`) for another one.
pub fn on_deck(current_deck: u8, deck: u8, text: Option<String>) -> Option<String> {
    on_deck_with("deck_other", current_deck, deck, text)
}

/// Like `on_deck`, with the time warnings' wrapper.
pub fn on_deck_warning(current_deck: u8, deck: u8, text: Option<String>) -> Option<String> {
    on_deck_with("deck_other_warning", current_deck, deck, text)
}

fn on_deck_with(wrapper: &str, current_deck: u8, deck: u8, text: Option<String>) -> Option<String> {
    let text = text?;
    if deck == current_deck {
        return Some(capitalize(&text));
    }
    let inner = lowercase_first(&text);
    // Without the wrapper the deck can't be told, so keep the plain text then.
    Some(self::text(wrapper, &[("deck", deck.to_string()), ("message", inner)]).unwrap_or(text))
}

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// "Playing" -> "playing", but "BPM" and "Auto DJ" stay as they are.
fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => {
            first.to_lowercase().chain(std::iter::once(second)).chain(chars).collect()
        }
        _ => text.to_string(),
    }
}

/// Placeholders a text uses: "{deck} {time}" -> ["deck", "time"].
pub fn placeholders(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        let name = &after[..end];
        let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if valid && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
        rest = &after[end + 1..];
    }
    out
}

/// `msg!("deck_loaded", track = summary)`: the message text, or None if
/// switched off.
#[macro_export]
macro_rules! msg {
    ($id:literal $(, $key:ident = $value:expr)* $(,)?) => {
        $crate::messages::text($id, &[$((stringify!($key), ($value).to_string())),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn catalog_parses_with_unique_ids() {
        let mut seen = HashSet::new();
        for m in all() {
            assert!(seen.insert(m.id.as_str()), "duplicate message id {}", m.id);
            assert!(!m.text.is_empty() && !m.name.is_empty(), "{} needs a text and a name", m.id);
            if let Some(one) = &m.one {
                assert!(placeholders(&m.text).contains(&"n".to_string()), "{}: 'one' needs {{n}} in text", m.id);
                assert_eq!(placeholders(one), placeholders(&m.text), "{}: 'one' uses other placeholders", m.id);
            }
        }
    }

    /// Every msg!(...) in the code names a message that exists and gives
    /// every placeholder its default text uses; every message is used.
    #[test]
    fn code_and_catalog_agree() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut used: HashMap<String, Vec<String>> = HashMap::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("messages.rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for (id, args) in macro_calls(&source) {
                let message = by_id(&id).unwrap_or_else(|| panic!("{}: unknown message {id}", path.display()));
                for name in placeholders(&message.text) {
                    assert!(args.contains(&name), "{}: msg!(\"{id}\") misses {name}", path.display());
                }
                used.entry(id).or_default().extend(args);
            }
        }
        // Wrappers are filled by on_deck.
        for wrapper in ["deck_other", "deck_other_warning"] {
            used.insert(wrapper.into(), vec!["deck".into(), "message".into()]);
        }
        for m in all() {
            assert!(used.contains_key(&m.id), "message {} is never used", m.id);
        }
    }

    /// (id, argument names) of every `msg!(` call in `source`.
    fn macro_calls(source: &str) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        let mut rest = source;
        while let Some(start) = rest.find("msg!(") {
            let after = rest[start + 5..].trim_start();
            let Some(call) = after.strip_prefix('"') else {
                rest = after;
                continue;
            };
            let id_end = call.find('"').unwrap();
            let id = call[..id_end].to_string();
            // Up to the closing parenthesis, splitting at top-level commas.
            let mut depth = 1;
            let mut args = Vec::new();
            let mut current = String::new();
            for c in call[id_end + 1..].chars() {
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
                if c == ',' && depth == 1 {
                    args.push(std::mem::take(&mut current));
                } else {
                    current.push(c);
                }
            }
            args.push(current);
            let names = args
                .iter()
                .filter_map(|a| a.split_once('=').map(|(name, _)| name.trim().to_string()))
                .filter(|n| !n.is_empty())
                .collect();
            out.push((id, names));
            rest = &call[id_end..];
        }
        out
    }

    #[test]
    fn renders_placeholders() {
        let args = [("deck", "2".to_string()), ("message", "playing".to_string())];
        assert_eq!(render("Deck {deck} {message}", &args), "Deck 2 playing");
        assert_eq!(render("{label} {value}", &[("label", String::new()), ("value", "75%".into())]), "75%");
        assert_eq!(placeholders("{a} and {b}, {a} {not closed"), vec!["a", "b"]);
    }

    #[test]
    fn deck_wrapping() {
        assert_eq!(on_deck(1, 1, Some("playing".into())).as_deref(), Some("Playing"));
        assert_eq!(on_deck(1, 2, Some("Playing".into())).as_deref(), Some("Deck 2 playing"));
        assert_eq!(on_deck(1, 2, Some("BPM 120".into())).as_deref(), Some("Deck 2 BPM 120"));
        assert_eq!(on_deck_warning(2, 1, Some("one minute left".into())).as_deref(), Some("Deck 1, one minute left"));
        assert_eq!(on_deck(1, 2, None), None);
    }

    #[test]
    fn singular_text() {
        assert_eq!(crate::msg!("time_end_warning", n = 1).as_deref(), Some("1 second left"));
        assert_eq!(crate::msg!("time_end_warning", n = 30).as_deref(), Some("30 seconds left"));
    }

    #[test]
    fn changes_round_trip_through_toml() {
        let cases = [
            Change { off: true, ..Change::default() },
            Change { text: Some("Play \"now\"".into()), ..Change::default() },
            Change { off: true, text: Some("x".into()), one: Some("y".into()) },
        ];
        for change in cases {
            let value: toml::Value = toml::from_str(&format!("v = {}", change.to_toml())).unwrap();
            let raw: RawChange = value["v"].clone().try_into().unwrap();
            assert_eq!(Change::from(raw), change);
        }
    }
}
