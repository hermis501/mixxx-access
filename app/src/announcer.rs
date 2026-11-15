//! Speaks changes happening in Mixxx: play/pause, sync, loops, hotcues, track
//! loading, time warnings, clipping, samplers, Auto DJ, recording, live
//! broadcasting and the microphone. Changes made by Mixxx Access hotkeys
//! arrive here too, which is how toggles get their spoken confirmation.
//!
//! Messages about the selected deck leave out "Deck N"; other decks are named.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::actions::Context;
use crate::bridge::Event;

/// Per-deck controls the announcer watches.
const WATCHED: &[&str] = &[
    "play",
    "sync_enabled",
    "pfl",
    "keylock",
    "loop_enabled",
    "track_loaded",
    "peak_indicator",
];

/// Controls outside the decks.
const GLOBAL_WATCHED: &[(&str, &str)] = &[
    ("[AutoDJ]", "enabled"),
    ("[Recording]", "status"),
    ("[Shoutcast]", "enabled"),
    ("[Shoutcast]", "status"),
    ("[Microphone]", "talkover"),
    ("[Main]", "peak_indicator"),
];

/// Hotcues whose set/cleared state is announced (`hotcue_N_status`).
const HOTCUES: u8 = 16;
const HOTCUE_SETTLE: Duration = Duration::from_millis(150);
/// Clipping is announced again only after this long without any.
const CLIPPING_CLEAN: Duration = Duration::from_secs(30);
/// "One minute left" when a playing deck's remaining time drops below this.
const MINUTE_WARNING_SECONDS: f64 = 60.0;
/// A warning can come again once the remaining time is this much above the
/// point where it was said: the DJ jumped back, or loaded another track.
/// Large enough that a loop near the end doesn't repeat it with every pass.
const WARNING_REARM_SECONDS: f64 = 20.0;
const TIME_POLL: Duration = Duration::from_secs(1);

// Mixxx's [Recording],status values (recording/defs_recording.h).
const RECORDING_OFF: f64 = 0.0;
const RECORDING_ON: f64 = 2.0;
// Mixxx's [Shoutcast],status values (broadcast/defs_broadcast.h).
const BROADCAST_CONNECTED: f64 = 2.0;
const BROADCAST_FAILURE: f64 = 3.0;

pub fn is_announced(group: &str, key: &str) -> bool {
    if deck_number(group).is_some() {
        return WATCHED.contains(&key) || hotcue_status_number(key).is_some();
    }
    if sampler_number(group).is_some() {
        return key == "play";
    }
    GLOBAL_WATCHED.contains(&(group, key))
}

/// "Playing" for the selected deck, "Deck 2 playing" for another one.
pub fn on_deck(ctx: &Context, deck: u8, text: &str) -> String {
    deck_phrase(ctx.deck(), deck, " ", text)
}

fn deck_phrase(current: u8, deck: u8, separator: &str, text: &str) -> String {
    if deck == current { capitalize(text) } else { format!("Deck {deck}{separator}{text}") }
}

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `hotcue_3_status` -> 3
fn hotcue_status_number(key: &str) -> Option<u8> {
    key.strip_prefix("hotcue_")?.strip_suffix("_status")?.parse().ok()
}

/// Number of decks Mixxx has (2 or 4, changes with the skin's 4-deck mode).
const NUM_DECKS: (&str, &str) = ("[App]", "num_decks");
/// Used if Mixxx doesn't report a deck count.
const FALLBACK_DECKS: u8 = 4;

type Values = HashMap<(String, String), f64>;

fn watch(ctx: &Context, group: &str, key: &str, last: &mut Values) {
    if let Err(e) = ctx.client.watch(group, key) {
        crate::applog::line(format!("watch failed: {e}"));
        return;
    }
    if let Ok(value) = ctx.client.get(group, key) {
        last.insert((group.to_string(), key.to_string()), value);
    }
}

/// Subscribes to the watched controls of every deck and sampler Mixxx has,
/// the global ones and the deck count, and returns the current values so only
/// real changes get announced.
pub fn subscribe(ctx: &Context) -> Values {
    let mut last = HashMap::new();
    let decks = deck_count(ctx);
    watch(ctx, NUM_DECKS.0, NUM_DECKS.1, &mut last);
    subscribe_decks(ctx, 1..=decks, &mut last);
    let samplers = ctx.client.get("[App]", "num_samplers").map(|n| n.round() as u8).unwrap_or(0);
    for n in 1..=samplers {
        watch(ctx, &format!("[Sampler{n}]"), "play", &mut last);
    }
    for (group, key) in GLOBAL_WATCHED {
        watch(ctx, group, key, &mut last);
    }
    last
}

fn deck_count(ctx: &Context) -> u8 {
    ctx.client
        .get(NUM_DECKS.0, NUM_DECKS.1)
        .map(|n| n.round() as u8)
        .unwrap_or(FALLBACK_DECKS)
}

fn subscribe_decks(ctx: &Context, decks: impl Iterator<Item = u8>, last: &mut Values) {
    for deck in decks {
        let group = format!("[Channel{deck}]");
        let hotcue_keys = (1..=HOTCUES).map(|n| format!("hotcue_{n}_status"));
        for key in WATCHED.iter().map(|k| k.to_string()).chain(hotcue_keys) {
            watch(ctx, &group, &key, last);
        }
    }
}

/// Whether clipping seen at `now` should be spoken: only when the channel
/// was clean for `CLIPPING_CLEAN` before. `last_seen` is updated by every
/// indicator change, on or off: both mean it was clipping until then.
fn clipping_news(last_seen: &mut HashMap<String, Instant>, group: &str, on: bool, now: Instant) -> bool {
    let was_clean = last_seen.get(group).is_none_or(|t| now.duration_since(*t) >= CLIPPING_CLEAN);
    last_seen.insert(group.to_string(), now);
    on && was_clean
}

/// Runs until the bridge disconnects.
pub fn run(ctx: Arc<Context>, events: Receiver<Event>, mut last: Values) {
    // Hotcue set/cleared state as last spoken, see the debounce below.
    let mut announced_hotcues: HashMap<(String, String), bool> = HashMap::new();
    let mut clipping_seen: HashMap<String, Instant> = HashMap::new();
    for event in events {
        let Event::Changed { group, key, value } = event else {
            break; // Disconnected
        };
        let previous = last.insert((group.clone(), key.clone()), value);
        if previous == Some(value) {
            continue; // Mixxx re-sent an unchanged value
        }
        if (group.as_str(), key.as_str()) == NUM_DECKS {
            // Switched to 4 decks: start following the new ones.
            let old = previous.unwrap_or(0.0).round() as u8;
            let new = value.round() as u8;
            if new > old {
                subscribe_decks(&ctx, old + 1..=new, &mut last);
            }
            continue;
        }
        let on = value != 0.0;
        if key == "peak_indicator" {
            // Tracked even while announcements are off or quiet.
            if !clipping_news(&mut clipping_seen, &group, on, Instant::now()) {
                continue;
            }
        }
        if !ctx.announce.load(Ordering::Relaxed) || ctx.is_quiet(&group, &key) {
            continue;
        }

        if key == "peak_indicator" {
            let text = match deck_number(&group) {
                Some(deck) => on_deck(&ctx, deck, "clipping"),
                None => "Main output clipping".to_string(),
            };
            ctx.speech.queue(text);
            continue;
        }

        if let Some(text) = global_text(&group, &key, value, previous) {
            ctx.speech.queue(text);
            continue;
        }
        if let Some(n) = sampler_number(&group) {
            if key == "play" {
                ctx.speech.queue(format!("Sampler {n} {}", if on { "playing" } else { "stopped" }));
            }
            continue;
        }

        let Some(deck) = deck_number(&group) else { continue };
        let text = match key.as_str() {
            "play" => {
                if Instant::now() < *ctx.quiet_play_until.lock().unwrap() {
                    continue;
                }
                // Mixxx accepts play on an empty deck; "playing" would mislead.
                let loaded = ctx.client.get(&group, "track_loaded").unwrap_or(1.0) != 0.0;
                if !loaded {
                    if !on {
                        continue;
                    }
                    if deck == ctx.deck() {
                        "No track loaded".to_string()
                    } else {
                        format!("Deck {deck} has no track loaded")
                    }
                } else {
                    on_deck(&ctx, deck, if on { "playing" } else { "paused" })
                }
            }
            "sync_enabled" => on_deck(&ctx, deck, &format!("sync {}", on_off(on))),
            "pfl" => on_deck(&ctx, deck, &format!("headphones {}", on_off(on))),
            "keylock" => on_deck(&ctx, deck, &format!("key lock {}", on_off(on))),
            "loop_enabled" => {
                if on {
                    let size = ctx.client.get(&group, "beatloop_size").unwrap_or(0.0);
                    on_deck(&ctx, deck, &format!("loop {}", crate::format::beats(size)))
                } else {
                    on_deck(&ctx, deck, "loop off")
                }
            }
            "track_loaded" => {
                if on {
                    // The skin's labels update right after the control does.
                    thread::sleep(Duration::from_millis(300));
                    let summary = ctx.track_summary(deck).unwrap_or_default();
                    on_deck(&ctx, deck, &format!("loaded. {summary}"))
                } else {
                    on_deck(&ctx, deck, "empty")
                }
            }
            other => {
                let Some(n) = hotcue_status_number(other) else { continue };
                // Setting a hotcue makes Mixxx flip the status 0->1->0->1, so
                // let it settle and compare with what was last announced.
                thread::sleep(HOTCUE_SETTLE);
                let settled = ctx.client.get(&group, other).unwrap_or(value) != 0.0;
                let k = (group.clone(), key.clone());
                let was_set = announced_hotcues
                    .insert(k, settled)
                    .unwrap_or(previous.unwrap_or(0.0) != 0.0);
                if settled == was_set {
                    continue;
                }
                // 0 = empty, 1 = set, 2 = active saved loop.
                on_deck(&ctx, deck, &format!("hotcue {n} {}", if settled { "set" } else { "cleared" }))
            }
        };
        // Queue rather than interrupt, so a burst of changes is heard in full.
        ctx.speech.queue(text);
    }
}

/// Announcements for Auto DJ, recording, broadcasting and the microphone.
fn global_text(group: &str, key: &str, value: f64, previous: Option<f64>) -> Option<String> {
    let on = value != 0.0;
    match (group, key) {
        ("[AutoDJ]", "enabled") => Some(format!("Auto DJ {}", on_off(on))),
        ("[Microphone]", "talkover") => Some(format!("Microphone {}", on_off(on))),
        ("[Shoutcast]", "enabled") => Some(format!("Live broadcast {}", on_off(on))),
        ("[Shoutcast]", "status") if value == BROADCAST_CONNECTED => {
            Some("Live broadcast connected".to_string())
        }
        ("[Shoutcast]", "status") if value == BROADCAST_FAILURE => {
            Some("Live broadcast failed to connect".to_string())
        }
        ("[Recording]", "status") if value == RECORDING_ON => Some("Recording started".to_string()),
        ("[Recording]", "status")
            if value == RECORDING_OFF && previous.is_some_and(|p| p != RECORDING_OFF) =>
        {
            Some("Recording stopped".to_string())
        }
        _ => None,
    }
}

/// One poll of a deck, for the time warnings.
#[derive(Debug, Clone, Copy)]
struct DeckTime {
    loaded: bool,
    playing: bool,
    /// Volume fader up: the deck can be heard in the main mix.
    audible: bool,
    remaining: f64,
    /// Mixxx's own end-of-track warning (Preferences > Waveforms, "End of
    /// track warning", 30 s by default).
    end_of_track: bool,
}

#[derive(Debug, Default)]
struct DeckWarnings {
    last_remaining: Option<f64>,
    /// Remaining time when each warning was said.
    minute_said_at: Option<f64>,
    end_said_at: Option<f64>,
}

const TIME_CONTROLS: [&str; 5] = ["track_loaded", "play", "volume", "time_remaining", "end_of_track"];

/// Polls the playing decks once a second and warns twice before the end of
/// a track: "one minute left", then "30 seconds left" when Mixxx's own
/// end-of-track warning starts (the number is the real remaining time).
/// Each warning is said once per approach to the end, and only for decks
/// that can be heard. Runs until the bridge goes away.
pub fn run_time_warnings(ctx: Arc<Context>) {
    let mut warnings: HashMap<u8, DeckWarnings> = HashMap::new();
    loop {
        thread::sleep(TIME_POLL);
        let decks = match ctx.client.get(NUM_DECKS.0, NUM_DECKS.1) {
            Ok(n) => n.round() as u8,
            Err(_) => return, // Mixxx is gone
        };
        let controls: Vec<(String, String)> = (1..=decks)
            .flat_map(|deck| TIME_CONTROLS.iter().map(move |key| (format!("[Channel{deck}]"), key.to_string())))
            .collect();
        let Ok(values) = ctx.client.get_many(&controls) else { continue };
        for (i, v) in values.chunks(TIME_CONTROLS.len()).enumerate() {
            let deck = i as u8 + 1;
            let now = DeckTime {
                loaded: v[0] != 0.0,
                playing: v[1] != 0.0,
                audible: v[2] > 0.0,
                remaining: v[3],
                end_of_track: v[4] != 0.0,
            };
            let state = warnings.entry(deck).or_default();
            if let Some(text) = time_warning(state, now)
                && ctx.announce.load(Ordering::Relaxed)
            {
                ctx.speech.queue(deck_phrase(ctx.deck(), deck, ", ", &text));
            }
        }
    }
}

/// The warning to say for this poll, if any.
fn time_warning(state: &mut DeckWarnings, now: DeckTime) -> Option<String> {
    if !now.loaded {
        *state = DeckWarnings::default();
        return None;
    }
    let rearmed = |said: Option<f64>| said.filter(|at| now.remaining <= at + WARNING_REARM_SECONDS);
    state.minute_said_at = rearmed(state.minute_said_at);
    state.end_said_at = rearmed(state.end_said_at);
    if !now.playing {
        state.last_remaining = None;
        return None;
    }
    let before = state.last_remaining.replace(now.remaining);
    if !now.audible || now.remaining <= 0.0 {
        return None;
    }
    if now.end_of_track && state.end_said_at.is_none() {
        state.end_said_at = Some(now.remaining);
        state.minute_said_at.get_or_insert(now.remaining);
        return Some(seconds_left(now.remaining));
    }
    if state.minute_said_at.is_none() && crosses_minute(before, now.remaining) {
        state.minute_said_at = Some(now.remaining);
        return Some("one minute left".to_string());
    }
    None
}

/// "30 seconds left": whole seconds, in steps of 5 from 10 seconds up.
fn seconds_left(remaining: f64) -> String {
    let seconds = if remaining >= 10.0 { (remaining / 5.0).round() * 5.0 } else { remaining.round().max(1.0) };
    match seconds as u32 {
        1 => "1 second left".to_string(),
        n => format!("{n} seconds left"),
    }
}

fn crosses_minute(before: Option<f64>, now: f64) -> bool {
    before.is_some_and(|b| b > MINUTE_WARNING_SECONDS) && now <= MINUTE_WARNING_SECONDS && now > 0.0
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn deck_number(group: &str) -> Option<u8> {
    group.strip_prefix("[Channel")?.strip_suffix(']')?.parse().ok()
}

fn sampler_number(group: &str) -> Option<u8> {
    group.strip_prefix("[Sampler")?.strip_suffix(']')?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_groups() {
        assert_eq!(deck_number("[Channel2]"), Some(2));
        assert_eq!(deck_number("[Master]"), None);
        assert_eq!(sampler_number("[Sampler7]"), Some(7));
        assert_eq!(sampler_number("[Channel1]"), None);
    }

    #[test]
    fn parses_hotcue_status_keys() {
        assert_eq!(hotcue_status_number("hotcue_3_status"), Some(3));
        assert_eq!(hotcue_status_number("hotcue_3_activate"), None);
        assert_eq!(hotcue_status_number("play"), None);
    }

    #[test]
    fn knows_what_it_announces() {
        assert!(is_announced("[Channel1]", "play"));
        assert!(is_announced("[Channel3]", "hotcue_5_status"));
        assert!(is_announced("[AutoDJ]", "enabled"));
        assert!(is_announced("[Sampler2]", "play"));
        assert!(!is_announced("[Channel1]", "quantize"));
        assert!(!is_announced("[EffectRack1_EffectUnit1]", "group_[Channel1]_enable"));
    }

    #[test]
    fn global_announcements() {
        assert_eq!(global_text("[AutoDJ]", "enabled", 1.0, Some(0.0)).as_deref(), Some("Auto DJ on"));
        assert_eq!(global_text("[Recording]", "status", 2.0, Some(1.0)).as_deref(), Some("Recording started"));
        assert_eq!(global_text("[Recording]", "status", 0.0, Some(2.0)).as_deref(), Some("Recording stopped"));
        assert_eq!(global_text("[Recording]", "status", 1.0, Some(0.0)), None); // getting ready
        assert_eq!(global_text("[Shoutcast]", "status", 3.0, Some(1.0)).as_deref(), Some("Live broadcast failed to connect"));
    }

    #[test]
    fn names_only_other_decks() {
        assert_eq!(deck_phrase(1, 1, " ", "loop 4 beats"), "Loop 4 beats");
        assert_eq!(deck_phrase(1, 2, " ", "playing"), "Deck 2 playing");
        assert_eq!(deck_phrase(2, 1, ", ", "one minute left"), "Deck 1, one minute left");
    }

    #[test]
    fn clipping_is_spoken_once_until_clean_again() {
        let mut seen = HashMap::new();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert!(clipping_news(&mut seen, "[Main]", true, at(0)));
        assert!(!clipping_news(&mut seen, "[Main]", false, at(1)));
        assert!(!clipping_news(&mut seen, "[Main]", true, at(6))); // still clipping now and then
        assert!(!clipping_news(&mut seen, "[Main]", true, at(30)));
        assert!(clipping_news(&mut seen, "[Main]", true, at(61))); // clean for 31 s
        assert!(clipping_news(&mut seen, "[Channel1]", true, at(61))); // channels are separate
    }

    fn playing(remaining: f64, end_of_track: bool) -> DeckTime {
        DeckTime { loaded: true, playing: true, audible: true, remaining, end_of_track }
    }

    #[test]
    fn minute_warning_only_on_crossing() {
        assert!(crosses_minute(Some(60.5), 59.6));
        assert!(!crosses_minute(None, 40.0)); // short track just started
        assert!(!crosses_minute(Some(50.0), 49.0)); // already below
        assert!(!crosses_minute(Some(61.0), 0.0)); // stopped / ended
    }

    #[test]
    fn warns_once_per_approach_to_the_end() {
        let mut s = DeckWarnings::default();
        assert_eq!(time_warning(&mut s, playing(61.0, false)), None);
        assert_eq!(time_warning(&mut s, playing(60.0, false)).as_deref(), Some("one minute left"));
        assert_eq!(time_warning(&mut s, playing(31.0, false)), None);
        assert_eq!(time_warning(&mut s, playing(29.6, true)).as_deref(), Some("30 seconds left"));
        // A loop near the end: back and forth, end warning off and on.
        for _ in 0..3 {
            assert_eq!(time_warning(&mut s, playing(38.0, false)), None);
            assert_eq!(time_warning(&mut s, playing(28.0, true)), None);
        }
        // Jumped back a long way: both warnings come again.
        assert_eq!(time_warning(&mut s, playing(120.0, false)), None);
        assert_eq!(time_warning(&mut s, playing(60.0, false)).as_deref(), Some("one minute left"));
    }

    #[test]
    fn a_loop_across_the_minute_mark_warns_once() {
        let mut s = DeckWarnings::default();
        assert!(time_warning(&mut s, playing(62.0, false)).is_none());
        assert!(time_warning(&mut s, playing(59.0, false)).is_some());
        for _ in 0..3 {
            assert!(time_warning(&mut s, playing(62.0, false)).is_none());
            assert!(time_warning(&mut s, playing(59.0, false)).is_none());
        }
    }

    #[test]
    fn no_warnings_for_decks_that_cant_be_heard() {
        let mut s = DeckWarnings::default();
        let silent = |remaining, end_of_track| DeckTime { audible: false, ..playing(remaining, end_of_track) };
        assert_eq!(time_warning(&mut s, silent(61.0, false)), None);
        assert_eq!(time_warning(&mut s, silent(59.0, false)), None);
        assert_eq!(time_warning(&mut s, silent(29.0, true)), None);
        // Fader up during the end warning: said then, with the real time.
        assert_eq!(time_warning(&mut s, playing(22.0, true)).as_deref(), Some("20 seconds left"));
    }

    #[test]
    fn jumping_close_to_the_end_gives_the_real_time() {
        let mut s = DeckWarnings::default();
        assert_eq!(time_warning(&mut s, playing(12.4, true)).as_deref(), Some("10 seconds left"));
        assert_eq!(seconds_left(7.4), "7 seconds left");
        assert_eq!(seconds_left(0.6), "1 second left");
        // Loading another track starts over.
        assert_eq!(time_warning(&mut s, DeckTime { loaded: false, ..playing(0.0, false) }), None);
        assert_eq!(time_warning(&mut s, playing(12.0, true)).as_deref(), Some("10 seconds left"));
    }
}
