//! Hotkey actions and their execution against Mixxx controls.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::bridge::{self, Client};
use crate::config::Binding;
use crate::format::{self, Format};
use crate::speech::Speech;

const DEFAULT_GROUP: &str = "[Channel{deck}]";
const HOTCUE_PREVIEW_QUIET: Duration = Duration::from_millis(500);

/// A control address whose group may contain `{deck}`.
#[derive(Debug, Clone)]
pub struct Target {
    group: String,
    control: String,
}

impl Target {
    /// `{deck}` may appear in the group and in the control name
    /// (e.g. "group_[Channel{deck}]_enable" of an effect unit).
    fn resolve(&self, deck: u8) -> (String, String) {
        let deck = deck.to_string();
        (self.group.replace("{deck}", &deck), self.control.replace("{deck}", &deck))
    }
}

#[derive(Debug, Clone)]
pub struct Report {
    target: Target,
    label: String,
    format: Format,
}

#[derive(Debug, Clone, Copy)]
pub enum SayWhat {
    Status,
    Track,
    Time,
    Elapsed,
    Remaining,
    Tempo,
    GridOffset,
    /// The track selected in the library.
    SelectedTrack,
    Hotcues,
    Effects,
}

#[derive(Debug, Clone)]
pub enum Action {
    SelectDeck(u8),
    /// `label` is spoken instead of the control name, e.g. "effect unit 1".
    Toggle { target: Target, label: Option<String> },
    Press { target: Target, report: Option<Report>, confirm: Option<String>, label: Option<String> },
    /// A button held down for as long as the key is (cue preview, nudge,
    /// fast forward, loop roll). `report` is spoken after the release.
    Hold { target: Target, report: Option<Report>, label: Option<String> },
    Set { target: Target, value: f64, label: Option<String>, confirm: Option<String> },
    Adjust { target: Target, step: f64, label: String, format: Format },
    Say(SayWhat),
    SayControl(Report),
    StopSpeech,
    ToggleAnnounce,
    DumpWidgets,
    KeyHelp,
    /// Beat grid editing (see beatgrid.rs).
    BeatgridClicks,
    BeatgridMove(i32),
    BeatgridTap,
    /// Library, markers, samplers (see features.rs).
    PreviewToggle,
    Marker { control: String, position: String, label: String },
    /// Clears the marker last set or jumped to with a marker key.
    ClearMarker,
    /// Next/previous effect in an effect slot; the new effect is spoken.
    ChangeEffect { target: Target, label: Option<String> },
    StopSamplers,
    /// Compare the current deck's tempo and beats with the deck it is mixed against.
    Beatmatch,
    /// Repeat that comparison until the beats are in sync (on / off).
    BeatmatchMonitor,
    KeyEditor,
}

/// An action as bound to a key: a catalog function (possibly tied to one
/// deck) or a custom [[keys]] entry.
#[derive(Debug, Clone)]
pub struct Bound {
    pub action: Action,
    /// Fixed deck for "id@deckN"; None acts on the current deck.
    pub deck: Option<u8>,
    /// What key help says the key does.
    pub name: String,
}

impl Bound {
    pub fn function(reference: &str) -> Option<Bound> {
        let (function, deck) = crate::catalog::resolve(reference)?;
        Some(Bound {
            action: function.action.clone(),
            deck,
            name: crate::catalog::display_name(function, deck),
        })
    }

    pub fn custom(binding: &Binding) -> Result<Bound, String> {
        let action = Action::from_binding(binding)?;
        Ok(Bound { name: action.describe(), action, deck: None })
    }
}

impl Action {
    pub fn from_binding(b: &Binding) -> Result<Action, String> {
        let target = || -> Result<Target, String> {
            let control = b
                .control
                .clone()
                .ok_or_else(|| format!("'{}': action '{}' needs 'control'", b.key, b.action))?;
            Ok(Target {
                group: b.group.clone().unwrap_or_else(|| DEFAULT_GROUP.to_string()),
                control,
            })
        };
        let format_or = |name: &Option<String>, default: Format| -> Result<Format, String> {
            match name {
                None => Ok(default),
                Some(name) => Format::parse(name)
                    .ok_or_else(|| format!("'{}': unknown format '{name}'", b.key)),
            }
        };

        let report = || -> Result<Option<Report>, String> {
            let Some(control) = &b.report else { return Ok(None) };
            Ok(Some(Report {
                target: Target {
                    group: b.group.clone().unwrap_or_else(|| DEFAULT_GROUP.to_string()),
                    control: control.clone(),
                },
                label: b.report_label.clone().unwrap_or_else(|| control.clone()),
                format: format_or(&b.report_format, Format::Number)?,
            }))
        };

        Ok(match b.action.as_str() {
            "select_deck" => {
                let deck = b.deck.ok_or_else(|| format!("'{}': select_deck needs 'deck'", b.key))?;
                Action::SelectDeck(deck)
            }
            "toggle" => Action::Toggle { target: target()?, label: b.label.clone() },
            "press" => Action::Press {
                target: target()?,
                report: report()?,
                confirm: b.confirm.clone(),
                label: b.label.clone(),
            },
            "hold" => Action::Hold { target: target()?, report: report()?, label: b.label.clone() },
            "set" => {
                let value = b.value.ok_or_else(|| format!("'{}': set needs 'value'", b.key))?;
                Action::Set { target: target()?, value, label: b.label.clone(), confirm: b.confirm.clone() }
            }
            "adjust" => {
                let step = b.step.ok_or_else(|| format!("'{}': adjust needs 'step'", b.key))?;
                let target = target()?;
                Action::Adjust {
                    label: b.label.clone().unwrap_or_else(|| target.control.clone()),
                    format: format_or(&b.format, Format::Percent)?,
                    target,
                    step,
                }
            }
            "say" => Action::Say(match b.what.as_deref() {
                Some("status") => SayWhat::Status,
                Some("track") => SayWhat::Track,
                Some("time") => SayWhat::Time,
                Some("elapsed") => SayWhat::Elapsed,
                Some("remaining") => SayWhat::Remaining,
                Some("tempo") => SayWhat::Tempo,
                Some("grid_offset") => SayWhat::GridOffset,
                Some("selected_track") => SayWhat::SelectedTrack,
                Some("hotcues") => SayWhat::Hotcues,
                Some("effects") => SayWhat::Effects,
                other => return Err(format!("'{}': unknown say 'what': {other:?}", b.key)),
            }),
            "say_control" => {
                let target = target()?;
                Action::SayControl(Report {
                    label: b.label.clone().unwrap_or_else(|| target.control.clone()),
                    format: format_or(&b.format, Format::Number)?,
                    target,
                })
            }
            "stop_speech" => Action::StopSpeech,
            "toggle_announce" => Action::ToggleAnnounce,
            "dump_widgets" => Action::DumpWidgets,
            "key_help" => Action::KeyHelp,
            "beatgrid_clicks" => Action::BeatgridClicks,
            "beatgrid_move" => {
                let step = b.step.ok_or_else(|| format!("'{}': beatgrid_move needs 'step'", b.key))?;
                Action::BeatgridMove(step.round() as i32)
            }
            "beatgrid_tap" => Action::BeatgridTap,
            "preview" => Action::PreviewToggle,
            "marker" => {
                let missing = |field: &str| format!("'{}': marker needs '{field}'", b.key);
                Action::Marker {
                    control: b.control.clone().ok_or_else(|| missing("control"))?,
                    position: b.report.clone().ok_or_else(|| missing("report"))?,
                    label: b.label.clone().ok_or_else(|| missing("label"))?,
                }
            }
            "clear_marker" => Action::ClearMarker,
            "change_effect" => Action::ChangeEffect { target: target()?, label: b.label.clone() },
            "stop_samplers" => Action::StopSamplers,
            "beatmatch" => Action::Beatmatch,
            "beatmatch_monitor" => Action::BeatmatchMonitor,
            "key_editor" => Action::KeyEditor,
            other => return Err(format!("'{}': unknown action '{other}'", b.key)),
        })
    }

    /// Whether the action works on a deck (the current one, or a fixed one
    /// for "id@deckN" keys).
    pub fn uses_deck(&self) -> bool {
        let has_deck = |t: &Target| t.group.contains("{deck}") || t.control.contains("{deck}");
        match self {
            Action::Toggle { target, .. }
            | Action::Press { target, .. }
            | Action::Hold { target, .. }
            | Action::Set { target, .. }
            | Action::Adjust { target, .. }
            | Action::ChangeEffect { target, .. } => has_deck(target),
            Action::SayControl(report) => has_deck(&report.target),
            Action::Say(what) => !matches!(what, SayWhat::SelectedTrack | SayWhat::Effects),
            Action::BeatgridClicks
            | Action::BeatgridMove(_)
            | Action::BeatgridTap
            | Action::Beatmatch
            | Action::BeatmatchMonitor
            | Action::Marker { .. } => true,
            _ => false,
        }
    }

    /// Whether Mixxx must be the active window for the action to work: Mixxx
    /// ignores library focus requests otherwise (librarycontrol.cpp). Matters
    /// when the key editor runs a function, since the editor is in front.
    pub fn needs_mixxx_in_front(&self) -> bool {
        matches!(self, Action::Set { target, .. }
            if target.group == "[Library]" && target.control == "focused_widget")
    }

    /// Whether holding the key should repeat the action (knobs yes, toggles no).
    pub fn repeats(&self) -> bool {
        matches!(self, Action::Adjust { .. } | Action::BeatgridMove(_))
    }

    /// What the key does, spoken in key help mode.
    pub fn describe(&self) -> String {
        // "...on the current deck", "...on deck 2"; left out when the text
        // already names the deck ("load the selected track to deck 1").
        let with_deck = |text: String, target: &Target| -> String {
            let note = if target.group.contains("{deck}") {
                " on the current deck".to_string()
            } else if target.control.contains("{deck}") {
                " for the current deck".to_string()
            } else if let Some(n) = target.group.strip_prefix("[Channel").and_then(|r| r.strip_suffix(']')) {
                if text.contains(&format!("deck {n}")) { String::new() } else { format!(" on deck {n}") }
            } else if let Some(n) = target.group.strip_prefix("[Sampler").and_then(|r| r.strip_suffix(']')) {
                if text.contains(&format!("sampler {n}")) { String::new() } else { format!(", sampler {n}") }
            } else {
                String::new()
            };
            text + &note
        };
        match self {
            Action::SelectDeck(n) => format!("select deck {n}"),
            Action::Toggle { target, label } => with_deck(
                format!("{} on or off", label.clone().unwrap_or_else(|| friendly(&target.control))),
                target,
            ),
            Action::Press { target, label, .. } => {
                with_deck(label.clone().unwrap_or_else(|| friendly(&target.control)), target)
            }
            Action::Hold { target, label, .. } => with_deck(
                label.clone().unwrap_or_else(|| format!("{} while held", friendly(&target.control))),
                target,
            ),
            Action::ChangeEffect { target, label } => {
                with_deck(label.clone().unwrap_or_else(|| friendly(&target.control)), target)
            }
            Action::Set { target, value, label, .. } => match label {
                Some(label) => with_deck(label.clone(), target),
                None => with_deck(
                    format!("set {} to {}", friendly(&target.control), format::number(*value)),
                    target,
                ),
            },
            Action::Adjust { target, step, label, format } => {
                let direction = match (*format, *step > 0.0) {
                    (Format::Balance, true) => "right",
                    (Format::Balance, false) => "left",
                    (Format::CueMain, true) => "toward main",
                    (Format::CueMain, false) => "toward cue",
                    (_, true) => "up",
                    (_, false) => "down",
                };
                with_deck(format!("{label} {direction}"), target)
            }
            Action::Say(SayWhat::Status) => "say deck status".into(),
            Action::Say(SayWhat::Track) => "say track title and artist".into(),
            Action::Say(SayWhat::Time) => "say the elapsed and total time".into(),
            Action::Say(SayWhat::Elapsed) => "say elapsed time".into(),
            Action::Say(SayWhat::Remaining) => "say remaining time".into(),
            Action::Say(SayWhat::Tempo) => "say tempo and key".into(),
            Action::Say(SayWhat::GridOffset) => {
                "say how far the playhead is from the beat grid on the current deck".into()
            }
            Action::BeatgridClicks => "beat grid clicks on or off for the current deck".into(),
            Action::BeatgridMove(steps) => format!(
                "move the beat grid {} milliseconds {} on the current deck",
                steps.abs() * crate::beatgrid::MOVE_STEP_MS,
                if *steps > 0 { "later" } else { "earlier" }
            ),
            Action::BeatgridTap => "tap the tempo of the current deck".into(),
            Action::Say(SayWhat::SelectedTrack) => "say the track selected in the library".into(),
            Action::Say(SayWhat::Hotcues) => "say the hotcues of the current deck".into(),
            Action::Say(SayWhat::Effects) => "say what is in the effect units".into(),
            Action::PreviewToggle => "preview the selected library track, or stop the preview".into(),
            Action::Marker { label, .. } => format!("{label} on the current deck"),
            Action::ClearMarker => "clear the marker last set or jumped to".into(),
            Action::StopSamplers => "stop all samplers".into(),
            Action::Beatmatch => "compare the tempo and beats of the current deck with the other deck".into(),
            Action::BeatmatchMonitor => "beatmatch monitor on or off for the current deck".into(),
            Action::SayControl(report) if report.label.is_empty() => format!("say {}", report.target.control),
            Action::SayControl(report) => format!("say {}", report.label),
            Action::StopSpeech => "stop speech".into(),
            Action::ToggleAnnounce => "announcements on or off".into(),
            Action::DumpWidgets => "write the Mixxx widget list to the plugin log".into(),
            Action::KeyHelp => "key help on or off".into(),
            Action::KeyEditor => "open the key editor".into(),
        }
    }
}

/// `hotcue_3_activate` -> 3
fn hotcue_activate_number(key: &str) -> Option<u8> {
    key.strip_prefix("hotcue_")?.strip_suffix("_activate")?.parse().ok()
}

/// Spoken name of a Mixxx control, e.g. "pfl" -> "headphones".
fn friendly(control: &str) -> String {
    let name = match control {
        "play" => "play",
        "cue_default" => "cue",
        "rate_temp_down" => "nudge slower",
        "rate_temp_up" => "nudge faster",
        "back" => "fast rewind",
        "fwd" => "fast forward",
        "beatlooproll_activate" => "loop roll",
        "reverseroll" => "reverse roll",
        "beatjump_size_double" => "double the beat jump size",
        "beatjump_size_halve" => "halve the beat jump size",
        "sync_enabled" => "sync",
        "keylock" => "key lock",
        "pfl" => "headphones",
        "LoadSelectedTrack" => "load selected track",
        "eject" => "eject",
        "beatjump_backward" => "beat jump back",
        "beatjump_forward" => "beat jump forward",
        "beatloop_activate" => "loop",
        "reloop_toggle" => "reloop",
        "loop_double" => "double loop size",
        "loop_halve" => "halve loop size",
        "rate_perm_up_small" => "tempo up",
        "rate_perm_down_small" => "tempo down",
        "bpmlock" => "grid lock",
        "beats_translate_curpos" => "set a beat at the current position",
        "beats_undo_adjustment" => "undo the last beat grid change",
        "beats_adjust_faster" => "beat grid tempo faster",
        "beats_adjust_slower" => "beat grid tempo slower",
        "beats_set_halve" => "halve the BPM",
        "beats_set_double" => "double the BPM",
        "quantize" => "quantize",
        "slip_enabled" => "slip mode",
        "pitch_up" => "key up",
        "pitch_down" => "key down",
        "reset_key" => "reset the key",
        "sync_key" => "match the key to the other deck",
        "rate_set_zero" => "reset the tempo",
        "cue_gotoandplay" => "play from the start",
        "toggle_recording" => "recording",
        "talkover" => "microphone",
        "AutoDjAddBottom" => "add the selected track to the Auto DJ queue",
        "fade_now" => "Auto DJ: fade to the next track now",
        "skip_next" => "Auto DJ: skip the next track",
        other => {
            if let Some(n) = other.strip_prefix("hotcue_").and_then(|r| r.strip_suffix("_activate")) {
                return format!("hotcue {n}, set or jump");
            }
            if let Some(n) = other.strip_prefix("hotcue_").and_then(|r| r.strip_suffix("_clear")) {
                return format!("clear hotcue {n}");
            }
            return other.replace('_', " ");
        }
    };
    name.to_string()
}

/// Shared state between hotkeys and the announcer.
pub struct Context {
    pub client: Arc<Client>,
    pub speech: Speech,
    pub current_deck: AtomicU8,
    pub announce: AtomicBool,
    /// While on, hotkeys describe themselves instead of acting.
    pub key_help: AtomicBool,
    /// Until when play/pause changes are not announced: pressing a hotcue on
    /// a paused deck makes Mixxx preview it (play while held, then pause).
    pub quiet_play_until: Mutex<Instant>,
    /// A control whose toggle Mixxx refused, and until when the announcer
    /// ignores it: Mixxx switches it back at once (Auto DJ with an empty
    /// queue), and "on, could not be switched on, off" would be confusing.
    pub quiet_control: Mutex<Option<(String, String, Instant)>>,
    pub beatgrid: Arc<crate::beatgrid::Shared>,
    /// The marker last set or jumped to, for "clear marker".
    pub last_marker: Mutex<Option<crate::features::LastMarker>>,
    /// Opens the key editor (set by main, which owns the Arc<Context>).
    pub open_editor: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// The running beatmatch monitor's flag; clearing it stops the monitor.
    pub beatmatch_monitor: Mutex<Option<Arc<AtomicBool>>>,
}

impl Context {
    pub fn deck(&self) -> u8 {
        self.current_deck.load(Ordering::Relaxed)
    }

    /// Whether the announcer should leave this control's changes alone.
    pub fn is_quiet(&self, group: &str, key: &str) -> bool {
        self.quiet_control
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(g, k, until)| g == group && k == key && Instant::now() < *until)
    }

    /// Runs the action bound to `key` (e.g. "ctrl+alt+p"), or describes it
    /// in key help mode. `key` is empty when the key editor runs a function.
    pub fn run(&self, key: &str, bound: &Bound) {
        let action = &bound.action;
        if self.key_help.load(Ordering::Relaxed) && !matches!(action, Action::KeyHelp) && !key.is_empty() {
            let key = crate::keylist::pretty_key(key).replace('+', " ");
            self.speech.say_msg(crate::msg!("key_help_key", key = key, name = bound.name));
            return;
        }
        let deck = bound.deck.unwrap_or_else(|| self.deck());
        let result = match action {
            Action::Hold { target, report, .. } => self.hold(key, target, report.as_ref(), deck),
            _ => self.try_run(action, deck),
        };
        if let Err(e) = result {
            self.speech.say_msg(crate::msg!("key_error", message = e));
        }
    }

    fn try_run(&self, action: &Action, deck: u8) -> bridge::Result<()> {
        let client = &self.client;
        match action {
            Action::SelectDeck(n) => {
                self.current_deck.store(*n, Ordering::Relaxed);
                let loaded = client.get(&format!("[Channel{n}]"), "track_loaded")? != 0.0;
                self.speech.say_msg(if loaded {
                    crate::msg!("deck_selected", deck = n, track = self.track_summary(*n).unwrap_or_default())
                } else {
                    crate::msg!("deck_selected_empty", deck = n)
                });
            }
            Action::Toggle { target, label } => {
                let (group, key) = target.resolve(deck);
                let key = key.as_str();
                let current = client.get(&group, key)?;
                let wanted_on = current == 0.0;
                let name = label.clone().unwrap_or_else(|| friendly(key));
                // Mixxx refuses play on an empty deck; say why, once.
                if wanted_on && key == "play" && client.get(&group, "track_loaded")? == 0.0 {
                    let text = match group.strip_prefix("[Channel").and_then(|r| r.strip_suffix(']')).and_then(|n| n.parse::<u8>().ok()) {
                        Some(n) => crate::announcer::on_deck(self, n, crate::msg!("deck_no_track")),
                        None => {
                            let n = group.trim_matches(['[', ']']).trim_start_matches("Sampler").to_string();
                            crate::msg!("sampler_empty", n = n)
                        }
                    };
                    self.speech.say_msg(text);
                    return Ok(());
                }
                if wanted_on && cannot_switch_on(client, &group, key) {
                    self.speech.say_msg(crate::msg!("microphone_no_input", name = name));
                    return Ok(());
                }
                client.set(&group, key, if wanted_on { 1.0 } else { 0.0 })?;
                // Mixxx may refuse (e.g. Auto DJ without queued tracks): check.
                thread::sleep(Duration::from_millis(150));
                let now_on = client.get(&group, key)? != 0.0;
                if now_on != wanted_on {
                    // The announcer may still get the switch back; this says it all.
                    *self.quiet_control.lock().unwrap() =
                        Some((group.clone(), key.to_string(), Instant::now() + REFUSED_QUIET));
                    self.speech.say_msg(if group == "[AutoDJ]" && key == "enabled" && wanted_on {
                        crate::msg!("autodj_refused")
                    } else if wanted_on {
                        crate::msg!("key_refused_on", name = name)
                    } else {
                        crate::msg!("key_refused_off", name = name)
                    });
                } else if !crate::announcer::is_announced(&group, key)
                    || !self.announce.load(Ordering::Relaxed)
                {
                    // Watched controls are announced by the announcer; speak
                    // the rest here so every toggle gets feedback.
                    self.speech.say_msg(if now_on { crate::msg!("key_on", name = name) } else { crate::msg!("key_off", name = name) });
                }
            }
            Action::Press { target, report, confirm, .. } => {
                let (group, key) = target.resolve(deck);
                let key = key.as_str();
                // Mixxx adds nothing without a selected track, silently.
                if group == "[Library]" && key.starts_with("AutoDjAdd") && client.selected_track().map_or(true, |t| t.selected == 0)
                {
                    self.speech.say_msg(crate::msg!("library_no_selection"));
                    return Ok(());
                }
                // Mixxx ignores play on an empty sampler without a sound.
                if let Some(n) = group.strip_prefix("[Sampler").and_then(|r| r.strip_suffix(']'))
                    && client.get(&group, "track_loaded")? == 0.0
                {
                    self.speech.say_msg(crate::msg!("sampler_empty", n = n));
                    return Ok(());
                }
                // Pressing a set hotcue jumps to it. Setting a new one is
                // announced from hotcue_N_status, so only jumps are spoken here.
                let jump_to = match hotcue_activate_number(key) {
                    Some(n) => {
                        let status = client.get(&group, &format!("hotcue_{n}_status"))?;
                        (status != 0.0).then_some(n)
                    }
                    None => None,
                };
                if hotcue_activate_number(key).is_some() {
                    *self.quiet_play_until.lock().unwrap() = Instant::now() + HOTCUE_PREVIEW_QUIET;
                }
                client.set(&group, key, 1.0)?;
                thread::sleep(Duration::from_millis(30));
                client.set(&group, key, 0.0)?;
                if let Some(n) = jump_to {
                    thread::sleep(Duration::from_millis(50));
                    let elapsed = client.get(&group, "time_elapsed")?;
                    let text = crate::msg!("deck_hotcue_jump", n = n, time = format::time(elapsed));
                    self.speech.say_msg(crate::announcer::on_deck(self, deck, text));
                }
                if let Some(report) = report {
                    // Give Mixxx's engine a moment to apply the change.
                    thread::sleep(Duration::from_millis(50));
                    self.say_report(report, deck)?;
                } else if let Some(text) = confirm {
                    self.speech.say(text.as_str());
                }
            }
            Action::Set { target, value, confirm, .. } => {
                let (group, key) = target.resolve(deck);
                let key = key.as_str();
                client.set(&group, key, *value)?;
                if let Some(text) = confirm {
                    self.speech.say(text.as_str());
                }
            }
            Action::Hold { .. } => unreachable!("held keys run through Context::hold"),
            Action::KeyEditor => {
                if let Some(open) = self.open_editor.lock().unwrap().as_ref() {
                    open();
                }
            }
            Action::Adjust { target, step, label, format } => {
                let (group, key) = target.resolve(deck);
                let key = key.as_str();
                let current = client.get_parameter(&group, key)?;
                let new = client.set_parameter(&group, key, (current + step).clamp(0.0, 1.0))?;
                self.speech.say_msg(crate::msg!("key_value", label = label, value = format.speak(new)));
            }
            Action::Say(what) => self.say(*what, deck)?,
            Action::SayControl(report) => self.say_report(report, deck)?,
            Action::StopSpeech => self.speech.stop(),
            Action::ToggleAnnounce => {
                let enabled = !self.announce.fetch_xor(true, Ordering::Relaxed);
                self.speech.say_msg(if enabled { crate::msg!("announcements_on") } else { crate::msg!("announcements_off") });
            }
            Action::BeatgridClicks => crate::beatgrid::toggle_clicks(self, deck)?,
            Action::BeatgridMove(steps) => crate::beatgrid::move_grid(self, deck, *steps)?,
            Action::BeatgridTap => crate::beatgrid::tap(self, deck)?,
            Action::PreviewToggle => crate::features::preview_toggle(self)?,
            Action::Marker { control, position, label } => {
                crate::features::marker(self, deck, control, position, label)?
            }
            Action::ClearMarker => crate::features::clear_marker(self)?,
            Action::ChangeEffect { target, .. } => {
                let (group, key) = target.resolve(deck);
                crate::features::change_effect(self, &group, &key)?
            }
            Action::StopSamplers => crate::features::stop_samplers(self)?,
            Action::Beatmatch => crate::beatmatch::say(self, deck)?,
            Action::BeatmatchMonitor => crate::beatmatch::toggle_monitor(self, deck)?,
            Action::KeyHelp => {
                let enabled = !self.key_help.fetch_xor(true, Ordering::Relaxed);
                self.speech.say_msg(if enabled { crate::msg!("key_help_on") } else { crate::msg!("key_help_off") });
            }
            Action::DumpWidgets => {
                let count = client.dump_widgets()?;
                self.speech.say_msg(crate::msg!("widgets_written", count = count));
            }
        }
        Ok(())
    }

    /// Holds a button down until `key` is released. Polls the physical key
    /// state: hotkeys only report the press. The test runner presses no
    /// keys, so there the hold is a short press.
    fn hold(&self, key: &str, target: &Target, report: Option<&Report>, deck: u8) -> bridge::Result<()> {
        let (group, control) = target.resolve(deck);
        let vk = crate::keys::parse(key).map(|k| k.vk).ok();
        let started = Instant::now();
        // A loop roll is a momentary effect: "loop 4 beats, loop off" around
        // every roll would be noise.
        let roll = control.starts_with("beatlooproll");
        let quiet = |until| *self.quiet_control.lock().unwrap() = Some((group.clone(), "loop_enabled".to_string(), until));
        if roll {
            quiet(started + MAX_HOLD + Duration::from_secs(1));
        }
        self.client.set(&group, &control, 1.0)?;
        thread::sleep(Duration::from_millis(30));
        while vk.is_some_and(key_down) && started.elapsed() < MAX_HOLD {
            thread::sleep(Duration::from_millis(15));
        }
        // A button left down would keep fast-forwarding: retry the release.
        let mut released = self.client.set(&group, &control, 0.0);
        for _ in 0..3 {
            if released.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(200));
            released = self.client.set(&group, &control, 0.0);
        }
        if roll {
            quiet(Instant::now() + ROLL_QUIET);
        }
        released?;
        if let Some(report) = report {
            thread::sleep(Duration::from_millis(50));
            self.say_report(report, deck)?;
        }
        Ok(())
    }

    fn say_report(&self, report: &Report, deck: u8) -> bridge::Result<()> {
        let (group, key) = report.target.resolve(deck);
        let key = key.as_str();
        let value = if report.format.uses_parameter() {
            self.client.get_parameter(&group, key)?
        } else {
            self.client.get(&group, key)?
        };
        let value = report.format.speak(value);
        self.speech.say_msg(crate::msg!("key_value", label = report.label, value = value));
        Ok(())
    }

    fn say(&self, what: SayWhat, deck: u8) -> bridge::Result<()> {
        // These don't depend on the current deck having a track.
        match what {
            SayWhat::SelectedTrack => return crate::features::say_selected_track(self),
            SayWhat::Effects => return crate::features::say_effects(self),
            _ => {}
        }
        let group = format!("[Channel{deck}]");
        let client = &self.client;
        let loaded = client.get(&group, "track_loaded")? != 0.0;
        if !loaded {
            self.speech.say_msg(crate::announcer::on_deck(self, deck, crate::msg!("deck_empty")));
            return Ok(());
        }
        let text = match what {
            SayWhat::GridOffset => return crate::beatgrid::say_offset(self, deck),
            SayWhat::Hotcues => return crate::features::say_hotcues(self, deck),
            SayWhat::SelectedTrack | SayWhat::Effects => unreachable!("handled above"),
            SayWhat::Status => {
                let playing = client.get(&group, "play")? != 0.0;
                let remaining = client.get(&group, "time_remaining")?;
                let bpm = client.get(&group, "visual_bpm")?;
                let key = client.get(&group, "visual_key")?;
                let (remaining, bpm, key) = (format::time(remaining), format::bpm(bpm), format::key(key));
                let status = if playing {
                    crate::msg!("info_status_playing", remaining = remaining, bpm = bpm, key = key)
                } else {
                    crate::msg!("info_status_paused", remaining = remaining, bpm = bpm, key = key)
                };
                crate::announcer::on_deck(self, deck, status)
            }
            SayWhat::Track => self
                .track_summary(deck)
                .filter(|s| !s.is_empty())
                .or_else(|| crate::msg!("info_no_track_info")),
            SayWhat::Time => {
                let elapsed = client.get(&group, "time_elapsed")?;
                let remaining = client.get(&group, "time_remaining")?;
                // "0:20 of 1:20": elapsed of the whole track.
                crate::msg!("info_elapsed_total", elapsed = format::time(elapsed), total = format::time(elapsed + remaining))
            }
            SayWhat::Elapsed => crate::msg!("info_elapsed", time = format::time(client.get(&group, "time_elapsed")?)),
            SayWhat::Remaining => crate::msg!("info_remaining", time = format::time(client.get(&group, "time_remaining")?)),
            SayWhat::Tempo => {
                let bpm = client.get(&group, "visual_bpm")?;
                let key = client.get(&group, "visual_key")?;
                crate::msg!("info_tempo", bpm = format::bpm(bpm), key = format::key(key))
            }
        };
        self.speech.say_msg(text);
        Ok(())
    }

    /// "Title. Artist" (or whatever track labels the skin shows for the deck).
    /// Durations ("4:05") are left out; time has its own hotkey.
    pub fn track_summary(&self, deck: u8) -> Option<String> {
        let labels = self.client.deck_info(deck).ok()?;
        let mut texts: Vec<String> = labels
            .into_iter()
            .map(|(_, text)| text)
            .filter(|text| !is_duration(text))
            .collect();
        // Skins elide long titles ("Very long ti…"). The track just loaded is
        // usually the one selected in the library, which has the full text.
        if texts.iter().any(|text| elided_prefix(text).is_some())
            && let Ok(track) = self.client.selected_track()
        {
            let full: Vec<&str> = ["title", "artist", "album"]
                .iter()
                .filter_map(|id| track.fields.get(*id).map(String::as_str))
                .collect();
            for text in &mut texts {
                *text = unelide(text, &full);
            }
        }
        Some(texts.join(". "))
    }
}

/// The visible part of an elided label text, if it is elided.
fn elided_prefix(text: &str) -> Option<&str> {
    text.strip_suffix('…')
        .or_else(|| text.strip_suffix("..."))
        .map(str::trim_end)
        .filter(|prefix| !prefix.is_empty())
}

/// Replaces an elided text by the first candidate it abbreviates.
fn unelide(text: &str, candidates: &[&str]) -> String {
    match elided_prefix(text) {
        Some(prefix) => candidates
            .iter()
            .find(|full| full.len() > prefix.len() && full.starts_with(prefix))
            .map_or_else(|| text.to_string(), |full| full.to_string()),
        None => text.to_string(),
    }
}

/// A held button is released after this long even if the key seems still down.
const MAX_HOLD: Duration = Duration::from_secs(30);
/// After a loop roll is released, its "loop off" still arrives.
const ROLL_QUIET: Duration = Duration::from_millis(500);

fn key_down(vk: u32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    (unsafe { GetAsyncKeyState(vk as i32) } as u16) & 0x8000 != 0
}

/// How long the announcer ignores a control after a refused toggle.
const REFUSED_QUIET: Duration = Duration::from_millis(1000);

/// Whether a control can't be switched on because no input is set up for
/// it, checked before Mixxx would answer with a modal dialog.
fn cannot_switch_on(client: &Client, group: &str, key: &str) -> bool {
    let needs_input = (group.starts_with("[Microphone") && key == "talkover")
        || (group.starts_with("[Auxiliary") && key == "main_mix");
    needs_input && client.get(group, "input_configured").is_ok_and(|v| v == 0.0)
}

fn is_duration(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '.')
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elided_labels_get_full_text() {
        let full = ["A Very Long Title (Extended Mix)", "Some Artist"];
        assert_eq!(unelide("A Very Long Ti…", &full), "A Very Long Title (Extended Mix)");
        assert_eq!(unelide("Some Art...", &full), "Some Artist");
        assert_eq!(unelide("Other…", &full), "Other…");
        assert_eq!(unelide("Some Artist", &full), "Some Artist");
        assert_eq!(unelide("…", &full), "…");
    }

    #[test]
    fn custom_key_descriptions_read_well() {
        let describe = |toml_text: &str| {
            let binding: Binding = toml::from_str(toml_text).unwrap();
            Action::from_binding(&binding).unwrap().describe()
        };
        assert_eq!(
            describe("key = 'x'\naction = 'press'\ngroup = '[Channel1]'\ncontrol = 'LoadSelectedTrack'\nlabel = 'load the selected track to deck 1'"),
            "load the selected track to deck 1"
        );
        assert_eq!(
            describe("key = 'x'\naction = 'toggle'\ngroup = '[EffectRack1_EffectUnit1]'\ncontrol = 'group_[Channel{deck}]_enable'\nlabel = 'effect unit 1'"),
            "effect unit 1 on or off for the current deck"
        );
        assert_eq!(describe("key = 'x'\naction = 'toggle'\ncontrol = 'play'"), "play on or off on the current deck");
        assert_eq!(
            describe("key = 'x'\naction = 'press'\ngroup = '[Sampler1]'\ncontrol = 'cue_gotoandplay'"),
            "play from the start, sampler 1"
        );
    }

    #[test]
    fn bound_functions_name_their_deck() {
        let bound = Bound::function("play@deck2").unwrap();
        assert_eq!(bound.deck, Some(2));
        assert_eq!(bound.name, "Play / pause, deck 2");
        assert_eq!(Bound::function("play").unwrap().deck, None);
        assert!(Bound::function("nonsense").is_none());
    }

    #[test]
    fn parses_hotcue_activate_keys() {
        assert_eq!(hotcue_activate_number("hotcue_4_activate"), Some(4));
        assert_eq!(hotcue_activate_number("hotcue_4_clear"), None);
    }

    #[test]
    fn detects_durations() {
        assert!(is_duration("4:05"));
        assert!(is_duration("1:02:03.5"));
        assert!(!is_duration("Mixxx Access Test Tone"));
        assert!(!is_duration(""));
    }

    #[test]
    fn deck_placeholder_resolves() {
        let target = Target {
            group: "[EqualizerRack1_[Channel{deck}]_Effect1]".into(),
            control: "parameter1".into(),
        };
        assert_eq!(target.resolve(2).0, "[EqualizerRack1_[Channel2]_Effect1]");
        let unit = Target {
            group: "[EffectRack1_EffectUnit1]".into(),
            control: "group_[Channel{deck}]_enable".into(),
        };
        assert_eq!(unit.resolve(3).1, "group_[Channel3]_enable");
    }
}
