//! Export and import of keys (and, if wanted, settings and announcements),
//! to share them or move them to another computer. The file is a small
//! config.toml: [shortcuts], [[keys]], [settings], [announcements]. A whole
//! config.toml can be imported too; its Mixxx location is ignored.

use std::fs;
use std::path::Path;

use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDYES, MB_ICONQUESTION, MB_YESNOCANCEL};
use windows::core::PWSTR;

use super::*;
use crate::config::Binding;
use crate::messages::{Change, RawChange};

/// What an exported (or any config.toml) file holds.
#[derive(Debug, Default, serde::Deserialize)]
pub(super) struct KeyFile {
    #[serde(default)]
    pub shortcuts: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub keys: Vec<Binding>,
    #[serde(default)]
    pub settings: Option<toml::Table>,
    #[serde(default)]
    pub announcements: BTreeMap<String, RawChange>,
}

impl KeyFile {
    pub fn parse(text: &str) -> Result<KeyFile, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut file: KeyFile = toml::from_str(text).map_err(|e| e.to_string())?;
        // An old config.toml held copies of the default keys.
        config::drop_legacy_keys(&mut file.keys);
        Ok(file)
    }

    fn has_keys(&self) -> bool {
        !self.shortcuts.is_empty() || !self.keys.is_empty()
    }

    fn has_extras(&self) -> bool {
        self.settings.as_ref().is_some_and(|t| !t.is_empty()) || !self.announcements.is_empty()
    }
}

/// The text of an export file.
pub(super) fn export_text(
    shortcuts: &BTreeMap<String, Vec<String>>,
    custom: &[Binding],
    extras: Option<(&config::Settings, &BTreeMap<String, Change>)>,
) -> String {
    let mut out = format!(
        "# Mixxx Access keys, exported from version {}.\n\
         # Import them in the key editor: Import keys...\n\
         # Only changes from the built-in keys are listed.\n\n[shortcuts]\n",
        env!("CARGO_PKG_VERSION")
    );
    for line in config::shortcut_lines(shortcuts) {
        out.push_str(&line);
        out.push('\n');
    }
    if let Some((settings, announcements)) = extras {
        out.push_str("\n[settings]\n");
        for line in config::settings_lines(settings) {
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str("\n[announcements]\n");
        for line in config::announcement_lines(announcements) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out.push_str(&config::custom_key_text(custom));
    out
}

/// A key the import gives a function that has it already elsewhere.
#[derive(Debug, PartialEq)]
pub(super) struct Move {
    pub key: String,
    pub to: String,
    pub from: String,
}

/// What adding imported shortcuts to the current keys does.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Merge {
    /// (function, key) for keys nobody has yet.
    pub add: Vec<(String, String)>,
    /// Keys another function has now.
    pub moves: Vec<Move>,
    /// Keys that can't be used: invalid, reserved, or a custom key.
    pub skipped: Vec<String>,
    /// References this version doesn't know, kept as they are.
    pub unknown: BTreeMap<String, Vec<String>>,
}

pub(super) fn plan_merge(
    current: &BTreeMap<String, Vec<String>>,
    imported: &BTreeMap<String, Vec<String>>,
    blocked: impl Fn(Hotkey) -> bool,
) -> Merge {
    let mut merge = Merge::default();
    for (reference, keys) in imported {
        if catalog::resolve(reference).is_none() {
            merge.unknown.insert(reference.clone(), keys.clone());
            continue;
        }
        for key in keys {
            let Ok(hotkey) = keys::parse(key) else {
                merge.skipped.push(key.clone());
                continue;
            };
            let key = hotkey.canonical();
            if blocked(hotkey) {
                merge.skipped.push(key);
                continue;
            }
            match current.iter().find(|(_, owned)| owned.contains(&key)) {
                Some((owner, _)) if owner == reference => {}
                Some((owner, _)) => merge.moves.push(Move { key, to: reference.clone(), from: owner.clone() }),
                None => merge.add.push((reference.clone(), key)),
            }
        }
    }
    merge
}

fn file_dialog(owner: HWND, save: bool, name: &str) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 1024];
    for (i, c) in name.encode_utf16().take(1000).enumerate() {
        buffer[i] = c;
    }
    let filter: Vec<u16> = "Mixxx Access keys (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0".encode_utf16().collect();
    let extension = wide("toml");
    let title = wide(if save { "Export keys" } else { "Import keys" });
    // Documents the first time; Windows remembers the folder used after that.
    let documents = std::env::var("USERPROFILE").map(|p| format!("{p}\\Documents")).unwrap_or_default();
    let initial = wide(&documents);
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrDefExt: PCWSTR(extension.as_ptr()),
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrInitialDir: if documents.is_empty() { PCWSTR::null() } else { PCWSTR(initial.as_ptr()) },
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let chosen = unsafe { if save { GetSaveFileNameW(&mut dialog) } else { GetOpenFileNameW(&mut dialog) } };
    if !chosen.as_bool() {
        return None;
    }
    let len = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

// --- Export -------------------------------------------------------------------

pub fn export() {
    let Some((window, path, shortcuts)) = with_editor(|e| (e.ui.window, e.path.clone(), e.overrides())) else {
        return;
    };
    let config = match config::load(&path) {
        Ok(config) => config,
        Err(e) => {
            message(window, &format!("The settings file has an error:\n\n{e}"), MB_OK | MB_ICONERROR);
            return;
        }
    };
    let announcements = config.announcement_changes();
    let has_extras = config.settings != config::Settings::default() || !announcements.is_empty();
    let extras = has_extras
        && message(
            window,
            "Export your settings and announcements too?\n\nYes: keys, settings and announcements.\nNo: keys only.",
            MB_YESNO | MB_ICONQUESTION,
        );
    let Some(target) = file_dialog(window, true, "Mixxx Access keys.toml") else { return };
    let text = export_text(&shortcuts, &config.keys, extras.then_some((&config.settings, &announcements)));
    match fs::write(&target, text) {
        Ok(()) => {
            let count = shortcuts.len() + config.keys.len();
            speak_later(format!(
                "Exported to {}: {count} changed {}",
                file_name(&target),
                if count == 1 { "function" } else { "functions and keys" }
            ));
        }
        Err(e) => {
            message(window, &format!("Cannot write {}:\n\n{e}", target.display()), MB_OK | MB_ICONERROR);
        }
    }
}

// --- Import -------------------------------------------------------------------

pub fn import() {
    let Some((window, path)) = with_editor(|e| (e.ui.window, e.path.clone())) else { return };
    let Some(source) = file_dialog(window, false, "") else { return };
    let file = match fs::read_to_string(&source).map_err(|e| e.to_string()).and_then(|t| KeyFile::parse(&t)) {
        Ok(file) => file,
        Err(e) => {
            message(window, &format!("{} can't be read:\n\n{e}", file_name(&source)), MB_OK | MB_ICONERROR);
            return;
        }
    };
    if !file.has_keys() && !file.has_extras() {
        message(window, "This file has no Mixxx Access keys, settings or announcements.", MB_OK | MB_ICONINFORMATION);
        return;
    }
    // Custom keys that work in this version.
    let (custom, invalid): (Vec<Binding>, Vec<Binding>) = file
        .keys
        .iter()
        .cloned()
        .partition(|b| keys::parse(&b.key).is_ok() && (b.action == "none" || Bound::custom(b).is_ok()));

    let mut replace = false;
    if file.has_keys() {
        let text = wide(&format!(
            "How should the keys from {} be used?\n\n\
             Yes: replace your keys with them (everything else gets the built-in keys).\n\
             No: add them to your keys.\n\
             Cancel: import nothing.",
            file_name(&source)
        ));
        let title = wide("Import keys");
        let answer = unsafe {
            MessageBoxW(Some(window), PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_YESNOCANCEL | MB_ICONQUESTION)
        };
        if answer == IDCANCEL {
            return;
        }
        replace = answer == IDYES;
    }
    let extras = file.has_extras()
        && ask(window, "The file also has settings and announcements. Use them too?\n\nYour other announcement changes stay.");
    if !file.has_keys() && !extras {
        return;
    }

    let result = if replace { import_replace(&path, &file, &custom) } else { import_merge(window, &path, &file, &custom) };
    let summary = match result {
        Ok(Some(summary)) => summary,
        Ok(None) => return,
        Err(e) => {
            message(window, &e, MB_OK | MB_ICONERROR);
            return;
        }
    };
    let mut notes = vec![summary];
    if extras {
        if let Err(e) = import_extras(&path, &file) {
            message(window, &format!("The settings or announcements were not imported:\n\n{e}"), MB_OK | MB_ICONERROR);
        } else {
            notes.push("settings and announcements imported".into());
        }
    }
    if !invalid.is_empty() {
        notes.push(format!("{} custom keys skipped because they don't work in this version", invalid.len()));
    }
    // Show what the file now says, and switch the running Mixxx Access to it.
    with_editor(|e| {
        e.modified = None;
        e.reload_if_changed();
    });
    speak_later(notes.join(". "));
}

/// Custom keys that aren't in config.toml yet (by key).
fn new_custom_keys(own: &[(Hotkey, String)], imported: &[Binding]) -> Vec<Binding> {
    let mut seen: Vec<Hotkey> = own.iter().map(|(k, _)| *k).collect();
    let mut out = Vec::new();
    for binding in imported {
        let Ok(hotkey) = keys::parse(&binding.key) else { continue };
        if !seen.contains(&hotkey) {
            seen.push(hotkey);
            out.push(binding.clone());
        }
    }
    out
}

fn import_replace(path: &Path, file: &KeyFile, custom: &[Binding]) -> Result<Option<String>, String> {
    let own_custom = with_editor(|e| e.custom.clone()).unwrap_or_default();
    let added = new_custom_keys(&own_custom, custom);
    if file.has_keys() {
        config::save_shortcuts(path, &file.shortcuts)?;
        config::append_custom_keys(path, &added)?;
    }
    let mut text = "Keys replaced".to_string();
    if !added.is_empty() {
        text.push_str(&format!(", {} custom keys added", added.len()));
    }
    Ok(Some(text))
}

fn import_merge(window: HWND, path: &Path, file: &KeyFile, custom: &[Binding]) -> Result<Option<String>, String> {
    if !file.has_keys() {
        return Ok(Some("No keys in the file".into()));
    }
    let Some((current, own_custom)) = with_editor(|e| (e.keys.clone(), e.custom.clone())) else {
        return Ok(None);
    };
    let added_custom = new_custom_keys(&own_custom, custom);
    let custom_keys: Vec<Hotkey> = own_custom
        .iter()
        .map(|(k, _)| *k)
        .chain(added_custom.iter().filter_map(|b| keys::parse(&b.key).ok()))
        .collect();
    let merge = plan_merge(&current, &file.shortcuts, |h| reserved(h) || custom_keys.contains(&h));
    // Imported custom keys that a function of yours has.
    let custom_moves: Vec<(String, String)> = added_custom
        .iter()
        .filter_map(|b| {
            let key = keys::parse(&b.key).ok()?.canonical();
            let (owner, _) = current.iter().find(|(_, owned)| owned.contains(&key))?;
            Some((key, owner.clone()))
        })
        .collect();

    let take = if merge.moves.is_empty() && custom_moves.is_empty() {
        true
    } else {
        let mut lines: Vec<String> = merge
            .moves
            .iter()
            .map(|m| format!("{}: {} (now {})", pretty_key(&m.key), Editor::name_of(&m.to), Editor::name_of(&m.from)))
            .collect();
        lines.extend(
            custom_moves
                .iter()
                .map(|(key, from)| format!("{}: a custom key (now {})", pretty_key(key), Editor::name_of(from))),
        );
        let shown = lines.len().min(15);
        let more = if lines.len() > shown { format!("\nand {} more", lines.len() - shown) } else { String::new() };
        ask(
            window,
            &format!(
                "{} imported keys are used by other functions of yours:\n\n{}{more}\n\nMove them? No keeps your keys for these.",
                lines.len(),
                lines[..shown].join("\n")
            ),
        )
    };

    let mut keys = current;
    for (reference, key) in &merge.add {
        keys.entry(reference.clone()).or_default().push(key.clone());
    }
    let mut moved = 0;
    if take {
        for m in &merge.moves {
            if let Some(owned) = keys.get_mut(&m.from) {
                owned.retain(|k| *k != m.key);
            }
            keys.entry(m.to.clone()).or_default().push(m.key.clone());
            moved += 1;
        }
    }
    let custom_to_add: Vec<Binding> = added_custom
        .into_iter()
        .filter(|b| {
            let key = keys::parse(&b.key).map(|h| h.canonical()).unwrap_or_default();
            let taken = custom_moves.iter().any(|(k, _)| *k == key);
            if taken && take {
                for owned in keys.values_mut() {
                    owned.retain(|k| *k != key);
                }
            }
            !taken || take
        })
        .collect();

    let shortcuts = with_editor(|e| {
        e.keys = keys;
        e.unknown.extend(merge.unknown.clone());
        e.variants.extend(e.keys.keys().filter(|r| r.contains('@')).cloned());
        e.overrides()
    })
    .ok_or("The key editor is busy; try again.")?;
    config::save_shortcuts(path, &shortcuts)?;
    config::append_custom_keys(path, &custom_to_add)?;

    let mut parts = vec![format!("{} keys added", merge.add.len() + moved)];
    if !custom_to_add.is_empty() {
        parts.push(format!("{} custom keys added", custom_to_add.len()));
    }
    let kept = if take { 0 } else { merge.moves.len() + custom_moves.len() };
    if kept > 0 {
        parts.push(format!("{kept} kept for your functions"));
    }
    if !merge.skipped.is_empty() {
        parts.push(format!("{} skipped (reserved or custom keys)", merge.skipped.len()));
    }
    Ok(Some(parts.join(", ")))
}

fn import_extras(path: &Path, file: &KeyFile) -> Result<(), String> {
    let config = config::load(path)?;
    if let Some(table) = &file.settings {
        let mut settings = config.settings;
        config::overlay_settings(&mut settings, table)?;
        config::save_settings(path, &settings)?;
    }
    if !file.announcements.is_empty() {
        let mut changes = config.announcement_changes();
        for (id, raw) in &file.announcements {
            changes.insert(id.clone(), raw.clone().into());
        }
        config::save_announcements(path, &changes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        entries.iter().map(|(r, k)| (r.to_string(), k.iter().map(|k| k.to_string()).collect())).collect()
    }

    #[test]
    fn export_files_import_again() {
        let shortcuts = map(&[("play", &["ctrl+alt+shift+f1"]), ("eject", &[])]);
        let custom = vec![Binding { key: "ctrl+alt+shift+f20".into(), action: "stop_speech".into(), ..Binding::default() }];
        let settings = config::Settings { first_warning_seconds: 90, ..config::Settings::default() };
        let mut announcements = BTreeMap::new();
        announcements.insert("deck_playing".to_string(), Change { off: true, ..Change::default() });

        let file = KeyFile::parse(&export_text(&shortcuts, &custom, Some((&settings, &announcements)))).unwrap();
        assert_eq!(file.shortcuts, shortcuts);
        assert_eq!(file.keys, custom);
        let mut imported = config::Settings::default();
        config::overlay_settings(&mut imported, file.settings.as_ref().unwrap()).unwrap();
        assert_eq!(imported, settings);
        assert_eq!(Change::from(file.announcements["deck_playing"].clone()), announcements["deck_playing"]);

        let keys_only = KeyFile::parse(&export_text(&shortcuts, &[], None)).unwrap();
        assert!(keys_only.has_keys() && !keys_only.has_extras());
    }

    #[test]
    fn a_whole_config_file_can_be_imported() {
        let text = format!(
            "{}\n[[keys]]\nkey = \"ctrl+alt+shift+f20\"\naction = \"stop_speech\"\n",
            config::first_run_config(Some("m.exe"))
        );
        let file = KeyFile::parse(&text).unwrap();
        assert_eq!(file.keys.len(), 1);
        assert!(file.has_keys());
    }

    #[test]
    fn merging_adds_moves_and_skips() {
        let current = map(&[("play", &["ctrl+alt+p"]), ("cue", &["ctrl+alt+c"])]);
        let imported = map(&[
            ("play", &["ctrl+alt+p", "ctrl+alt+shift+f1"]), // has one already
            ("eject", &["ctrl+alt+c"]),                    // cue has it
            ("sync", &["ctrl+alt+n"]),                     // reserved
            ("no_such_function", &["ctrl+alt+shift+f2"]),
        ]);
        let reserved_key = keys::parse("ctrl+alt+n").unwrap();
        let merge = plan_merge(&current, &imported, |h| h == reserved_key);
        assert_eq!(merge.add, vec![("play".to_string(), "ctrl+alt+shift+f1".to_string())]);
        assert_eq!(
            merge.moves,
            vec![Move { key: "ctrl+alt+c".into(), to: "eject".into(), from: "cue".into() }]
        );
        assert_eq!(merge.skipped, vec!["ctrl+alt+n".to_string()]);
        assert!(merge.unknown.contains_key("no_such_function"));
    }
}
