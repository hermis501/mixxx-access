//! The key editor: every function in a filterable list, like REAPER's action
//! list, with the keys of the selected one below it. Shortcuts are added by
//! pressing them (or with check boxes and a key list), removed, reset, and
//! functions can be run from here. Every change is saved to config.toml at
//! once, as overrides of the default keys. Its Announcements and Settings
//! windows (pages.rs) change the spoken texts and the few settings;
//! transfer.rs exports and imports keys.
//!
//! Plain Win32 controls, so screen readers know them without help.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::{ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, GetKeyState, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HMENU, IDC_ARROW, IDYES,
    IsDialogMessageW, IsIconic, IsWindow, LoadCursorW, MB_DEFBUTTON2, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MESSAGEBOX_STYLE, MSG, MessageBoxW,
    MoveWindow, PostMessageW, PostQuitMessage, RegisterClassW, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
    SendMessageW, SetForegroundWindow, SetWindowTextW, ShowWindow, TranslateMessage,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_KEYDOWN, WM_NOTIFY, WM_QUIT, WM_SETFONT, WM_SETREDRAW, WM_SIZE, WM_SYSCHAR, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE,
    WS_EX_DLGMODALFRAME, WS_GROUP, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::actions::Bound;
use crate::catalog::{self, Function};
use crate::config;
use crate::keylist::pretty_key;
use crate::keymap;
use crate::keys::{self, Hotkey};
use crate::speech::Speech;

mod pages;
mod transfer;

/// Runs a function reference ("play", "play@deck2").
pub type RunFunction = Box<dyn Fn(&str) + Send + Sync>;

/// What the editor can do besides editing config.toml.
pub struct Host {
    pub speech: Speech,
    /// Runs a function ("play", "play@deck2") in Mixxx. None when the editor
    /// runs on its own, without Mixxx.
    pub run: Option<RunFunction>,
    /// Switches the running Mixxx Access to the saved keys.
    pub reload: Option<Box<dyn Fn() + Send + Sync>>,
}

/// The open editor window (0 = none, -1 = opening).
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Opens the editor on its own thread, or brings the open one to the front.
pub fn open(host: Arc<Host>) {
    match WINDOW.compare_exchange(0, -1, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => {
            std::thread::Builder::new()
                .name("key-editor".into())
                .spawn(move || run_window(host))
                .expect("spawn key editor");
        }
        Err(-1) => {}
        Err(hwnd) => bring_to_front(HWND(hwnd as *mut c_void)),
    }
}

/// Runs the editor on this thread until it is closed.
pub fn run(host: Arc<Host>) {
    if WINDOW.compare_exchange(0, -1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        run_window(host);
    }
}

// Control ids. Add and Close use IDOK and IDCANCEL, so Enter adds a
// shortcut and Escape closes, as in a dialog.
const ID_ADD: i32 = 1;
const ID_CLOSE: i32 = 2;
const ID_FILTER: i32 = 100;
const ID_CATEGORY: i32 = 101;
const ID_LIST: i32 = 102;
const ID_KEYS: i32 = 103;
const ID_DELETE: i32 = 104;
const ID_RESET: i32 = 105;
const ID_RUN: i32 = 106;
const ID_RESET_ALL: i32 = 107;
const ID_OPEN_FILE: i32 = 108;
const ID_ANNOUNCEMENTS: i32 = 109;
const ID_SETTINGS: i32 = 110;
const ID_IMPORT: i32 = 111;
const ID_EXPORT: i32 = 112;

// Add shortcut dialog.
const ID_OK: i32 = 1;
const ID_CANCEL: i32 = 2;
const ID_CAPTURE: i32 = 200;
const ID_CTRL: i32 = 201;
const ID_ALT: i32 = 202;
const ID_SHIFT: i32 = 203;
const ID_WIN: i32 = 204;
const ID_KEY: i32 = 205;
const ID_DECK: i32 = 206;

// Window styles and messages of the standard controls.
const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_READONLY: u32 = 0x0800;
const CBS_DROPDOWNLIST: u32 = 0x0003;
const LBS_NOTIFY: u32 = 0x0001;
const LBS_NOINTEGRALHEIGHT: u32 = 0x0100;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const LVS_REPORT: u32 = 0x0001;
const LVS_SINGLESEL: u32 = 0x0004;
const LVS_SHOWSELALWAYS: u32 = 0x0008;
const LVS_EX_FULLROWSELECT: usize = 0x0020;

const EN_CHANGE: u32 = 0x0300;
const CBN_SELCHANGE: u32 = 1;
const BN_CLICKED: u32 = 0;
const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_SETCURSEL: u32 = 0x014E;
const LB_ADDSTRING: u32 = 0x0180;
const LB_RESETCONTENT: u32 = 0x0184;
const LB_SETCURSEL: u32 = 0x0186;
const LB_GETCURSEL: u32 = 0x0188;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const LVM_DELETEALLITEMS: u32 = 0x1009;
const LVM_GETNEXTITEM: u32 = 0x100C;
const LVM_ENSUREVISIBLE: u32 = 0x1013;
const LVM_SETITEMSTATE: u32 = 0x102B;
const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1036;
const LVM_INSERTITEMW: u32 = 0x104D;
const LVM_INSERTCOLUMNW: u32 = 0x1061;
const LVM_SETITEMTEXTW: u32 = 0x1074;
const LVN_ITEMCHANGED: u32 = -101i32 as u32;
const NM_DBLCLK: u32 = -3i32 as u32;
const LVIF_TEXT: u32 = 0x0001;
const LVIF_STATE: u32 = 0x0008;
const LVIS_FOCUSED: u32 = 0x0001;
const LVIS_SELECTED: u32 = 0x0002;
const LVNI_SELECTED: isize = 0x0002;
const LVCF_WIDTH: u32 = 0x0002;
const LVCF_TEXT: u32 = 0x0004;

const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const VK_DOWN: u32 = 0x28;
const VK_DELETE: u32 = 0x2E;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;

#[repr(C)]
struct LvItem {
    mask: u32,
    item: i32,
    sub_item: i32,
    state: u32,
    state_mask: u32,
    text: *mut u16,
    text_max: i32,
    image: i32,
    param: isize,
    indent: i32,
    group_id: i32,
    columns: u32,
    pu_columns: *mut u32,
    col_fmt: *mut i32,
    group: i32,
}

impl LvItem {
    fn new(mask: u32, item: i32, sub_item: i32) -> LvItem {
        LvItem {
            mask,
            item,
            sub_item,
            state: 0,
            state_mask: 0,
            text: std::ptr::null_mut(),
            text_max: 0,
            image: 0,
            param: 0,
            indent: 0,
            group_id: 0,
            columns: 0,
            pu_columns: std::ptr::null_mut(),
            col_fmt: std::ptr::null_mut(),
            group: 0,
        }
    }
}

#[repr(C)]
struct LvColumn {
    mask: u32,
    fmt: i32,
    cx: i32,
    text: *mut u16,
    text_max: i32,
    sub_item: i32,
    image: i32,
    order: i32,
    cx_min: i32,
    cx_default: i32,
    cx_ideal: i32,
}

#[repr(C)]
struct NmHdr {
    hwnd_from: HWND,
    id_from: usize,
    code: u32,
}

#[repr(C)]
struct NmListView {
    hdr: NmHdr,
    item: i32,
    sub_item: i32,
    new_state: u32,
    old_state: u32,
    changed: u32,
    point: [i32; 2],
    param: isize,
}

/// Keys Windows or the screen reader need. NVDA starts with Ctrl+Alt+N and
/// navigates tables (the Mixxx library) with Ctrl+Alt+arrows.
const RESERVED: &[&str] = &[
    "ctrl+alt+n",
    "ctrl+alt+up",
    "ctrl+alt+down",
    "ctrl+alt+left",
    "ctrl+alt+right",
    "ctrl+alt+delete",
    "ctrl+escape",
    "ctrl+shift+escape",
    "alt+tab",
    "alt+shift+tab",
    "alt+escape",
    "alt+f4",
    "alt+space",
    "win+l",
    "win+d",
    "win+r",
    "win+e",
    "win+tab",
    "win+b",
    "win+m",
];

fn reserved(hotkey: Hotkey) -> bool {
    RESERVED.iter().any(|k| keys::parse(k).is_ok_and(|r| r == hotkey))
}

/// Who uses a key at the moment.
enum Owner {
    Free,
    Reserved,
    /// A [[keys]] entry in config.toml (or one switched off there).
    Custom(String),
    Function(String),
}

struct Row {
    reference: String,
    function: &'static Function,
    deck: Option<u8>,
}

impl Row {
    fn name(&self) -> String {
        catalog::display_name(self.function, self.deck)
    }
}

struct Controls {
    window: HWND,
    filter: HWND,
    category: HWND,
    list: HWND,
    keys: HWND,
    buttons: Vec<HWND>,
    labels: Vec<HWND>,
}

struct Editor {
    host: Arc<Host>,
    path: PathBuf,
    modified: Option<SystemTime>,
    /// The keys every function reference has now (references without keys
    /// may be missing).
    keys: BTreeMap<String, Vec<String>>,
    /// [shortcuts] entries the catalog doesn't know, kept as they are.
    unknown: BTreeMap<String, Vec<String>>,
    /// Keys of [[keys]] entries, with what they do.
    custom: Vec<(Hotkey, String)>,
    /// Deck variants shown in the list (those with keys, and those changed
    /// in this session, so a row doesn't vanish when its last key goes).
    variants: BTreeSet<String>,
    rows: Vec<Row>,
    ui: Controls,
    last_focus: HWND,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

/// Runs `f` on the editor's state, unless it is in use further up the
/// stack (a control notifying while the editor changes it).
fn with_editor<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn send(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

fn text_of(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) } as usize;
    let mut buf = vec![0u16; len + 1];
    let got = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..got])
}

fn set_text(hwnd: HWND, text: &str) {
    let text = wide(text);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(text.as_ptr()));
    }
}

fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.map(|m| HINSTANCE(m.0)).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn child(parent: HWND, class: &str, text: &str, style: u32, ex: u32, id: i32, rect: (i32, i32, i32, i32)) -> HWND {
    let class = wide(class);
    let text = wide(text);
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            PCWSTR(class.as_ptr()),
            PCWSTR(text.as_ptr()),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            Some(parent),
            Some(HMENU(id as isize as *mut c_void)),
            Some(instance()),
            None,
        )
    }
    .unwrap_or_default();
    let font = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
    send(hwnd, WM_SETFONT, font.0 as usize, 1);
    hwnd
}

fn label(parent: HWND, text: &str, rect: (i32, i32, i32, i32)) -> HWND {
    child(parent, "STATIC", text, 0, 0, -1, rect)
}

fn button(parent: HWND, text: &str, id: i32, style: u32, rect: (i32, i32, i32, i32)) -> HWND {
    child(parent, "BUTTON", text, WS_TABSTOP.0 | style, 0, id, rect)
}

fn message(owner: HWND, text: &str, style: MESSAGEBOX_STYLE) -> bool {
    let text = wide(text);
    let title = wide("Mixxx Access key editor");
    unsafe { MessageBoxW(Some(owner), PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) == IDYES }
}

fn ask(owner: HWND, text: &str) -> bool {
    message(owner, text, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2)
}

/// "Ctrl+Alt+P" as speech: "Ctrl Alt P".
fn spoken(key: &str) -> String {
    pretty_key(key).replace('+', " ")
}

fn register_class(name: &str, proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT) {
    let class = wide(name);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        // COLOR_BTNFACE + 1, the dialog background.
        hbrBackground: HBRUSH(16 as *mut c_void),
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    // Registering twice (editor opened again) fails harmlessly.
    unsafe {
        RegisterClassW(&wc);
    }
}

/// Gets a window in front even when another process is (Mixxx, after a
/// hotkey; the Start menu, after the shortcut).
pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd).as_bool() {
            return;
        }
        let foreground = GetForegroundWindow();
        let theirs = GetWindowThreadProcessId(foreground, None);
        let ours = GetCurrentThreadId();
        let attached = theirs != 0 && theirs != ours && AttachThreadInput(ours, theirs, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(ours, theirs, false);
        }
    }
}

fn file_time(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

type KeyState = (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>, Vec<(Hotkey, String)>);

/// The keys as config.toml makes them: (keys per function, unknown
/// [shortcuts] entries, custom keys).
fn read_keys(config: &config::Config) -> Result<KeyState, String> {
    let (assignments, _) = keymap::build(&config.shortcuts, &config.keys)?;
    let keys = keymap::keys_by_function(&assignments);
    let unknown = config
        .shortcuts
        .iter()
        .filter(|(reference, _)| catalog::resolve(reference).is_none())
        .map(|(r, k)| (r.clone(), k.clone()))
        .collect();
    let mut custom = Vec::new();
    for binding in &config.keys {
        let hotkey = keys::parse(&binding.key)?;
        let what = if binding.action == "none" {
            "switched off".to_string()
        } else {
            Bound::custom(binding)?.name
        };
        custom.push((hotkey, what));
    }
    Ok((keys, unknown, custom))
}

fn run_window(host: Arc<Host>) {
    let loaded = config::load_or_create().and_then(|l| read_keys(&l.config).map(|k| (l.path, k)));
    let (path, (keys, unknown, custom)) = match loaded {
        Ok(loaded) => loaded,
        Err(e) => {
            // The file can't be read: open it so the error can be fixed.
            message(
                HWND::default(),
                &format!("The settings file has an error, so the key editor can't open.\n\n{e}\n\nIt opens in Notepad now."),
                MB_OK | MB_ICONERROR,
            );
            crate::applog::line(format!("key editor: {e}"));
            let _ = std::process::Command::new("notepad.exe").arg(config::config_path()).spawn();
            WINDOW.store(0, Ordering::SeqCst);
            return;
        }
    };

    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }
    register_class("MixxxAccessKeyEditor", editor_proc);
    register_class("MixxxAccessAddShortcut", capture_proc);

    let class = wide("MixxxAccessKeyEditor");
    let title = wide("Mixxx Access key editor");
    let Ok(window) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            640,
            None,
            None,
            Some(instance()),
            None,
        )
    }) else {
        WINDOW.store(0, Ordering::SeqCst);
        return;
    };

    let ui = create_controls(window);
    if host.run.is_none() {
        // On its own there is no Mixxx to run functions in.
        unsafe {
            let _ = EnableWindow(ui.buttons[3], false);
        }
    }
    let variants = keys.keys().filter(|r| r.contains('@')).cloned().collect();
    let first_focus = ui.filter;
    EDITOR.with(|cell| {
        *cell.borrow_mut() = Some(Editor {
            host,
            modified: file_time(&path),
            path,
            keys,
            unknown,
            custom,
            variants,
            rows: Vec::new(),
            ui,
            last_focus: first_focus,
        })
    });
    with_editor(|e| {
        e.layout();
        e.fill_list(None);
    });
    WINDOW.store(window.0 as isize, Ordering::SeqCst);
    crate::applog::line("key editor open");
    unsafe {
        // The first ShowWindow of a process uses the show state it was
        // started with (hidden, minimized), not ours: show twice.
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = ShowWindow(window, SW_SHOWNORMAL);
    }
    bring_to_front(window);
    unsafe {
        let _ = SetFocus(Some(first_focus));
    }

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_KEYDOWN && main_window_key(&msg) {
            continue;
        }
        if unsafe { IsDialogMessageW(window, &msg) }.as_bool() {
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    EDITOR.with(|cell| cell.borrow_mut().take());
    WINDOW.store(0, Ordering::SeqCst);
    crate::applog::line("key editor closed");
}

/// Keys the controls don't handle themselves: Delete removes a shortcut,
/// Down arrow in the filter moves to the list.
fn main_window_key(msg: &MSG) -> bool {
    let vk = msg.wParam.0 as u32;
    let Some((filter, list, keys)) = with_editor(|e| (e.ui.filter, e.ui.list, e.ui.keys)) else {
        return false;
    };
    if vk == VK_DELETE && (msg.hwnd == list || msg.hwnd == keys) {
        delete_shortcut();
        return true;
    }
    if vk == VK_DOWN && msg.hwnd == filter {
        unsafe {
            let _ = SetFocus(Some(list));
        }
        return true;
    }
    false
}

fn create_controls(window: HWND) -> Controls {
    let mut labels = Vec::new();
    labels.push(label(window, "&Filter:", (0, 0, 0, 0)));
    let filter = child(window, "EDIT", "", WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE.0, ID_FILTER, (0, 0, 0, 0));
    labels.push(label(window, "&Category:", (0, 0, 0, 0)));
    let category = child(window, "COMBOBOX", "", WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST, 0, ID_CATEGORY, (0, 0, 0, 0));
    for name in std::iter::once("All categories").chain(catalog::categories()) {
        let text = wide(name);
        send(category, CB_ADDSTRING, 0, text.as_ptr() as isize);
    }
    send(category, CB_SETCURSEL, 0, 0);
    labels.push(label(window, "F&unctions:", (0, 0, 0, 0)));
    let list = child(
        window,
        "SysListView32",
        "",
        WS_TABSTOP.0 | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS,
        WS_EX_CLIENTEDGE.0,
        ID_LIST,
        (0, 0, 0, 0),
    );
    send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_FULLROWSELECT, LVS_EX_FULLROWSELECT as isize);
    for (index, (name, width)) in [("Function", 380), ("Shortcuts", 230), ("Category", 160), ("ID", 150)].iter().enumerate() {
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
    labels.push(label(window, "&Shortcuts of the selected function:", (0, 0, 0, 0)));
    let keys = child(
        window,
        "LISTBOX",
        "",
        WS_TABSTOP.0 | WS_VSCROLL.0 | WS_BORDER.0 | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT,
        WS_EX_CLIENTEDGE.0,
        ID_KEYS,
        (0, 0, 0, 0),
    );
    let buttons = vec![
        button(window, "&Add shortcut...", ID_ADD, BS_DEFPUSHBUTTON | WS_GROUP.0, (0, 0, 0, 0)),
        button(window, "&Delete shortcut", ID_DELETE, 0, (0, 0, 0, 0)),
        button(window, "Reset to defaul&t", ID_RESET, 0, (0, 0, 0, 0)),
        button(window, "&Run", ID_RUN, 0, (0, 0, 0, 0)),
        button(window, "Reset a&ll shortcuts...", ID_RESET_ALL, 0, (0, 0, 0, 0)),
        button(window, "Announce&ments...", ID_ANNOUNCEMENTS, 0, (0, 0, 0, 0)),
        button(window, "Setti&ngs...", ID_SETTINGS, 0, (0, 0, 0, 0)),
        button(window, "&Import keys...", ID_IMPORT, 0, (0, 0, 0, 0)),
        button(window, "E&xport keys...", ID_EXPORT, 0, (0, 0, 0, 0)),
        button(window, "&Open settings file", ID_OPEN_FILE, 0, (0, 0, 0, 0)),
        button(window, "Close", ID_CLOSE, 0, (0, 0, 0, 0)),
    ];
    Controls { window, filter, category, list, keys, buttons, labels }
}

impl Editor {
    fn layout(&self) {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.ui.window, &mut rect);
        }
        let (w, h) = (rect.right, rect.bottom);
        let place = |hwnd: HWND, x: i32, y: i32, cx: i32, cy: i32| unsafe {
            let _ = MoveWindow(hwnd, x, y, cx.max(0), cy.max(0), true);
        };
        let l = &self.ui.labels;
        place(l[0], 10, 13, 60, 20);
        place(self.ui.filter, 75, 10, 320, 23);
        place(l[1], 415, 13, 70, 20);
        place(self.ui.category, 490, 10, 260, 400);
        place(l[2], 10, 44, 200, 20);
        let bottom = 150;
        place(self.ui.list, 10, 64, w - 20, h - 64 - bottom);
        place(l[3], 10, h - bottom + 10, 300, 20);
        place(self.ui.keys, 10, h - bottom + 30, 300, bottom - 40);
        for (index, b) in self.ui.buttons.iter().enumerate() {
            let (row, col) = (index / 4, index % 4);
            place(*b, 325 + col as i32 * 150, h - bottom + 30 + row as i32 * 36, 140, 28);
        }
    }

    fn filter_words(&self) -> (Vec<String>, Option<&'static str>) {
        let words = text_of(self.ui.filter).to_lowercase().split_whitespace().map(String::from).collect();
        let index = send(self.ui.category, CB_GETCURSEL, 0, 0);
        let category = if index > 0 { catalog::categories().get(index as usize - 1).copied() } else { None };
        (words, category)
    }

    fn keys_of(&self, reference: &str) -> &[String] {
        self.keys.get(reference).map(Vec::as_slice).unwrap_or(&[])
    }

    fn shortcut_text(&self, reference: &str) -> String {
        self.keys_of(reference).iter().map(|k| pretty_key(k)).collect::<Vec<_>>().join(", ")
    }

    fn matching_rows(&self) -> Vec<Row> {
        let (words, category) = self.filter_words();
        let mut rows = Vec::new();
        for function in catalog::all() {
            if category.is_some_and(|c| c != function.category) {
                continue;
            }
            let mut candidates = vec![(function.id.clone(), None)];
            if function.per_deck {
                for deck in 1..=catalog::DECKS {
                    let reference = catalog::reference(&function.id, Some(deck));
                    if self.variants.contains(&reference) {
                        candidates.push((reference, Some(deck)));
                    }
                }
            }
            for (reference, deck) in candidates {
                let row = Row { reference, function, deck };
                let haystack = format!(
                    "{} {} {} {}",
                    row.name(),
                    function.category,
                    self.shortcut_text(&row.reference),
                    row.reference
                )
                .to_lowercase();
                if words.iter().all(|w| haystack.contains(w.as_str())) {
                    rows.push(row);
                }
            }
        }
        rows
    }

    /// Refills the function list, keeping `select` (or the selected
    /// function) selected when it is still listed.
    fn fill_list(&mut self, select: Option<&str>) {
        let keep = select.map(String::from).or_else(|| self.selected().map(|r| r.reference.clone()));
        self.rows = self.matching_rows();
        let list = self.ui.list;
        send(list, WM_SETREDRAW, 0, 0);
        send(list, LVM_DELETEALLITEMS, 0, 0);
        for (index, row) in self.rows.iter().enumerate() {
            let texts = [row.name(), self.shortcut_text(&row.reference), row.function.category.clone(), row.reference.clone()];
            for (column, text) in texts.iter().enumerate() {
                let mut text = wide(text);
                let mut item = LvItem::new(LVIF_TEXT, index as i32, column as i32);
                item.text = text.as_mut_ptr();
                if column == 0 {
                    send(list, LVM_INSERTITEMW, 0, &item as *const _ as isize);
                } else {
                    send(list, LVM_SETITEMTEXTW, index, &item as *const _ as isize);
                }
            }
        }
        send(list, WM_SETREDRAW, 1, 0);
        let index = keep.and_then(|k| self.rows.iter().position(|r| r.reference == k)).unwrap_or(0);
        if !self.rows.is_empty() {
            self.select_row(index);
        }
        self.fill_keys(None);
    }

    /// Updates the Shortcuts column, or refills the list when rows come or go.
    fn refresh(&mut self, select: &str) {
        let rows = self.matching_rows();
        let same = rows.len() == self.rows.len() && rows.iter().zip(&self.rows).all(|(a, b)| a.reference == b.reference);
        if !same {
            self.fill_list(Some(select));
            return;
        }
        for (index, row) in self.rows.iter().enumerate() {
            let mut text = wide(&self.shortcut_text(&row.reference));
            let mut item = LvItem::new(LVIF_TEXT, index as i32, 1);
            item.text = text.as_mut_ptr();
            send(self.ui.list, LVM_SETITEMTEXTW, index, &item as *const _ as isize);
        }
        self.fill_keys(None);
    }

    fn select_row(&self, index: usize) {
        let mut item = LvItem::new(LVIF_STATE, index as i32, 0);
        item.state = LVIS_SELECTED | LVIS_FOCUSED;
        item.state_mask = LVIS_SELECTED | LVIS_FOCUSED;
        send(self.ui.list, LVM_SETITEMSTATE, index, &item as *const _ as isize);
        send(self.ui.list, LVM_ENSUREVISIBLE, index, 0);
    }

    fn selected(&self) -> Option<&Row> {
        let index = send(self.ui.list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED);
        usize::try_from(index).ok().and_then(|i| self.rows.get(i))
    }

    /// Refills the shortcuts list for the selected function.
    fn fill_keys(&self, select: Option<&str>) {
        send(self.ui.keys, LB_RESETCONTENT, 0, 0);
        let Some(row) = self.selected() else { return };
        let keys = self.keys_of(&row.reference);
        for key in keys {
            let text = wide(&pretty_key(key));
            send(self.ui.keys, LB_ADDSTRING, 0, text.as_ptr() as isize);
        }
        let index = select.and_then(|s| keys.iter().position(|k| k == s)).map_or(0, |i| i as isize);
        if !keys.is_empty() {
            send(self.ui.keys, LB_SETCURSEL, index as usize, 0);
        }
    }

    fn owner(&self, hotkey: Hotkey) -> Owner {
        if reserved(hotkey) {
            return Owner::Reserved;
        }
        if let Some((_, what)) = self.custom.iter().find(|(k, _)| *k == hotkey) {
            return Owner::Custom(what.clone());
        }
        let key = hotkey.canonical();
        match self.keys.iter().find(|(_, keys)| keys.contains(&key)) {
            Some((reference, _)) => Owner::Function(reference.clone()),
            None => Owner::Free,
        }
    }

    /// The overrides config.toml needs for the current keys: functions
    /// whose keys differ from the defaults, and deck variants with keys.
    fn overrides(&self) -> BTreeMap<String, Vec<String>> {
        let custom: HashSet<Hotkey> = self.custom.iter().map(|(k, _)| *k).collect();
        let sorted = |keys: &[String]| {
            let mut keys = keys.to_vec();
            keys.sort();
            keys
        };
        let mut out = self.unknown.clone();
        for function in catalog::all() {
            // A default key a custom key took isn't the function's anyway.
            let expected: Vec<String> = function
                .default_keys
                .iter()
                .filter(|k| keys::parse(k).is_ok_and(|h| !custom.contains(&h)))
                .cloned()
                .collect();
            let have = self.keys_of(&function.id);
            if sorted(have) != sorted(&expected) {
                out.insert(function.id.clone(), have.to_vec());
            }
            if function.per_deck {
                for deck in 1..=catalog::DECKS {
                    let reference = catalog::reference(&function.id, Some(deck));
                    let keys = self.keys_of(&reference);
                    if !keys.is_empty() {
                        out.insert(reference, keys.to_vec());
                    }
                }
            }
        }
        out
    }

    fn save(&mut self) -> Result<(), String> {
        config::save_shortcuts(&self.path, &self.overrides())?;
        self.modified = file_time(&self.path);
        if let Some(reload) = &self.host.reload {
            reload();
        }
        Ok(())
    }

    /// Re-reads config.toml when it changed outside the editor (Notepad).
    fn reload_if_changed(&mut self) {
        let now = file_time(&self.path);
        if now == self.modified {
            return;
        }
        self.modified = now;
        match config::load(&self.path).and_then(|c| read_keys(&c)) {
            Ok((keys, unknown, custom)) => {
                self.variants.extend(keys.keys().filter(|r| r.contains('@')).cloned());
                self.keys = keys;
                self.unknown = unknown;
                self.custom = custom;
                self.fill_list(None);
                if let Some(reload) = &self.host.reload {
                    reload();
                }
            }
            Err(e) => {
                message(self.ui.window, &format!("The settings file has an error:\n\n{e}"), MB_OK | MB_ICONERROR);
            }
        }
    }

    fn name_of(reference: &str) -> String {
        match catalog::resolve(reference) {
            Some((function, deck)) => catalog::display_name(function, deck),
            None => reference.to_string(),
        }
    }

    fn describe_owner(&self, hotkey: Hotkey, reference: &str) -> String {
        match self.owner(hotkey) {
            Owner::Free => "free".into(),
            Owner::Reserved => "reserved for Windows or the screen reader".into(),
            Owner::Custom(what) => format!("custom key in the settings file: {what}"),
            Owner::Function(owner) if owner == reference => "already a shortcut of this function".into(),
            Owner::Function(owner) => format!("used by {}", Editor::name_of(&owner)),
        }
    }
}

unsafe extern "system" fn editor_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match (id, code) {
                (ID_FILTER, EN_CHANGE) | (ID_CATEGORY, CBN_SELCHANGE) => {
                    with_editor(|e| e.fill_list(None));
                }
                (ID_KEYS, _) => {}
                (ID_ADD, _) => add_shortcut(),
                (ID_DELETE, BN_CLICKED) => delete_shortcut(),
                (ID_RESET, BN_CLICKED) => reset_function(),
                (ID_RUN, BN_CLICKED) => run_function(),
                (ID_RESET_ALL, BN_CLICKED) => reset_all(),
                (ID_ANNOUNCEMENTS, BN_CLICKED) => pages::announcements(),
                (ID_SETTINGS, BN_CLICKED) => pages::settings(),
                (ID_IMPORT, BN_CLICKED) => transfer::import(),
                (ID_EXPORT, BN_CLICKED) => transfer::export(),
                (ID_OPEN_FILE, BN_CLICKED) => {
                    if let Some(path) = with_editor(|e| e.path.clone()) {
                        let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
                    }
                }
                (ID_CLOSE, _) => unsafe {
                    let _ = DestroyWindow(hwnd);
                },
                _ => {}
            }
            LRESULT(0)
        }
        WM_NOTIFY => {
            let header = unsafe { &*(lparam.0 as *const NmHdr) };
            if header.id_from == ID_LIST as usize {
                if header.code == LVN_ITEMCHANGED {
                    let change = unsafe { &*(lparam.0 as *const NmListView) };
                    if change.new_state & LVIS_SELECTED != 0 && change.old_state & LVIS_SELECTED == 0 {
                        with_editor(|e| e.fill_keys(None));
                    }
                } else if header.code == NM_DBLCLK {
                    add_shortcut();
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = wparam.0 & 0xFFFF != 0;
            if active {
                with_editor(|e| {
                    e.reload_if_changed();
                    let focus = e.last_focus;
                    if unsafe { IsWindow(Some(focus)) }.as_bool() {
                        unsafe {
                            let _ = SetFocus(Some(focus));
                        }
                    }
                });
            } else {
                let focus = unsafe { GetFocus() };
                with_editor(|e| {
                    if !focus.is_invalid() {
                        e.last_focus = focus;
                    }
                });
            }
            LRESULT(0)
        }
        WM_SIZE => {
            with_editor(|e| e.layout());
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn selected_reference() -> Option<(String, &'static Function, Option<u8>)> {
    with_editor(|e| e.selected().map(|r| (r.reference.clone(), r.function, r.deck))).flatten()
}

fn speak(text: String) {
    with_editor(|e| e.host.speech.say(text));
}

/// Speaks after the screen reader has read the newly focused control.
fn speak_later(text: String) {
    if let Some(speech) = with_editor(|e| e.host.speech.clone()) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            speech.queue(text);
        });
    }
}

fn delete_shortcut() {
    let Some((reference, _, _)) = selected_reference() else { return };
    let result = with_editor(|e| {
        let keys = e.keys_of(&reference).to_vec();
        if keys.is_empty() {
            return Err("No shortcut to delete.".to_string());
        }
        let chosen = send(e.ui.keys, LB_GETCURSEL, 0, 0);
        let index = match usize::try_from(chosen) {
            Ok(i) if i < keys.len() => i,
            _ if keys.len() == 1 => 0,
            _ => return Err("Choose the shortcut in the shortcuts list first.".to_string()),
        };
        let key = keys[index].clone();
        e.keys.entry(reference.clone()).or_default().remove(index);
        if reference.contains('@') {
            e.variants.insert(reference.clone());
        }
        e.save()?;
        e.refresh(&reference);
        let next = e.keys_of(&reference).get(index.min(keys.len().saturating_sub(2))).cloned();
        e.fill_keys(next.as_deref());
        Ok(format!("{} removed from {}", spoken(&key), Editor::name_of(&reference)))
    });
    match result {
        Some(Ok(text)) | Some(Err(text)) => speak(text),
        None => {}
    }
}

fn reset_function() {
    let Some((reference, function, deck)) = selected_reference() else { return };
    let Some(window) = with_editor(|e| e.ui.window) else { return };
    // Default keys that something else has now.
    let defaults: Vec<String> = if deck.is_some() { Vec::new() } else { function.default_keys.clone() };
    let conflicts: Vec<(String, String)> = with_editor(|e| {
        defaults
            .iter()
            .filter_map(|key| {
                let hotkey = keys::parse(key).ok()?;
                match e.owner(hotkey) {
                    Owner::Function(owner) if owner != reference => Some((key.clone(), owner)),
                    _ => None,
                }
            })
            .collect()
    })
    .unwrap_or_default();
    let take_back = conflicts.is_empty() || {
        let list: Vec<String> = conflicts
            .iter()
            .map(|(key, owner)| format!("{} ({})", pretty_key(key), Editor::name_of(owner)))
            .collect();
        ask(window, &format!("Default keys of this function are used by other functions now: {}.\n\nMove them back here?", list.join(", ")))
    };
    let result = with_editor(|e| {
        let custom: HashSet<Hotkey> = e.custom.iter().map(|(k, _)| *k).collect();
        let mut keys = Vec::new();
        for key in &defaults {
            let Ok(hotkey) = keys::parse(key) else { continue };
            if custom.contains(&hotkey) {
                continue;
            }
            let taken = conflicts.iter().any(|(k, _)| k == key);
            if taken && !take_back {
                continue;
            }
            for (owner, owned) in e.keys.iter_mut() {
                if *owner != reference {
                    owned.retain(|k| k != key);
                }
            }
            keys.push(key.clone());
        }
        e.keys.insert(reference.clone(), keys.clone());
        e.save()?;
        e.refresh(&reference);
        let keys: Vec<String> = keys.iter().map(|k| spoken(k)).collect();
        Ok::<_, String>(if keys.is_empty() {
            format!("{}: no shortcuts", Editor::name_of(&reference))
        } else {
            format!("{}: {}", Editor::name_of(&reference), keys.join(", "))
        })
    });
    match result {
        Some(Ok(text)) => speak(text),
        Some(Err(e)) => {
            message(window, &e, MB_OK | MB_ICONERROR);
        }
        None => {}
    }
}

fn reset_all() {
    let Some(window) = with_editor(|e| e.ui.window) else { return };
    if !ask(
        window,
        "Remove all your shortcut changes and use the default keys again?\n\nCustom keys in the advanced part of the settings file stay.",
    ) {
        return;
    }
    let result = with_editor(|e| {
        let mut config = config::load(&e.path)?;
        config.shortcuts.clear();
        let (keys, _, custom) = read_keys(&config)?;
        e.keys = keys;
        e.unknown.clear();
        e.custom = custom;
        e.save()?;
        e.fill_list(None);
        Ok::<_, String>(())
    });
    match result {
        Some(Ok(())) => speak("All shortcuts are back to the defaults.".into()),
        Some(Err(e)) => {
            message(window, &e, MB_OK | MB_ICONERROR);
        }
        None => {}
    }
}

fn run_function() {
    let Some((reference, _, _)) = selected_reference() else { return };
    with_editor(|e| {
        if let Some(run) = &e.host.run {
            run(&reference);
        }
    });
}

/// Adds a key to the selected function after the checks: reserved and
/// custom keys are refused, a key without Ctrl, Alt or Windows and a key
/// another function has need a yes. Returns false to keep the dialog open.
fn assign(dialog: HWND, reference: &str, hotkey: Hotkey) -> bool {
    let key = hotkey.canonical();
    let Some(owner) = with_editor(|e| e.owner(hotkey)) else { return false };
    let name = Editor::name_of(reference);
    match &owner {
        Owner::Reserved => {
            message(
                dialog,
                &format!("{} is needed by Windows or the screen reader. Choose another key.", pretty_key(&key)),
                MB_OK | MB_ICONINFORMATION,
            );
            return false;
        }
        Owner::Custom(what) => {
            message(
                dialog,
                &format!(
                    "{} is a custom key in the settings file ({what}). Change it there, or choose another key.",
                    pretty_key(&key)
                ),
                MB_OK | MB_ICONINFORMATION,
            );
            return false;
        }
        Owner::Function(owner) if owner == reference => {
            speak_later(format!("{} is already a shortcut of {name}", spoken(&key)));
            return true;
        }
        _ => {}
    }
    if !hotkey.ctrl() && !hotkey.alt() && !hotkey.win() && !ask(
        dialog,
        &format!(
            "{} has no Ctrl, Alt or Windows key. While Mixxx is in front it will do only this, \
             so it no longer types or works in Mixxx itself (for example in the library search).\n\nUse it anyway?",
            pretty_key(&key)
        ),
    ) {
        return false;
    }
    if let Owner::Function(owner) = &owner
        && !ask(
            dialog,
            &format!("{} is the shortcut of {}.\n\nMove it to {name}?", pretty_key(&key), Editor::name_of(owner)),
        )
    {
        return false;
    }
    let result = with_editor(|e| {
        for keys in e.keys.values_mut() {
            keys.retain(|k| *k != key);
        }
        e.keys.entry(reference.to_string()).or_default().push(key.clone());
        if reference.contains('@') {
            e.variants.insert(reference.to_string());
        }
        e.save()?;
        e.refresh(reference);
        e.fill_keys(Some(&key));
        Ok::<_, String>(())
    });
    match result {
        Some(Ok(())) => {
            let moved = match owner {
                Owner::Function(owner) => format!(", removed from {}", Editor::name_of(&owner)),
                _ => String::new(),
            };
            speak_later(format!("{} added to {name}{moved}", spoken(&key)));
            true
        }
        Some(Err(e)) => {
            message(dialog, &e, MB_OK | MB_ICONERROR);
            false
        }
        None => false,
    }
}

// --- Add shortcut dialog -------------------------------------------------

struct Capture {
    capture: HWND,
    checks: [HWND; 4],
    key: HWND,
    deck: Option<HWND>,
    reference_id: String,
    done: bool,
}

const MODIFIER_NAMES: [&str; 4] = ["ctrl", "alt", "shift", "win"];

impl Capture {
    /// The key the check boxes and key list give, if a key is chosen.
    fn hotkey(&self) -> Option<Hotkey> {
        let index = usize::try_from(send(self.key, CB_GETCURSEL, 0, 0)).ok()?;
        let name = keys::all_key_names().get(index).copied()?;
        let mut parts: Vec<&str> =
            MODIFIER_NAMES.iter().zip(self.checks).filter(|(_, c)| send(*c, BM_GETCHECK, 0, 0) == 1).map(|(n, _)| *n).collect();
        parts.push(name);
        keys::parse(&parts.join("+")).ok()
    }

    fn reference(&self) -> String {
        let deck = self.deck.map_or(0, |d| send(d, CB_GETCURSEL, 0, 0).max(0));
        catalog::reference(&self.reference_id, (deck > 0).then_some(deck as u8))
    }

    fn show(&self, hotkey: Hotkey) {
        let flags = [hotkey.ctrl(), hotkey.alt(), hotkey.shift(), hotkey.win()];
        for (check, on) in self.checks.iter().zip(flags) {
            send(*check, BM_SETCHECK, on as usize, 0);
        }
        let name = keys::key_name(hotkey.vk).unwrap_or("");
        let index = keys::all_key_names().iter().position(|n| *n == name);
        send(self.key, CB_SETCURSEL, index.unwrap_or(usize::MAX), 0);
        set_text(self.capture, &pretty_key(&hotkey.canonical()));
    }

    /// After a check box or the key list changed.
    fn update_text(&self) {
        let text = self.hotkey().map(|h| pretty_key(&h.canonical())).unwrap_or_default();
        set_text(self.capture, &text);
    }
}

fn add_shortcut() {
    let Some((_, function, deck)) = selected_reference() else { return };
    let Some(window) = with_editor(|e| e.ui.window) else { return };
    let (width, height) = (440, if function.per_deck { 300 } else { 260 });
    let mut owner_rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(window, &mut owner_rect);
    }
    let x = owner_rect.left + (owner_rect.right - owner_rect.left - width) / 2;
    let y = owner_rect.top + (owner_rect.bottom - owner_rect.top - height) / 2;
    let class = wide("MixxxAccessAddShortcut");
    let title = wide(&format!("Add shortcut: {}", catalog::display_name(function, deck)));
    let Ok(dialog) = (unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            width,
            height,
            Some(window),
            None,
            Some(instance()),
            None,
        )
    }) else {
        return;
    };

    label(dialog, "&Press the shortcut:", (12, 14, 150, 20));
    let capture = child(dialog, "EDIT", "", WS_TABSTOP.0 | WS_BORDER.0 | ES_READONLY, WS_EX_CLIENTEDGE.0, ID_CAPTURE, (165, 11, 250, 23));
    label(dialog, "Or choose it here:", (12, 50, 300, 20));
    let checks = [
        button(dialog, "&Ctrl", ID_CTRL, BS_AUTOCHECKBOX, (12, 74, 90, 22)),
        button(dialog, "A&lt", ID_ALT, BS_AUTOCHECKBOX, (110, 74, 90, 22)),
        button(dialog, "&Shift", ID_SHIFT, BS_AUTOCHECKBOX, (208, 74, 90, 22)),
        button(dialog, "&Windows", ID_WIN, BS_AUTOCHECKBOX, (306, 74, 100, 22)),
    ];
    label(dialog, "&Key:", (12, 112, 140, 20));
    let key = child(dialog, "COMBOBOX", "", WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST, 0, ID_KEY, (165, 109, 250, 400));
    for name in keys::all_key_names() {
        let text = wide(&pretty_key(name));
        send(key, CB_ADDSTRING, 0, text.as_ptr() as isize);
    }
    let mut y = 150;
    let deck_combo = function.per_deck.then(|| {
        label(dialog, "&Deck:", (12, y + 3, 140, 20));
        let combo = child(dialog, "COMBOBOX", "", WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST, 0, ID_DECK, (165, y, 250, 300));
        for text in std::iter::once("Current deck".to_string()).chain((1..=catalog::DECKS).map(|d| format!("Deck {d}"))) {
            let text = wide(&text);
            send(combo, CB_ADDSTRING, 0, text.as_ptr() as isize);
        }
        send(combo, CB_SETCURSEL, deck.unwrap_or(0) as usize, 0);
        y += 40;
        combo
    });
    button(dialog, "OK", ID_OK, BS_DEFPUSHBUTTON, (width - 220, y + 20, 95, 28));
    button(dialog, "Cancel", ID_CANCEL, 0, (width - 115, y + 20, 95, 28));

    CAPTURE.with(|cell| {
        *cell.borrow_mut() = Some(Capture {
            capture,
            checks,
            key,
            deck: deck_combo,
            reference_id: function.id.clone(),
            done: false,
        })
    });

    unsafe {
        let _ = EnableWindow(window, false);
        let _ = ShowWindow(dialog, SW_SHOW);
        let _ = SetFocus(Some(capture));
    }
    let mut msg = MSG::default();
    loop {
        if CAPTURE.with(|c| c.borrow().as_ref().is_none_or(|c| c.done)) {
            break;
        }
        if !unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            // WM_QUIT: leave it for the editor's loop.
            unsafe {
                let _ = PostMessageW(None, WM_QUIT, msg.wParam, LPARAM(0));
            }
            break;
        }
        if msg.hwnd == capture && capture_key(&msg) {
            continue;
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
        let _ = EnableWindow(window, true);
        let _ = DestroyWindow(dialog);
    }
    CAPTURE.with(|c| c.borrow_mut().take());
    bring_to_front(window);
}

/// Records a key combination pressed in the capture field. Tab, Shift+Tab,
/// Enter and Escape without Ctrl, Alt or Windows keep working as usual.
fn capture_key(msg: &MSG) -> bool {
    let down = msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN;
    if !down {
        // Alt on its own would open the window menu.
        return matches!(msg.message, WM_SYSKEYUP | WM_SYSCHAR | WM_CHAR);
    }
    let vk = msg.wParam.0 as u32;
    let pressed = |vk: u32| unsafe { GetKeyState(vk as i32) } < 0;
    if matches!(vk, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | 0xA0..=0xA5) {
        return true;
    }
    let (ctrl, alt, shift, win) = (pressed(VK_CONTROL), pressed(VK_MENU), pressed(VK_SHIFT), pressed(VK_LWIN) || pressed(VK_RWIN));
    if !ctrl && !alt && !win && matches!(vk, VK_TAB | VK_RETURN | VK_ESCAPE) {
        return false;
    }
    let Some(name) = keys::key_name(vk) else {
        speak("This key can't be used.".into());
        return true;
    };
    let mut parts: Vec<&str> = Vec::new();
    for (on, modifier) in [(ctrl, "ctrl"), (alt, "alt"), (shift, "shift"), (win, "win")] {
        if on {
            parts.push(modifier);
        }
    }
    parts.push(name);
    let Ok(hotkey) = keys::parse(&parts.join("+")) else { return true };
    let reference = CAPTURE.with(|cell| {
        let guard = cell.borrow();
        let capture = guard.as_ref()?;
        capture.show(hotkey);
        Some(capture.reference())
    });
    if let Some(reference) = reference {
        let owner = with_editor(|e| e.describe_owner(hotkey, &reference)).unwrap_or_default();
        speak(format!("{}, {owner}", spoken(&hotkey.canonical())));
    }
    true
}

unsafe extern "system" fn capture_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match id {
                ID_OK => {
                    let chosen = CAPTURE.with(|cell| cell.borrow().as_ref().map(|c| (c.hotkey(), c.reference())));
                    match chosen {
                        Some((None, _)) => {
                            message(hwnd, "Press a shortcut, or choose a key first.", MB_OK | MB_ICONINFORMATION);
                        }
                        Some((Some(hotkey), reference)) if assign(hwnd, &reference, hotkey) => {
                            CAPTURE.with(|cell| {
                                if let Some(c) = cell.borrow_mut().as_mut() {
                                    c.done = true;
                                }
                            });
                        }
                        _ => {}
                    }
                }
                ID_CANCEL => CAPTURE.with(|cell| {
                    if let Some(c) = cell.borrow_mut().as_mut() {
                        c.done = true;
                    }
                }),
                ID_CTRL | ID_ALT | ID_SHIFT | ID_WIN if code == BN_CLICKED => {
                    CAPTURE.with(|cell| cell.borrow().as_ref().map(Capture::update_text));
                }
                ID_KEY if code == CBN_SELCHANGE => {
                    CAPTURE.with(|cell| cell.borrow().as_ref().map(Capture::update_text));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            CAPTURE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut()
                    && let Some(c) = guard.as_mut()
                {
                    c.done = true;
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
