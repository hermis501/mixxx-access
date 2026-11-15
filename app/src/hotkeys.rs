//! Global hotkeys that are registered only while a Mixxx window is in the
//! foreground, so Mixxx Access never steals keys from other programs.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetClassNameW, GetForegroundWindow, GetMessageW, KillTimer, SetTimer,
    GetWindowThreadProcessId, MSG, PostThreadMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT,
    WM_APP, WM_HOTKEY, WM_TIMER,
};

use crate::actions::Bound;
use crate::keys::Hotkey;

pub struct Entry {
    pub hotkey: Hotkey,
    pub repeats: bool,
    /// The key as written ("ctrl+alt+p"), for key help and logs.
    pub name: String,
    pub bound: Arc<Bound>,
}

/// A pressed key: its name and what it does.
pub type Pressed = (String, Arc<Bound>);

struct State {
    entries: Vec<Entry>,
    registered: bool,
    failed: Vec<String>,
    /// A new key map waiting for the hotkey thread (see `replace`).
    pending: Option<Vec<Entry>>,
}

/// Asks the hotkey thread to switch to the pending key map.
const WM_RELOAD: u32 = WM_APP + 1;

// The WinEvent callback is a plain function, so state lives in statics.
// Registration happens on the thread that calls `run`.
static STATE: Mutex<Option<State>> = Mutex::new(None);
static MIXXX_PID: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);

/// Pumps messages on the current thread until WM_QUIT. Sends each pressed
/// hotkey to `pressed`.
pub fn run(entries: Vec<Entry>, mixxx_pid: u32, pressed: Sender<Pressed>) {
    MIXXX_PID.store(mixxx_pid, Ordering::Relaxed);
    THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    *STATE.lock().unwrap() =
        Some(State { entries, registered: false, failed: Vec::new(), pending: None });

    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    update_registration(unsafe { GetForegroundWindow() }, "start");
    // Safety net: the foreground event alone has left the keys off after
    // Alt+Tab on a user's PC (switches pass through Explorer's
    // "ForegroundStaging" window first), so also look twice a second.
    let timer = unsafe { SetTimer(None, 0, FOREGROUND_CHECK_MS, None) };

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
            update_registration(unsafe { GetForegroundWindow() }, "periodic check");
            continue;
        }
        if msg.message == WM_HOTKEY {
            let entry = STATE.lock().unwrap().as_ref().and_then(|s| {
                s.entries.get(msg.wParam.0).map(|e| (e.name.clone(), e.bound.clone()))
            });
            if let Some(entry) = entry {
                let _ = pressed.send(entry);
            }
            continue;
        }
        if msg.message == WM_RELOAD {
            apply_pending();
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe {
        let _ = KillTimer(None, timer);
        let _ = UnhookWinEvent(hook);
    }
    set_registered(false);
}

/// How often the safety net looks at the foreground window.
const FOREGROUND_CHECK_MS: u32 = 500;

/// Replaces the key map (after the key editor saved). Safe from any thread.
pub fn replace(entries: Vec<Entry>) {
    if let Some(state) = STATE.lock().unwrap().as_mut() {
        state.pending = Some(entries);
    }
    let thread = THREAD.load(Ordering::Relaxed);
    if thread != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_RELOAD, WPARAM(0), LPARAM(0));
        }
    }
}

fn apply_pending() {
    let was_registered = {
        let guard = STATE.lock().unwrap();
        guard.as_ref().is_some_and(|s| s.registered)
    };
    set_registered(false);
    if let Some(state) = STATE.lock().unwrap().as_mut()
        && let Some(entries) = state.pending.take()
    {
        state.entries = entries;
        state.failed.clear();
    }
    if was_registered {
        update_registration(unsafe { GetForegroundWindow() }, "new key map");
    }
}

/// What a key does in the current key map (for the test runner).
pub fn find(key: &str) -> Option<Pressed> {
    let hotkey = crate::keys::parse(key).ok()?;
    let guard = STATE.lock().unwrap();
    let entry = guard.as_ref()?.entries.iter().find(|e| e.hotkey == hotkey)?;
    Some((entry.name.clone(), entry.bound.clone()))
}

/// Names of hotkeys Windows refused (another program owns them).
pub fn failed() -> Vec<String> {
    STATE.lock().unwrap().as_ref().map(|s| s.failed.clone()).unwrap_or_default()
}

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    update_registration(hwnd, "foreground event");
}

/// Hotkeys on while `foreground` belongs to Mixxx, off otherwise. `reason`
/// says what noticed the change, in the log.
fn update_registration(foreground: HWND, reason: &str) {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(foreground, Some(&mut pid));
    }
    let want = pid != 0 && pid == MIXXX_PID.load(Ordering::Relaxed);
    if set_registered(want) {
        crate::applog::line(format!(
            "hotkeys {} by {reason} (foreground: {} of process {pid})",
            if want { "on" } else { "off" },
            class_name(foreground)
        ));
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// Registers or unregisters every hotkey; true when that changed anything.
fn set_registered(want: bool) -> bool {
    let mut guard = STATE.lock().unwrap();
    let Some(state) = guard.as_mut() else { return false };
    if state.registered == want {
        return false;
    }
    for (index, entry) in state.entries.iter().enumerate() {
        let id = index as i32;
        if want {
            let mut modifiers = entry.hotkey.modifiers;
            if !entry.repeats {
                modifiers |= MOD_NOREPEAT;
            }
            let ok = unsafe { RegisterHotKey(None, id, modifiers, entry.hotkey.vk) }.is_ok();
            if !ok && !state.failed.contains(&entry.name) {
                crate::applog::line(format!("hotkey {} is taken by another program", entry.name));
                state.failed.push(entry.name.clone());
            }
        } else {
            unsafe {
                let _ = UnregisterHotKey(None, id);
            }
        }
    }
    state.registered = want;
    true
}
