use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CONFIG: &str = include_str!("default_config.toml");
/// Default keys of the versions before 1.0, which copied all of them into
/// config.toml (see `migrate`).
const LEGACY_KEYS: &str = include_str!("legacy_keys.toml");

#[derive(Debug, Deserialize)]
pub struct Config {
    pub general: General,
    /// Function id (or "id@deckN") -> keys, for functions whose keys the
    /// user changed. Other functions keep their built-in keys.
    #[serde(default)]
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// Advanced custom keys bound to any Mixxx control.
    #[serde(default)]
    pub keys: Vec<Binding>,
}

#[derive(Debug, Deserialize)]
pub struct General {
    pub mixxx_path: String,
    #[serde(default)]
    pub mixxx_args: Vec<String>,
    #[serde(default = "default_port")]
    pub port: u16,
}

/// One `[[keys]]` entry, or the action part of a function in functions.toml.
/// Which fields are required depends on `action`;
/// `actions::Action::from_binding` validates them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Binding {
    #[serde(default)]
    pub key: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deck: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_format: Option<String>,
    /// press/set: text spoken afterwards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirm: Option<String>,
    /// Repeat while the key is held (default: only for "adjust" and
    /// "beatgrid_move").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<bool>,
}

impl Binding {
    /// Applies `f` to every text field that may hold template placeholders.
    pub fn map_strings(&mut self, f: impl Fn(&str) -> String) {
        for field in [
            &mut self.group,
            &mut self.control,
            &mut self.what,
            &mut self.label,
            &mut self.report,
            &mut self.report_label,
            &mut self.confirm,
        ]
        .into_iter()
        .flatten()
        {
            *field = f(field);
        }
    }
}

fn default_port() -> u16 {
    52764
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("MixxxAccess")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub struct Loaded {
    pub config: Config,
    pub path: PathBuf,
    /// The config file was created just now (first start for this user).
    pub created: bool,
}

/// Loads %APPDATA%\MixxxAccess\config.toml, creating it on first run with the
/// detected Mixxx location. A file from before 1.0 is migrated first.
pub fn load_or_create() -> Result<Loaded, String> {
    let path = config_path();
    let created = !path.exists();
    if created {
        let dir = config_dir();
        let mixxx = detect_mixxx();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        fs::write(&path, first_run_config(mixxx.as_deref()))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    let mut config = load(&path)?;
    if migrate(&mut config) {
        let backup = path.with_extension("toml.bak");
        if !backup.exists() {
            let _ = fs::copy(&path, &backup);
        }
        fs::write(&path, render(&config.general, &config.keys)?)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        crate::applog::line(format!(
            "settings file converted to the new format (old one kept as {})",
            backup.display()
        ));
    }

    // Mixxx reinstalled elsewhere: use the one we can find, keep the file as is.
    if !Path::new(&config.general.mixxx_path).exists()
        && let Some(found) = detect_mixxx()
    {
        crate::applog::line(format!(
            "mixxx_path {} does not exist, using {found}",
            config.general.mixxx_path
        ));
        config.general.mixxx_path = found;
    }
    Ok(Loaded { config, path, created })
}

/// Reads a config file as it is.
pub fn load(path: &Path) -> Result<Config, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    toml::from_str(strip_bom(&text)).map_err(|e| format!("error in {}: {e}", path.display()))
}

/// Before 1.0, config.toml got a copy of every default key, which then
/// overrode improved defaults forever. Drops [[keys]] entries that are such
/// copies; the user's own entries stay. Returns true if anything was dropped.
fn migrate(config: &mut Config) -> bool {
    #[derive(Deserialize)]
    struct Legacy {
        keys: Vec<Binding>,
    }
    let legacy: Legacy = toml::from_str(LEGACY_KEYS).expect("legacy keys are valid");
    let before = config.keys.len();
    config.keys.retain(|binding| !legacy.keys.contains(binding));
    config.keys.len() != before
}

/// Writes the shortcuts table into the config file, leaving the rest of the
/// file (general settings, custom keys, comments) as it is.
pub fn save_shortcuts(path: &Path, shortcuts: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    let text = fs::read_to_string(path).unwrap_or_else(|_| first_run_config(None));
    let updated = replace_shortcuts(strip_bom(&text), shortcuts);
    // Check before writing: a broken file would stop Mixxx Access from starting.
    toml::from_str::<Config>(&updated).map_err(|e| format!("internal error: {e}"))?;
    fs::write(path, updated).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

const ADVANCED_MARKER: &str = "# --- Advanced";

fn replace_shortcuts(text: &str, shortcuts: &BTreeMap<String, Vec<String>>) -> String {
    let mut block = String::from("[shortcuts]\n");
    for (id, keys) in shortcuts {
        let keys: Vec<String> = keys.iter().map(|k| format!("\"{k}\"")).collect();
        block.push_str(&format!("\"{id}\" = [{}]\n", keys.join(", ")));
    }
    let lines: Vec<&str> = text.lines().collect();
    let is_end = |line: &str| {
        let t = line.trim_start();
        t.starts_with('[') || t.starts_with(ADVANCED_MARKER)
    };
    let mut out = String::new();
    match lines.iter().position(|l| l.trim() == "[shortcuts]") {
        Some(start) => {
            let end = lines[start + 1..]
                .iter()
                .position(|l| is_end(l))
                .map_or(lines.len(), |i| start + 1 + i);
            for line in &lines[..start] {
                out.push_str(line);
                out.push('\n');
            }
            out.push_str(&block);
            if end < lines.len() {
                out.push('\n');
            }
            for line in &lines[end..] {
                out.push_str(line);
                out.push('\n');
            }
        }
        None => {
            // Before the custom keys, or at the end.
            let at = lines
                .iter()
                .position(|l| l.trim_start().starts_with(ADVANCED_MARKER) || l.trim() == "[[keys]]")
                .unwrap_or(lines.len());
            for line in &lines[..at] {
                out.push_str(line);
                out.push('\n');
            }
            out.push_str(&block);
            out.push('\n');
            for line in &lines[at..] {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Where Mixxx is: the location chosen in the installer, Mixxx's own
/// registry entry, or a standard install folder. Older config.toml files may
/// still contain removed settings (announce, decks...); unknown entries are
/// ignored.
pub fn detect_mixxx() -> Option<String> {
    let from_registry = crate::registry::installer_mixxx_path()
        .filter(|path| Path::new(path).exists())
        .or_else(crate::registry::registered_mixxx);
    if from_registry.is_some() {
        return from_registry;
    }
    let roots = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"];
    let mut candidates: Vec<PathBuf> = roots
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("Mixxx").join("mixxx.exe"))
        .collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Programs").join("Mixxx").join("mixxx.exe"));
    }
    candidates
        .into_iter()
        .find(|path| path.exists())
        .map(|path| path.to_string_lossy().into_owned())
}

/// The default config text (comments kept) with the Mixxx location filled in.
fn first_run_config(mixxx_path: Option<&str>) -> String {
    fill_general(mixxx_path, None, None)
}

/// The default config text with these general settings, then custom keys.
fn render(general: &General, keys: &[Binding]) -> Result<String, String> {
    let mut text = fill_general(Some(&general.mixxx_path), Some(&general.mixxx_args), Some(general.port));
    if !keys.is_empty() {
        #[derive(Serialize)]
        struct Keys<'a> {
            keys: &'a [Binding],
        }
        text.push('\n');
        text.push_str(&toml::to_string(&Keys { keys }).map_err(|e| e.to_string())?);
    }
    Ok(text)
}

fn fill_general(mixxx_path: Option<&str>, args: Option<&[String]>, port: Option<u16>) -> String {
    let mut out = String::with_capacity(DEFAULT_CONFIG.len() + 64);
    for line in DEFAULT_CONFIG.lines() {
        let replaced = match line.split('=').next().map(str::trim) {
            Some("mixxx_path") => mixxx_path.map(|p| format!("mixxx_path = {}", toml_string(p))),
            Some("mixxx_args") => args.map(|a| {
                let items: Vec<String> = a.iter().map(|s| toml_string(s)).collect();
                format!("mixxx_args = [{}]", items.join(", "))
            }),
            Some("port") => port.map(|p| format!("port = {p}")),
            _ => None,
        };
        out.push_str(replaced.as_deref().unwrap_or(line));
        out.push('\n');
    }
    out
}

/// Notepad and the installer may write a UTF-8 byte order mark, which TOML rejects.
fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn toml_string(value: &str) -> String {
    if value.contains('\'') {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("'{value}'") // literal string: backslashes as is
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_parses() {
        let config: Config = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.keys.is_empty());
        assert!(config.shortcuts.is_empty());
        assert_eq!(config.general.port, 52764);
    }

    #[test]
    fn first_run_config_sets_mixxx_path() {
        let text = first_run_config(Some(r"D:\Apps\Mixxx\mixxx.exe"));
        let config: Config = toml::from_str(&text).unwrap();
        assert_eq!(config.general.mixxx_path, r"D:\Apps\Mixxx\mixxx.exe");
        assert!(text.contains("# Shortcuts you changed."));
    }

    #[test]
    fn first_run_config_without_choices_is_the_default() {
        assert_eq!(first_run_config(None).trim_end(), DEFAULT_CONFIG.trim_end());
    }

    #[test]
    fn settings_from_older_versions_still_load() {
        let old = DEFAULT_CONFIG.replace(
            "port = 52764",
            "port = 52764
announce = false
decks = 2
keyboard_navigation = false",
        );
        let config: Config = toml::from_str(&old).unwrap();
        assert_eq!(config.general.port, 52764);
    }

    #[test]
    fn old_full_copies_are_migrated() {
        // A pre-1.0 file: every default key copied, plus one of the user's own.
        let legacy_part = LEGACY_KEYS;
        let text = format!(
            "[general]\nmixxx_path = 'x'\nmixxx_args = ['a b.wav']\nport = 5000\n\n{legacy_part}\n\
             [[keys]]\nkey = \"ctrl+alt+shift+f20\"\naction = \"stop_speech\"\n"
        );
        let mut config: Config = toml::from_str(&text).unwrap();
        assert!(config.keys.len() > 100);
        assert!(migrate(&mut config));
        assert_eq!(config.keys.len(), 1);
        assert_eq!(config.keys[0].key, "ctrl+alt+shift+f20");
        // The rewritten file keeps the settings and the user's key.
        let rendered = render(&config.general, &config.keys).unwrap();
        let again: Config = toml::from_str(&rendered).unwrap();
        assert_eq!(again.general.mixxx_args, vec!["a b.wav".to_string()]);
        assert_eq!(again.general.port, 5000);
        assert_eq!(again.keys, config.keys);
        assert!(!migrate(&mut toml::from_str(&rendered).unwrap()));
    }

    #[test]
    fn shortcuts_are_saved_in_place() {
        let mut shortcuts = BTreeMap::new();
        shortcuts.insert("play@deck2".to_string(), vec!["ctrl+alt+shift+l".to_string()]);
        shortcuts.insert("eject".to_string(), vec![]);
        let text = format!(
            "{}\n[[keys]]\nkey = \"ctrl+alt+shift+f20\"\naction = \"stop_speech\"\n",
            first_run_config(Some("m.exe"))
        );
        let saved = replace_shortcuts(&text, &shortcuts);
        let config: Config = toml::from_str(&saved).unwrap();
        assert_eq!(config.shortcuts, shortcuts);
        assert_eq!(config.keys.len(), 1);
        assert_eq!(config.general.mixxx_path, "m.exe");
        assert!(saved.contains("# --- Advanced"));
        // Saving again replaces the block instead of adding another.
        shortcuts.remove("eject");
        let again = replace_shortcuts(&saved, &shortcuts);
        assert_eq!(toml::from_str::<Config>(&again).unwrap().shortcuts, shortcuts);
        assert_eq!(again.matches("[shortcuts]").count(), 1);
        // A file without the table gets one.
        let bare = "[general]\nmixxx_path = 'x'\n";
        let added = replace_shortcuts(bare, &shortcuts);
        assert_eq!(toml::from_str::<Config>(&added).unwrap().shortcuts, shortcuts);
    }

    #[test]
    fn toml_strings_handle_quotes() {
        let value: toml::Value = toml::from_str(&format!("p = {}", toml_string(r"C:\it's\x"))).unwrap();
        assert_eq!(value["p"].as_str(), Some(r"C:\it's\x"));
    }
}
