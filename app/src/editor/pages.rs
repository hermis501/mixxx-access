//! The key editor's Announcements and Settings windows. Both are modal
//! windows of the editor and save to config.toml at once, like the keys.

use super::*;
use crate::messages::{self, Change, Message};

const ID_SAVE: i32 = 1; // Enter
const ID_DONE: i32 = 2; // Escape
const ID_A_FILTER: i32 = 300;
const ID_A_CATEGORY: i32 = 301;
const ID_A_LIST: i32 = 302;
const ID_A_SPEAK: i32 = 303;
const ID_A_TEXT: i32 = 304;
const ID_A_ONE: i32 = 305;
const ID_A_RESET: i32 = 306;
const ID_A_LISTEN: i32 = 307;
const ID_A_RESET_ALL: i32 = 308;
const ID_S_DEFAULTS: i32 = 400;
const ID_S_FIELD: i32 = 410;

struct Announcements {
    path: PathBuf,
    /// The user's changes, also of messages this version doesn't know.
    changes: BTreeMap<String, Change>,
    rows: Vec<&'static Message>,
    filter: HWND,
    category: HWND,
    list: HWND,
    speak: HWND,
    text_label: HWND,
    text: HWND,
    one_label: HWND,
    one: HWND,
    done: bool,
}

struct Settings {
    path: PathBuf,
    fields: Vec<HWND>,
    done: bool,
}

thread_local! {
    static ANNOUNCEMENTS: RefCell<Option<Announcements>> = const { RefCell::new(None) };
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

fn with_announcements<R>(f: impl FnOnce(&mut Announcements) -> R) -> Option<R> {
    ANNOUNCEMENTS.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

fn with_settings<R>(f: impl FnOnce(&mut Settings) -> R) -> Option<R> {
    SETTINGS.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

/// A popup window centered on the editor.
fn dialog_window(owner: HWND, class: &str, title: &str, width: i32, height: i32) -> Option<HWND> {
    let mut owner_rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(owner, &mut owner_rect);
    }
    let x = owner_rect.left + (owner_rect.right - owner_rect.left - width) / 2;
    let y = owner_rect.top + (owner_rect.bottom - owner_rect.top - height) / 2;
    let class = wide(class);
    let title = wide(title);
    unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x.max(0),
            y.max(0),
            width,
            height,
            Some(owner),
            None,
            Some(instance()),
            None,
        )
    }
    .ok()
}

/// Runs `dialog` modally over `owner` until `done` says so.
fn run_modal(owner: HWND, dialog: HWND, first: HWND, done: impl Fn() -> bool) {
    unsafe {
        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dialog, SW_SHOW);
        let _ = SetFocus(Some(first));
    }
    let mut msg = MSG::default();
    while !done() {
        if !unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            // WM_QUIT: leave it for the editor's loop.
            unsafe {
                let _ = PostMessageW(None, WM_QUIT, msg.wParam, LPARAM(0));
            }
            break;
        }
        if unsafe { IsDialogMessageW(dialog, &msg) }.as_bool() {
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    unsafe {
        let _ = EnableWindow(owner, true);
        let _ = DestroyWindow(dialog);
    }
    bring_to_front(owner);
}

/// After saving: the editor must not take its own write for an outside
/// change, and the running Mixxx Access uses the new file.
fn saved() {
    with_editor(|e| {
        e.modified = file_time(&e.path);
        if let Some(reload) = &e.host.reload {
            reload();
        }
    });
}

// --- Announcements -----------------------------------------------------------

pub fn announcements() {
    let Some((window, path)) = with_editor(|e| (e.ui.window, e.path.clone())) else { return };
    let changes = match config::load(&path) {
        Ok(config) => config.announcement_changes(),
        Err(e) => {
            message(window, &format!("The settings file has an error:\n\n{e}"), MB_OK | MB_ICONERROR);
            return;
        }
    };
    register_class("MixxxAccessAnnouncements", announcements_proc);
    let (width, height) = (820, 610);
    let Some(dialog) = dialog_window(window, "MixxxAccessAnnouncements", "Announcements", width, height) else {
        return;
    };

    label(dialog, "&Filter:", (12, 14, 60, 20));
    let filter = child(dialog, "EDIT", "", WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE.0, ID_A_FILTER, (75, 11, 300, 23));
    label(dialog, "&Category:", (395, 14, 70, 20));
    let category = child(dialog, "COMBOBOX", "", WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST, 0, ID_A_CATEGORY, (470, 11, 320, 400));
    for name in std::iter::once("All categories").chain(messages::categories()) {
        let text = wide(name);
        send(category, CB_ADDSTRING, 0, text.as_ptr() as isize);
    }
    send(category, CB_SETCURSEL, 0, 0);
    label(dialog, "&Messages:", (12, 46, 200, 20));
    let list = child(
        dialog,
        "SysListView32",
        "",
        WS_TABSTOP.0 | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS,
        WS_EX_CLIENTEDGE.0,
        ID_A_LIST,
        (12, 66, 780, 300),
    );
    send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_FULLROWSELECT, LVS_EX_FULLROWSELECT as isize);
    for (index, (name, width)) in [("Message", 300), ("Text", 300), ("Category", 120), ("ID", 150)].iter().enumerate() {
        let mut text = wide(name);
        let column = LvColumn {
            mask: LVCF_TEXT | LVCF_WIDTH,
            fmt: 0,
            cx: *width,
            text: text.as_mut_ptr(),
            text_max: 0,
            sub_item: 0,
            image: 0,
            order: 0,
            cx_min: 0,
            cx_default: 0,
            cx_ideal: 0,
        };
        send(list, LVM_INSERTCOLUMNW, index, &column as *const _ as isize);
    }
    let speak = button(dialog, "S&peak this message", ID_A_SPEAK, BS_AUTOCHECKBOX, (12, 376, 300, 22));
    let text_label = label(dialog, "&Text:", (12, 406, 780, 20));
    let text = child(dialog, "EDIT", "", WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE.0, ID_A_TEXT, (12, 428, 780, 23));
    let one_label = label(dialog, "Text when the number is &1:", (12, 460, 780, 20));
    let one = child(dialog, "EDIT", "", WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE.0, ID_A_ONE, (12, 482, 780, 23));
    let y = 525;
    button(dialog, "&Save text", ID_SAVE, BS_DEFPUSHBUTTON | WS_GROUP.0, (12, y, 120, 28));
    button(dialog, "&Listen", ID_A_LISTEN, 0, (142, y, 120, 28));
    button(dialog, "&Reset to default", ID_A_RESET, 0, (272, y, 140, 28));
    button(dialog, "Reset &all announcements...", ID_A_RESET_ALL, 0, (422, y, 200, 28));
    button(dialog, "Close", ID_DONE, 0, (672, y, 120, 28));

    ANNOUNCEMENTS.with(|cell| {
        *cell.borrow_mut() = Some(Announcements {
            path,
            changes,
            rows: Vec::new(),
            filter,
            category,
            list,
            speak,
            text_label,
            text,
            one_label,
            one,
            done: false,
        })
    });
    with_announcements(|a| a.fill_list(None));
    run_modal(window, dialog, list, || with_announcements(|a| a.done).unwrap_or(true));
    ANNOUNCEMENTS.with(|cell| cell.borrow_mut().take());
}

impl Announcements {
    fn change(&self, id: &str) -> Option<&Change> {
        self.changes.get(id)
    }

    fn is_off(&self, id: &str) -> bool {
        self.change(id).is_some_and(|c| c.off)
    }

    fn row_text(&self, message: &Message) -> String {
        let (text, _) = messages::current(message, self.change(&message.id));
        if self.is_off(&message.id) { format!("Off: {text}") } else { text }
    }

    fn matching(&self) -> Vec<&'static Message> {
        let words: Vec<String> = text_of(self.filter).to_lowercase().split_whitespace().map(String::from).collect();
        let index = send(self.category, CB_GETCURSEL, 0, 0);
        let category = if index > 0 { messages::categories().get(index as usize - 1).copied() } else { None };
        messages::all()
            .iter()
            .filter(|m| category.is_none_or(|c| c == m.category))
            .filter(|m| {
                let haystack = format!("{} {} {} {}", m.name, self.row_text(m), m.category, m.id).to_lowercase();
                words.iter().all(|w| haystack.contains(w.as_str()))
            })
            .collect()
    }

    fn fill_list(&mut self, select: Option<&str>) {
        let keep = select.map(String::from).or_else(|| self.selected().map(|m| m.id.clone()));
        self.rows = self.matching();
        send(self.list, WM_SETREDRAW, 0, 0);
        send(self.list, LVM_DELETEALLITEMS, 0, 0);
        for (index, message) in self.rows.iter().enumerate() {
            let texts = [message.name.clone(), self.row_text(message), message.category.clone(), message.id.clone()];
            for (column, text) in texts.iter().enumerate() {
                let mut text = wide(text);
                let mut item = LvItem::new(LVIF_TEXT, index as i32, column as i32);
                item.text = text.as_mut_ptr();
                if column == 0 {
                    send(self.list, LVM_INSERTITEMW, 0, &item as *const _ as isize);
                } else {
                    send(self.list, LVM_SETITEMTEXTW, index, &item as *const _ as isize);
                }
            }
        }
        send(self.list, WM_SETREDRAW, 1, 0);
        let index = keep.and_then(|k| self.rows.iter().position(|m| m.id == k)).unwrap_or(0);
        if !self.rows.is_empty() {
            let mut item = LvItem::new(LVIF_STATE, index as i32, 0);
            item.state = LVIS_SELECTED | LVIS_FOCUSED;
            item.state_mask = LVIS_SELECTED | LVIS_FOCUSED;
            send(self.list, LVM_SETITEMSTATE, index, &item as *const _ as isize);
            send(self.list, LVM_ENSUREVISIBLE, index, 0);
        }
        self.show_selected();
    }

    /// Updates the selected row's Text column.
    fn refresh_row(&self) {
        let index = send(self.list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED);
        let Some(message) = usize::try_from(index).ok().and_then(|i| self.rows.get(i)) else { return };
        let mut text = wide(&self.row_text(message));
        let mut item = LvItem::new(LVIF_TEXT, index as i32, 1);
        item.text = text.as_mut_ptr();
        send(self.list, LVM_SETITEMTEXTW, index as usize, &item as *const _ as isize);
    }

    fn selected(&self) -> Option<&'static Message> {
        let index = send(self.list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED);
        usize::try_from(index).ok().and_then(|i| self.rows.get(i)).copied()
    }

    /// Puts the selected message into the fields below the list.
    fn show_selected(&self) {
        let Some(message) = self.selected() else {
            set_text(self.text, "");
            set_text(self.one, "");
            return;
        };
        let (text, one) = messages::current(message, self.change(&message.id));
        send(self.speak, BM_SETCHECK, usize::from(!self.is_off(&message.id)), 0);
        let fill_ins = messages::placeholders(&message.text);
        let label = if fill_ins.is_empty() {
            "&Text:".to_string()
        } else {
            let names: Vec<String> = fill_ins.iter().map(|n| format!("{{{n}}}")).collect();
            format!("&Text (fill-ins: {}):", names.join(", "))
        };
        set_text(self.text_label, &label);
        set_text(self.text, &text);
        set_text(self.one, one.as_deref().unwrap_or(""));
        unsafe {
            let _ = EnableWindow(self.one, message.one.is_some());
            let _ = EnableWindow(self.one_label, message.one.is_some());
        }
    }

    fn set_change(&mut self, id: &str, change: Change) -> Result<(), String> {
        if change.is_empty() {
            self.changes.remove(id);
        } else {
            self.changes.insert(id.to_string(), change);
        }
        config::save_announcements(&self.path, &self.changes)
    }
}

fn after_save(result: Result<(), String>, dialog: HWND, spoken: Option<String>) {
    match result {
        Ok(()) => {
            saved();
            if let Some(text) = spoken {
                speak(text);
            }
        }
        Err(e) => {
            message(dialog, &e, MB_OK | MB_ICONERROR);
        }
    }
}

fn toggle_speak(dialog: HWND) {
    let result = with_announcements(|a| {
        let message = a.selected()?;
        let on = send(a.speak, BM_GETCHECK, 0, 0) == 1;
        let mut change = a.change(&message.id).cloned().unwrap_or_default();
        change.off = !on;
        let result = a.set_change(&message.id, change);
        a.refresh_row();
        Some(result)
    })
    .flatten();
    if let Some(result) = result {
        // The check box says its new state itself.
        after_save(result, dialog, None);
    }
}

/// Fill-ins a text uses that its message doesn't have.
fn unknown_fill_ins(message: &Message, text: &str) -> Vec<String> {
    let known = messages::placeholders(&message.text);
    messages::placeholders(text).into_iter().filter(|p| !known.contains(p)).collect()
}

fn save_text(dialog: HWND) {
    let Some(Some((message, text, one))) = with_announcements(|a| {
        a.selected().map(|m| (m, text_of(a.text).trim().to_string(), text_of(a.one).trim().to_string()))
    }) else {
        return;
    };
    if text.is_empty() {
        message_box(dialog, "Type a text. To keep the message quiet, uncheck Speak this message.");
        return;
    }
    let mut unknown = unknown_fill_ins(message, &text);
    unknown.extend(unknown_fill_ins(message, &one));
    if !unknown.is_empty() {
        let known: Vec<String> = messages::placeholders(&message.text).iter().map(|n| format!("{{{n}}}")).collect();
        let known = if known.is_empty() { "none".to_string() } else { known.join(", ") };
        let unknown: Vec<String> = unknown.iter().map(|n| format!("{{{n}}}")).collect();
        message_box(
            dialog,
            &format!("This message has no {}. It can use: {known}.", unknown.join(", ")),
        );
        return;
    }
    let result = with_announcements(|a| {
        let mut change = a.change(&message.id).cloned().unwrap_or_default();
        change.text = (text != message.text).then(|| text.clone());
        change.one = match &message.one {
            Some(default) if !one.is_empty() && one != *default => Some(one.clone()),
            _ => None,
        };
        let unchanged = a.change(&message.id).cloned().unwrap_or_default() == change;
        let result = a.set_change(&message.id, change);
        a.refresh_row();
        (result, unchanged)
    });
    if let Some((result, unchanged)) = result {
        after_save(result, dialog, Some(if unchanged { "No change".into() } else { "Saved".into() }));
    }
}

fn message_box(owner: HWND, text: &str) {
    message(owner, text, MB_OK | MB_ICONINFORMATION);
}

fn reset_message(dialog: HWND) {
    let result = with_announcements(|a| {
        let message = a.selected()?;
        let result = a.set_change(&message.id, Change::default());
        a.refresh_row();
        a.show_selected();
        Some((result, message.text.clone()))
    })
    .flatten();
    if let Some((result, text)) = result {
        after_save(result, dialog, Some(format!("Default text: {}", sample(&text))));
    }
}

fn reset_all_announcements(dialog: HWND) {
    if !ask(dialog, "Use the default text for every message again, and speak them all?") {
        return;
    }
    let result = with_announcements(|a| {
        // Keep only changes of messages this version doesn't know.
        a.changes.retain(|id, _| messages::by_id(id).is_none());
        let result = config::save_announcements(&a.path, &a.changes);
        a.fill_list(None);
        result
    });
    if let Some(result) = result {
        after_save(result, dialog, Some("All announcements are back to the defaults.".into()));
    }
}

/// Speaks the text in the Text field as it would sound, with sample values.
fn listen() {
    let Some(Some((message, text, one))) =
        with_announcements(|a| a.selected().map(|m| (m, text_of(a.text), text_of(a.one))))
    else {
        return;
    };
    let mut spoken = sample(&text);
    if message.one.is_some() && !one.trim().is_empty() {
        spoken = format!("{spoken}. {}", sample(&one).replace("{n}", "1"));
    }
    speak(spoken);
}

/// The text with example values in its fill-ins.
fn sample(text: &str) -> String {
    let names = messages::placeholders(text);
    let args: Vec<(&str, String)> = names
        .iter()
        .map(|name| {
            let value = match name.as_str() {
                "deck" | "decks" => "2",
                "time" | "remaining" | "elapsed" => "1:23",
                "total" => "3:45",
                "n" | "count" | "row" => "3",
                "rows" => "120",
                "bpm" => "128 BPM",
                "key" => "A minor",
                "size" => "4 beats",
                "track" => "Song title. Artist",
                "title" => "Song title",
                "artist" => "Artist",
                "ms" => "12",
                "unit" => "1",
                "slot" => "2",
                "effect" => "Echo",
                "effects" => "Echo on, Reverb off",
                "marker" => "intro start",
                "label" => "Volume",
                "value" => "75%",
                "name" => "Key lock",
                "message" => "playing",
                "functions" => "Play, Cue",
                "mixxx" => "Mixxx 2.6.0",
                "qt" => "Qt 6.8.0",
                "needed" => "6.5",
                "major" => "6",
                "tempo" => "same tempo",
                "beats" => "Beats aligned",
                "moved" => "total plus 10 milliseconds",
                _ => "",
            };
            let value = if value.is_empty() { name.clone() } else { value.to_string() };
            (name.as_str(), value)
        })
        .collect();
    messages::render(text, &args)
}

unsafe extern "system" fn announcements_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match (id, code) {
                (ID_A_FILTER, EN_CHANGE) | (ID_A_CATEGORY, CBN_SELCHANGE) => {
                    with_announcements(|a| a.fill_list(None));
                }
                (ID_A_SPEAK, BN_CLICKED) => toggle_speak(hwnd),
                (ID_SAVE, _) => save_text(hwnd),
                (ID_A_LISTEN, BN_CLICKED) => listen(),
                (ID_A_RESET, BN_CLICKED) => reset_message(hwnd),
                (ID_A_RESET_ALL, BN_CLICKED) => reset_all_announcements(hwnd),
                (ID_DONE, _) => {
                    with_announcements(|a| a.done = true);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_NOTIFY => {
            let header = unsafe { &*(lparam.0 as *const NmHdr) };
            if header.id_from == ID_A_LIST as usize && header.code == LVN_ITEMCHANGED {
                let change = unsafe { &*(lparam.0 as *const NmListView) };
                if change.new_state & LVIS_SELECTED != 0 && change.old_state & LVIS_SELECTED == 0 {
                    with_announcements(|a| a.show_selected());
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_announcements(|a| a.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// --- Settings ------------------------------------------------------------------

pub fn settings() {
    let Some((window, path)) = with_editor(|e| (e.ui.window, e.path.clone())) else { return };
    let current = match config::load(&path) {
        Ok(config) => config.settings,
        Err(e) => {
            message(window, &format!("The settings file has an error:\n\n{e}"), MB_OK | MB_ICONERROR);
            return;
        }
    };
    register_class("MixxxAccessSettings", settings_proc);
    let rows = config::SETTINGS.len() as i32;
    let (width, height) = (640, 120 + rows * 34);
    let Some(dialog) = dialog_window(window, "MixxxAccessSettings", "Settings", width, height) else {
        return;
    };
    let mut fields = Vec::new();
    for (index, info) in config::SETTINGS.iter().enumerate() {
        let y = 14 + index as i32 * 34;
        label(dialog, info.label, (12, y + 3, 500, 20));
        let value = crate::format::number((info.get)(&current));
        fields.push(child(
            dialog,
            "EDIT",
            &value,
            WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL,
            WS_EX_CLIENTEDGE.0,
            ID_S_FIELD + index as i32,
            (520, y, 90, 23),
        ));
    }
    let y = 24 + rows * 34;
    button(dialog, "OK", ID_SAVE, BS_DEFPUSHBUTTON | WS_GROUP.0, (12, y, 95, 28));
    button(dialog, "Cancel", ID_DONE, 0, (117, y, 95, 28));
    button(dialog, "&Defaults", ID_S_DEFAULTS, 0, (222, y, 95, 28));
    let first = fields[0];
    SETTINGS.with(|cell| *cell.borrow_mut() = Some(Settings { path, fields, done: false }));
    run_modal(window, dialog, first, || with_settings(|s| s.done).unwrap_or(true));
    SETTINGS.with(|cell| cell.borrow_mut().take());
}

/// Reads the fields; Err names the first wrong one.
fn read_settings(fields: &[HWND]) -> Result<config::Settings, String> {
    let mut settings = config::Settings::default();
    for (info, field) in config::SETTINGS.iter().zip(fields) {
        let name = info.label.replace('&', "");
        let text = text_of(*field).trim().replace(',', ".");
        let value: f64 = text.parse().map_err(|_| format!("{name}: type a number."))?;
        if !(info.min..=info.max).contains(&value) {
            return Err(format!(
                "{name}: choose a number from {} to {}.",
                crate::format::number(info.min),
                crate::format::number(info.max)
            ));
        }
        (info.set)(&mut settings, value);
    }
    Ok(settings)
}

fn save_settings(dialog: HWND) {
    let Some((path, fields)) = with_settings(|s| (s.path.clone(), s.fields.clone())) else { return };
    let settings = match read_settings(&fields) {
        Ok(settings) => settings,
        Err(e) => {
            message_box(dialog, &e);
            return;
        }
    };
    match config::save_settings(&path, &settings) {
        Ok(()) => {
            saved();
            with_settings(|s| s.done = true);
            speak_later("Settings saved".into());
        }
        Err(e) => {
            message(dialog, &e, MB_OK | MB_ICONERROR);
        }
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            match id {
                ID_SAVE => save_settings(hwnd),
                ID_DONE => {
                    with_settings(|s| s.done = true);
                }
                ID_S_DEFAULTS => {
                    let defaults = config::Settings::default();
                    with_settings(|s| {
                        for (info, field) in config::SETTINGS.iter().zip(&s.fields) {
                            set_text(*field, &crate::format::number((info.get)(&defaults)));
                        }
                    });
                    speak("Default values filled in. OK saves them.".into());
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_settings(|s| s.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fill_in_has_a_sample() {
        for message in messages::all() {
            for name in messages::placeholders(&message.text) {
                assert_ne!(sample(&format!("{{{name}}}")), name, "no sample value for {{{name}}} ({})", message.id);
            }
        }
    }
}
