use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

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
    #[serde(default)]
    pub settings: Settings,
    /// Message id -> the user's change of that spoken text (messages.rs).
    #[serde(default)]
    pub announcements: BTreeMap<String, crate::messages::RawChange>,
}

impl Config {
    pub fn announcement_changes(&self) -> BTreeMap<String, crate::messages::Change> {
        self.announcements.iter().map(|(id, raw)| (id.clone(), raw.clone().into())).collect()
    }
}

/// The few behaviour settings ([settings] in config.toml; only the ones that
/// differ from the defaults are written).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// First time warning, seconds before the end of a track; 0 = none.
    pub first_warning_seconds: u32,
    /// Clipping is said again only after this many seconds without any.
    pub clipping_quiet_seconds: u32,
    /// How often the beatmatch monitor speaks, in seconds.
    pub beatmatch_interval: f64,
    /// Beats closer than this many milliseconds count as aligned.
    pub beatmatch_aligned_ms: f64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            first_warning_seconds: 60,
            clipping_quiet_seconds: 30,
            beatmatch_interval: 1.5,
            beatmatch_aligned_ms: 10.0,
        }
    }
}

/// One setting as the Settings window shows it.
pub struct SettingInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub get: fn(&Settings) -> f64,
    pub set: fn(&mut Settings, f64),
}

pub const SETTINGS: &[SettingInfo] = &[
    SettingInfo {
        key: "first_warning_seconds",
        label: "&First time warning, seconds before the end of a track (0 = no warning)",
        min: 0.0,
        max: 600.0,
        get: |s| f64::from(s.first_warning_seconds),
        set: |s, v| s.first_warning_seconds = v.round() as u32,
    },
    SettingInfo {
        key: "clipping_quiet_seconds",
        label: "Say &clipping again only after this many seconds without clipping",
        min: 0.0,
        max: 600.0,
        get: |s| f64::from(s.clipping_quiet_seconds),
        set: |s, v| s.clipping_quiet_seconds = v.round() as u32,
    },
    SettingInfo {
        key: "beatmatch_interval",
        label: "&Beatmatch monitor speaks every this many seconds",
        min: 0.5,
        max: 10.0,
        get: |s| s.beatmatch_interval,
        set: |s, v| s.beatmatch_interval = v,
    },
    SettingInfo {
        key: "beatmatch_aligned_ms",
        label: "Beats count as &aligned within this many milliseconds",
        min: 1.0,
        max: 50.0,
        get: |s| s.beatmatch_aligned_ms,
        set: |s, v| s.beatmatch_aligned_ms = v,
    },
];

fn settings_lock() -> &'static RwLock<Settings> {
    static SETTINGS_NOW: std::sync::OnceLock<RwLock<Settings>> = std::sync::OnceLock::new();
    SETTINGS_NOW.get_or_init(Default::default)
}

/// The settings in use.
pub fn settings() -> Settings {
    *settings_lock().read().unwrap()
}

pub fn set_settings(settings: Settings) {
    *settings_lock().write().unwrap() = settings;
}

/// Uses the settings and announcement changes of `config` from now on.
pub fn apply(config: &Config) {
    set_settings(config.settings);
    crate::messages::set_changes(config.announcement_changes());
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

/// Marks a portable copy: with this file next to mixxxaccess.exe (the
/// portable zip has it), settings and logs stay in that folder instead of
/// %APPDATA% and %LOCALAPPDATA%, so nothing is left on the PC.
pub const PORTABLE_MARKER: &str = "portable.dat";

/// The program folder of a portable copy, or None for an installed one.
pub fn portable_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join(PORTABLE_MARKER).is_file().then_some(dir)
}

/// %APPDATA%\MixxxAccess, or the program folder of a portable copy.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = portable_dir() {
        return dir;
    }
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

/// Loads config.toml from `config_dir()`, creating it on first run with the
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
    drop_legacy_keys(&mut config.keys)
}

/// Removes copies of the pre-1.0 default keys; true if there were any.
pub fn drop_legacy_keys(keys: &mut Vec<Binding>) -> bool {
    #[derive(Deserialize)]
    struct Legacy {
        keys: Vec<Binding>,
    }
    let legacy: Legacy = toml::from_str(LEGACY_KEYS).expect("legacy keys are valid");
    let before = keys.len();
    keys.retain(|binding| !legacy.keys.contains(binding));
    keys.len() != before
}

/// Writes the shortcuts table into the config file, leaving the rest of the
/// file (general settings, custom keys, comments) as it is.
pub fn save_shortcuts(path: &Path, shortcuts: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    save_section(path, |text| replace_shortcuts(text, shortcuts))
}

/// Writes the [settings] table: the settings that differ from the defaults.
pub fn save_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    let lines = settings_lines(settings);
    save_section(path, |text| replace_section(text, "[settings]", &lines))
}

/// The [settings] entries for `settings`: only values that aren't the default.
pub fn settings_lines(settings: &Settings) -> Vec<String> {
    let defaults = Settings::default();
    SETTINGS
        .iter()
        .filter(|info| (info.get)(settings) != (info.get)(&defaults))
        .map(|info| format!("{} = {}", info.key, crate::format::number((info.get)(settings))))
        .collect()
}

/// Sets the settings a `[settings]` table names, checking their ranges.
pub fn overlay_settings(settings: &mut Settings, table: &toml::Table) -> Result<(), String> {
    for info in SETTINGS {
        let Some(value) = table.get(info.key) else { continue };
        let number = value
            .as_float()
            .or_else(|| value.as_integer().map(|i| i as f64))
            .ok_or_else(|| format!("{} is not a number", info.key))?;
        if !(info.min..=info.max).contains(&number) {
            return Err(format!("{} = {} is outside {} to {}", info.key, number, info.min, info.max));
        }
        (info.set)(settings, number);
    }
    Ok(())
}

/// Writes the [announcements] table: the messages the user changed.
pub fn save_announcements(
    path: &Path,
    changes: &BTreeMap<String, crate::messages::Change>,
) -> Result<(), String> {
    let lines = announcement_lines(changes);
    save_section(path, |text| replace_section(text, "[announcements]", &lines))
}

pub fn announcement_lines(changes: &BTreeMap<String, crate::messages::Change>) -> Vec<String> {
    changes
        .iter()
        .filter(|(_, change)| !change.is_empty())
        .map(|(id, change)| format!("{id} = {}", change.to_toml()))
        .collect()
}

/// Adds [[keys]] entries at the end of config.toml.
pub fn append_custom_keys(path: &Path, bindings: &[Binding]) -> Result<(), String> {
    if bindings.is_empty() {
        return Ok(());
    }
    save_section(path, |text| {
        let mut out = text.trim_end().to_string();
        out.push('\n');
        out.push_str(&custom_key_text(bindings));
        out
    })
}

/// `bindings` as [[keys]] tables.
pub fn custom_key_text(bindings: &[Binding]) -> String {
    let mut out = String::new();
    for binding in bindings {
        out.push_str("\n[[keys]]\n");
        out.push_str(&toml::to_string(binding).unwrap_or_default());
    }
    out
}

fn save_section(path: &Path, replace: impl FnOnce(&str) -> String) -> Result<(), String> {
    let text = fs::read_to_string(path).unwrap_or_else(|_| first_run_config(None));
    let updated = replace(strip_bom(&text));
    // Check before writing: a broken file would stop Mixxx Access from starting.
    toml::from_str::<Config>(&updated).map_err(|e| format!("internal error: {e}"))?;
    fs::write(path, updated).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

const ADVANCED_MARKER: &str = "# --- Advanced";
/// Comment blocks that introduce a section start with this, so they belong
/// to the next section, not to the table above them.
const SECTION_COMMENT: &str = "# ---";

fn replace_shortcuts(text: &str, shortcuts: &BTreeMap<String, Vec<String>>) -> String {
    replace_section(text, "[shortcuts]", &shortcut_lines(shortcuts))
}

pub fn shortcut_lines(shortcuts: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    shortcuts
        .iter()
        .map(|(id, keys)| {
            let keys: Vec<String> = keys.iter().map(|k| format!("\"{k}\"")).collect();
            format!("\"{id}\" = [{}]", keys.join(", "))
        })
        .collect()
}

/// Replaces the table `header` (up to the next table or section comment)
/// with `entries`, or adds it before the custom keys.
fn replace_section(text: &str, header: &str, entries: &[String]) -> String {
    let mut block = format!("{header}\n");
    for entry in entries {
        block.push_str(entry);
        block.push('\n');
    }
    let lines: Vec<&str> = text.lines().collect();
    let is_end = |line: &str| {
        let t = line.trim_start();
        t.starts_with('[') || t.starts_with(SECTION_COMMENT)
    };
    let mut out = String::new();
    match lines.iter().position(|l| l.trim() == header) {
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
pub(crate) fn first_run_config(mixxx_path: Option<&str>) -> String {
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
    fn settings_and_announcements_are_saved_in_their_sections() {
        let dir = std::env::temp_dir().join(format!("mixxxaccess-config-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        fs::write(&path, first_run_config(Some("m.exe"))).unwrap();

        let settings = Settings { first_warning_seconds: 90, beatmatch_interval: 2.5, ..Settings::default() };
        save_settings(&path, &settings).unwrap();
        let mut changes = BTreeMap::new();
        changes.insert("deck_playing".to_string(), crate::messages::Change { off: true, ..Default::default() });
        changes.insert(
            "deck_loaded".to_string(),
            crate::messages::Change { text: Some("{track}".into()), ..Default::default() },
        );
        save_announcements(&path, &changes).unwrap();
        let mut shortcuts = BTreeMap::new();
        shortcuts.insert("eject".to_string(), vec![]);
        save_shortcuts(&path, &shortcuts).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        let config: Config = toml::from_str(&text).unwrap();
        assert_eq!(config.settings, settings);
        assert_eq!(config.announcement_changes(), changes);
        assert_eq!(config.shortcuts, shortcuts);
        // Only changed settings are written, and each table once.
        assert!(text.contains("first_warning_seconds = 90\n"));
        assert!(!text.contains("clipping_quiet_seconds = 30\n"));
        assert_eq!(text.matches("\n[settings]").count(), 1);
        assert_eq!(text.matches("\n[announcements]").count(), 1);
        // Saving the defaults empties the table again.
        save_settings(&path, &Settings::default()).unwrap();
        let config: Config = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(config.settings, Settings::default());
        assert_eq!(config.announcement_changes(), changes);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn toml_strings_handle_quotes() {
        let value: toml::Value = toml::from_str(&format!("p = {}", toml_string(r"C:\it's\x"))).unwrap();
        assert_eq!(value["p"].as_str(), Some(r"C:\it's\x"));
    }
}
