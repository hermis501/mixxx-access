//! Mixxx Access: accessibility companion for Mixxx.
//!
//! Launches Mixxx with the Mixxx Access Qt plugin, then provides hotkeys and
//! spoken feedback through the plugin's local bridge.
//!
//! Command line (used by the release build):
//!   mixxxaccess --write-keys <file>   write the key list (KEYS.txt)
//!   mixxxaccess --open-settings       open the key editor (in the running
//!                                     instance, or on its own)
//!   mixxxaccess --list-controls       print every control the functions use
//!   mixxxaccess --version

// Release builds run without a console window; output goes to app.log.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod announcer;
mod applog;
mod beatgrid;
mod beatmatch;
mod bridge;
mod catalog;
mod config;
mod editor;
mod features;
mod format;
mod hotkeys;
mod keylist;
mod keymap;
mod keys;
mod launcher;
mod mixxxcheck;
mod registry;
mod speech;

use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU8};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentThreadId, INFINITE, OpenEventW,
    SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, EnumWindows, GW_OWNER, GetWindow,
    GetWindowThreadProcessId, IsWindowVisible, PostThreadMessageW, WM_QUIT,
};
use windows::core::{BOOL, HSTRING};

use actions::{Action, Bound, Context};
use speech::Speech;

// The plugin only listens once Mixxx has loaded its skin, which can take a
// while on first run (library folder and sound setup dialogs).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(600);

/// Named mutex marking a running instance. The installer's AppMutex uses the
/// same name to ask the user to close Mixxx Access before updating/removing it.
const INSTANCE_MUTEX: &str = "MixxxAccessRunning";

/// Set by `--open-settings` to make the running instance open its key editor.
const OPEN_EDITOR_EVENT: &str = "Local\\MixxxAccessOpenKeyEditor";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--write-keys") => return write_keys(args.get(1)),
        Some("--open-settings") => return open_settings(),
        Some("--list-controls") => {
            list_controls();
            return ExitCode::SUCCESS;
        }
        Some("--find-mixxx") => {
            // Release check: where this installation would start Mixxx from.
            return match config::detect_mixxx() {
                Some(path) => {
                    println!("{path}");
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("Mixxx not found");
                    ExitCode::FAILURE
                }
            };
        }
        _ => {}
    }

    let speech = Speech::start();
    let _instance = match single_instance() {
        Some(handle) => handle,
        None => {
            // Not logged: app.log belongs to the running instance.
            speech.say("Mixxx Access is already running.");
            thread::sleep(Duration::from_secs(3));
            return ExitCode::FAILURE;
        }
    };
    applog::init();
    match run(&speech) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Stop::Error(message)) => {
            applog::line(format!("error: {message}"));
            say_before_exit(&speech, format!("Mixxx Access error. {message}"));
            ExitCode::FAILURE
        }
        Err(Stop::Notice(message)) => {
            applog::line(format!("stopped: {message}"));
            say_before_exit(&speech, message);
            ExitCode::FAILURE
        }
    }
}

/// Development hook (MIXXXACCESS_TEST_ACTIONS): runs hotkey actions without
/// pressing keys, so tests don't depend on keyboard focus. Steps separated
/// by ';': a key as in config.toml ("ctrl+alt+g"), "run:<function>" (a
/// function id, e.g. "run:play@deck2"), "sleep:<ms>",
/// "set:<group>,<key>=<value>", or "log:<group>,<key>|<group>,<key>..." to
/// write control values to app.log.
fn run_test_script(script: &str, pressed: &mpsc::Sender<hotkeys::Pressed>, client: &bridge::Client) {
    thread::sleep(Duration::from_secs(1));
    for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(ms) = step.strip_prefix("sleep:") {
            thread::sleep(Duration::from_millis(ms.parse().unwrap_or(0)));
            continue;
        }
        if let Some(assignment) = step.strip_prefix("set:") {
            // "set:[Channel1],playposition=0.5"
            let parsed = assignment.split_once('=').and_then(|(target, value)| {
                let (group, key) = target.split_once(',')?;
                Some((group, key, value.trim().parse::<f64>().ok()?))
            });
            match parsed {
                Some((group, key, value)) => {
                    let _ = client.set(group, key, value);
                    applog::line(format!("test: set {group},{key}={value}"));
                }
                None => applog::line(format!("test: bad step {step}")),
            }
            continue;
        }
        if let Some(list) = step.strip_prefix("log:") {
            let values: Vec<String> = list
                .split('|')
                .filter_map(|item| item.split_once(','))
                .map(|(group, key)| match client.get(group, key) {
                    Ok(v) => format!("{group},{key}={}", format::number(v)),
                    Err(_) => format!("{group},{key}=?"),
                })
                .collect();
            applog::line(format!("test: {}", values.join("  ")));
            continue;
        }
        if let Some(reference) = step.strip_prefix("run:") {
            match Bound::function(reference) {
                Some(bound) => {
                    applog::line(format!("test run: {reference}"));
                    // No key name: key help doesn't apply, held keys tap.
                    let _ = pressed.send((String::new(), Arc::new(bound)));
                }
                None => applog::line(format!("test: unknown function {reference}")),
            }
            thread::sleep(Duration::from_millis(900));
            continue;
        }
        match hotkeys::find(step) {
            Some(entry) => {
                applog::line(format!("test key: {step}"));
                let _ = pressed.send(entry);
            }
            None => applog::line(format!("test: unknown key {step}")),
        }
        thread::sleep(Duration::from_millis(900));
    }
    applog::line("test: done");
}

/// Speaks a final message and waits until it has (roughly) been said: the
/// speech thread dies with the process.
fn say_before_exit(speech: &Speech, text: String) {
    // About 14 characters per second at default screen reader rates.
    let seconds = (text.len() as u64 / 14).max(4);
    speech.say(text);
    thread::sleep(Duration::from_secs(seconds));
}

fn write_keys(path: Option<&String>) -> ExitCode {
    let Some(path) = path else {
        eprintln!("usage: mixxxaccess --write-keys <file>");
        return ExitCode::FAILURE;
    };
    match keylist::default_key_list() {
        Ok(text) => match std::fs::write(path, text.replace('\n', "\r\n")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("cannot write {path}: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Opens the key editor: in the running Mixxx Access, whose hotkeys then
/// change at once, or on its own. Used by the Start menu shortcut.
fn open_settings() -> ExitCode {
    let name = HSTRING::from(OPEN_EDITOR_EVENT);
    if let Ok(event) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &name) } {
        unsafe {
            // Let the running instance bring its window to the front.
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
        return ExitCode::SUCCESS;
    }
    // Not logged: app.log belongs to Mixxx Access, which may start meanwhile.
    let host = editor::Host { speech: Speech::start(), run: None, reload: None };
    editor::run(Arc::new(host));
    ExitCode::SUCCESS
}

/// "group,control" for every control a catalog function uses, for
/// tools/probe_controls.py. "{deck}" is left for the probe to fill in.
fn list_controls() {
    let mut seen = std::collections::BTreeSet::new();
    for function in catalog::all() {
        let binding = &function.binding;
        let group = binding.group.as_deref().unwrap_or("[Channel{deck}]");
        for control in [&binding.control, &binding.report].into_iter().flatten() {
            seen.insert(format!("{group},{control}"));
        }
    }
    for line in seen {
        println!("{line}");
    }
}

/// The hotkeys for a configuration; problems are logged and skipped.
fn hotkey_entries(config: &config::Config) -> Result<Vec<hotkeys::Entry>, String> {
    let (assignments, warnings) = keymap::build(&config.shortcuts, &config.keys)?;
    for warning in warnings {
        applog::line(format!("config.toml: {warning}"));
    }
    Ok(assignments
        .into_iter()
        .map(|a| hotkeys::Entry { hotkey: a.hotkey, repeats: a.repeats, name: a.key, bound: a.bound })
        .collect())
}

/// Re-reads config.toml after the key editor saved it.
fn reload_hotkeys(path: &Path) -> Result<(), String> {
    let config = config::load(path)?;
    let entries = hotkey_entries(&config)?;
    applog::line(format!("keys reloaded: {} hotkeys", entries.len()));
    hotkeys::replace(entries);
    Ok(())
}

/// Activates Mixxx's main window: its visible top-level window without an
/// owner (minimized windows are restored).
fn bring_mixxx_to_front(mixxx_pid: u32) {
    unsafe extern "system" fn find(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let wanted = unsafe { &mut *(lparam.0 as *mut (u32, HWND)) };
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == wanted.0
                && IsWindowVisible(hwnd).as_bool()
                && GetWindow(hwnd, GW_OWNER).is_err()
            {
                wanted.1 = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut wanted = (mixxx_pid, HWND::default());
    unsafe {
        let _ = EnumWindows(Some(find), LPARAM(&mut wanted as *mut _ as isize));
    }
    if !wanted.1.is_invalid() {
        editor::bring_to_front(wanted.1);
    }
}

/// Opens the key editor whenever `--open-settings` sets the event.
fn watch_open_editor_requests(ctx: Weak<Context>) {
    let name = HSTRING::from(OPEN_EDITOR_EVENT);
    let Ok(event) = (unsafe { CreateEventW(None, false, false, &name) }) else {
        applog::line("cannot create the key editor event");
        return;
    };
    loop {
        unsafe {
            WaitForSingleObject(event, INFINITE);
        }
        let Some(ctx) = ctx.upgrade() else { return };
        applog::line("key editor requested");
        if let Some(open) = ctx.open_editor.lock().unwrap().as_ref() {
            open();
        }
    }
}

/// Returns the instance mutex, or None if another instance holds it.
fn single_instance() -> Option<HANDLE> {
    let name = HSTRING::from(INSTANCE_MUTEX);
    let handle = unsafe { CreateMutexW(None, true, &name) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return None;
    }
    Some(handle)
}

/// Why Mixxx Access stopped early.
enum Stop {
    /// Something went wrong: spoken as "Mixxx Access error. ...".
    Error(String),
    /// A situation the user can fix, spoken as is.
    Notice(String),
}

impl From<String> for Stop {
    fn from(message: String) -> Stop {
        Stop::Error(message)
    }
}

impl From<&str> for Stop {
    fn from(message: &str) -> Stop {
        Stop::Error(message.to_string())
    }
}

fn run(speech: &Speech) -> Result<(), Stop> {
    let config::Loaded { config, path: config_path, created } = config::load_or_create()?;
    applog::line(format!("Configuration: {}", config_path.display()));
    applog::line(format!("Mixxx: {}", config.general.mixxx_path));
    if created {
        speech.queue("Welcome to Mixxx Access. Your settings file was created.");
    }

    let entries = hotkey_entries(&config)?;

    let plugin_dir = launcher::plugin_dir()
        .ok_or("The Mixxx plugin (plugins\\generic\\mixxxaccess.dll) was not found.")?;
    // The plugin is only loaded into a Mixxx that Mixxx Access starts.
    if mixxxcheck::mixxx_running() {
        return Err(Stop::Notice("Mixxx is running. Please close it first.".into()));
    }
    let mixxx_exe = Path::new(&config.general.mixxx_path);
    applog::line(mixxxcheck::mixxx_description(mixxx_exe));
    if let Some(reason) = mixxxcheck::unsupported_reason(mixxx_exe) {
        return Err(Stop::Notice(reason));
    }

    let token = launcher::random_token();
    speech.queue("Starting Mixxx");
    let child = launcher::launch(&config.general, &plugin_dir, &token)
        .map_err(|e| format!("Cannot start Mixxx at {}: {e}", config.general.mixxx_path))?;
    let mixxx_pid = child.id();
    let child = Arc::new(Mutex::new(child));

    let mixxx_alive_check = {
        let child = child.clone();
        move || matches!(child.lock().unwrap().try_wait(), Ok(None))
    };
    match mixxxcheck::wait_for_plugin(&token, mixxx_alive_check) {
        mixxxcheck::PluginLoad::Loaded => applog::line("plugin loaded"),
        mixxxcheck::PluginLoad::MixxxExited => {
            return Err("Mixxx closed while starting.".into());
        }
        mixxxcheck::PluginLoad::NotLoaded => {
            return Err(Stop::Notice(format!(
                "{} did not load the Mixxx Access plugin, so this Mixxx version is probably \
                 not supported. Mixxx keeps running, without Mixxx Access. \
                 Please check for a Mixxx Access update.",
                mixxxcheck::mixxx_description(mixxx_exe)
            )));
        }
    }

    let (event_tx, event_rx) = mpsc::channel();
    let mixxx_alive = {
        let child = child.clone();
        move || matches!(child.lock().unwrap().try_wait(), Ok(None))
    };
    let client = bridge::Client::connect(
        config.general.port,
        &token,
        Instant::now() + CONNECT_TIMEOUT,
        mixxx_alive,
        event_tx,
    )
    .inspect_err(|_| {
        let status = child.lock().unwrap().try_wait();
        applog::line(format!("connect failed; Mixxx process status: {status:?}"));
    })
    .map_err(|e| e.to_string())?;

    let ctx = Arc::new(Context {
        client,
        speech: speech.clone(),
        current_deck: AtomicU8::new(1),
        announce: AtomicBool::new(true),
        key_help: AtomicBool::new(false),
        quiet_play_until: Mutex::new(Instant::now()),
        quiet_control: Mutex::new(None),
        beatgrid: Arc::default(),
        last_marker: Mutex::new(None),
        open_editor: Mutex::new(None),
        beatmatch_monitor: Mutex::new(None),
    });
    {
        let weak = Arc::downgrade(&ctx);
        let path = config_path.clone();
        let host = Arc::new(editor::Host {
            speech: speech.clone(),
            run: Some(Box::new(move |reference: &str| {
                let (Some(ctx), Some(bound)) = (weak.upgrade(), Bound::function(reference)) else {
                    return;
                };
                // Off the editor's thread: actions wait for Mixxx.
                thread::spawn(move || {
                    if bound.action.needs_mixxx_in_front() {
                        bring_mixxx_to_front(mixxx_pid);
                        thread::sleep(Duration::from_millis(300));
                    }
                    ctx.run("", &bound)
                });
            })),
            reload: Some(Box::new(move || {
                if let Err(e) = reload_hotkeys(&path) {
                    applog::line(format!("error: reloading keys: {e}"));
                }
            })),
        });
        *ctx.open_editor.lock().unwrap() = Some(Box::new(move || editor::open(host.clone())));
        let weak = Arc::downgrade(&ctx);
        thread::Builder::new()
            .name("editor-requests".into())
            .spawn(move || watch_open_editor_requests(weak))
            .expect("spawn editor request watcher");
    }

    let initial = announcer::subscribe(&ctx);
    beatgrid::cleanup_on_start(&ctx.client, 4);
    {
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("announcer".into())
            .spawn(move || announcer::run(ctx, event_rx, initial))
            .expect("spawn announcer");
    }
    {
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("time-warnings".into())
            .spawn(move || announcer::run_time_warnings(ctx))
            .expect("spawn time warnings");
    }

    // Hotkey actions run on a worker so the message loop never blocks on Mixxx.
    let (pressed_tx, pressed_rx) = mpsc::channel::<hotkeys::Pressed>();
    {
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("actions".into())
            .spawn(move || {
                for (key, bound) in pressed_rx {
                    if matches!(bound.action, Action::Hold { .. }) {
                        // A held key keeps its thread busy until released;
                        // other keys must still work (hold cue, press play).
                        let ctx = ctx.clone();
                        thread::spawn(move || ctx.run(&key, &bound));
                    } else {
                        ctx.run(&key, &bound);
                    }
                }
            })
            .expect("spawn action worker");
    }

    // Quit the message loop when Mixxx exits.
    let main_thread = unsafe { GetCurrentThreadId() };
    {
        let child = child.clone();
        thread::Builder::new()
            .name("mixxx-watch".into())
            .spawn(move || {
                loop {
                    if !matches!(child.lock().unwrap().try_wait(), Ok(None)) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
                unsafe {
                    let _ = PostThreadMessageW(main_thread, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            })
            .expect("spawn watcher");
    }

    speech.say("Mixxx Access ready. Deck 1 selected. Control Alt F12 turns key help on or off.");
    {
        // Report taken hotkeys once Mixxx has been focused at least once.
        let speech = speech.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(5));
            let failed = hotkeys::failed();
            if !failed.is_empty() {
                speech.queue(format!(
                    "{} hotkeys are used by another program: {}",
                    failed.len(),
                    failed.join(", ")
                ));
            }
        });
    }

    if let Ok(script) = std::env::var("MIXXXACCESS_TEST_ACTIONS") {
        let pressed = pressed_tx.clone();
        let client = ctx.client.clone();
        thread::spawn(move || run_test_script(&script, &pressed, &client));
    }

    hotkeys::run(entries, mixxx_pid, pressed_tx);
    applog::line("Mixxx closed, Mixxx Access exiting.");
    Ok(())
}
