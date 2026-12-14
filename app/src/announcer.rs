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

/// "Playing" for the selected deck, "Deck 2 playing" for another one; None
/// when the message is switched off.
pub fn on_deck(ctx: &Context, deck: u8, text: Option<String>) -> Option<String> {
    crate::messages::on_deck(ctx.deck(), deck, text)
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
/// was clean for `quiet` before. `last_seen` is updated by every
/// indicator change, on or off: both mean it was clipping until then.
fn clipping_news(
    last_seen: &mut HashMap<String, Instant>,
    group: &str,
    on: bool,
    now: Instant,
    quiet: Duration,
) -> bool {
    let was_clean = last_seen.get(group).is_none_or(|t| now.duration_since(*t) >= quiet);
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
            let quiet = Duration::from_secs(u64::from(crate::config::settings().clipping_quiet_seconds));
            if !clipping_news(&mut clipping_seen, &group, on, Instant::now(), quiet) {
                continue;
            }
        }
        if !ctx.announce.load(Ordering::Relaxed) || ctx.is_quiet(&group, &key) {
            continue;
        }

        if key == "peak_indicator" {
            let text = match deck_number(&group) {
                Some(deck) => on_deck(&ctx, deck, crate::msg!("deck_clipping")),
                None => crate::msg!("main_clipping"),
            };
            ctx.speech.queue_msg(text);
            continue;
        }

        if let Some(text) = global_text(&group, &key, value, previous) {
            ctx.speech.queue_msg(text);
            continue;
        }
        if let Some(n) = sampler_number(&group) {
            if key == "play" {
                ctx.speech.queue_msg(if on { crate::msg!("sampler_playing", n = n) } else { crate::msg!("sampler_stopped", n = n) });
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
                    on_deck(&ctx, deck, crate::msg!("deck_no_track"))
                } else {
                    on_deck(&ctx, deck, if on { crate::msg!("deck_playing") } else { crate::msg!("deck_paused") })
                }
            }
            "sync_enabled" => on_deck(&ctx, deck, if on { crate::msg!("deck_sync_on") } else { crate::msg!("deck_sync_off") }),
            "pfl" => on_deck(&ctx, deck, if on { crate::msg!("deck_headphones_on") } else { crate::msg!("deck_headphones_off") }),
            "keylock" => on_deck(&ctx, deck, if on { crate::msg!("deck_keylock_on") } else { crate::msg!("deck_keylock_off") }),
            "loop_enabled" => {
                if on {
                    let size = ctx.client.get(&group, "beatloop_size").unwrap_or(0.0);
                    on_deck(&ctx, deck, crate::msg!("deck_loop_on", size = crate::format::beats(size)))
                } else {
                    on_deck(&ctx, deck, crate::msg!("deck_loop_off"))
                }
            }
            "track_loaded" => {
                if on {
                    // The skin's labels update right after the control does.
                    thread::sleep(Duration::from_millis(300));
                    let summary = ctx.track_summary(deck).unwrap_or_default();
                    on_deck(&ctx, deck, crate::msg!("deck_loaded", track = summary))
                } else {
                    on_deck(&ctx, deck, crate::msg!("deck_empty"))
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
                let text = if settled {
                    crate::msg!("deck_hotcue_set", n = n)
                } else {
                    crate::msg!("deck_hotcue_cleared", n = n)
                };
                on_deck(&ctx, deck, text)
            }
        };
        // Queue rather than interrupt, so a burst of changes is heard in full.
        ctx.speech.queue_msg(text);
    }
}

/// Announcements for Auto DJ, recording, broadcasting and the microphone.
/// The outer Option: whether this change is announced; the inner one: the
/// text, None when the user switched that message off.
fn global_text(group: &str, key: &str, value: f64, previous: Option<f64>) -> Option<Option<String>> {
    let on = value != 0.0;
    let either = |on: bool, yes: Option<String>, no: Option<String>| Some(if on { yes } else { no });
    match (group, key) {
        ("[AutoDJ]", "enabled") => either(on, crate::msg!("autodj_on"), crate::msg!("autodj_off")),
        ("[Microphone]", "talkover") => either(on, crate::msg!("microphone_on"), crate::msg!("microphone_off")),
        ("[Shoutcast]", "enabled") => either(on, crate::msg!("broadcast_on"), crate::msg!("broadcast_off")),
        ("[Shoutcast]", "status") if value == BROADCAST_CONNECTED => Some(crate::msg!("broadcast_connected")),
        ("[Shoutcast]", "status") if value == BROADCAST_FAILURE => Some(crate::msg!("broadcast_failed")),
        ("[Recording]", "status") if value == RECORDING_ON => Some(crate::msg!("recording_started")),
        ("[Recording]", "status")
            if value == RECORDING_OFF && previous.is_some_and(|p| p != RECORDING_OFF) =>
        {
            Some(crate::msg!("recording_stopped"))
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
    first_said_at: Option<f64>,
    end_said_at: Option<f64>,
}

/// A time warning to give.
#[derive(Debug, PartialEq)]
enum Warning {
    /// The first warning, at the time set in Settings ("One minute left").
    First,
    /// Mixxx's end-of-track warning started; seconds left, rounded.
    End(u32),
}

const TIME_CONTROLS: [&str; 5] = ["track_loaded", "play", "volume", "time_remaining", "end_of_track"];

/// Polls the playing decks once a second and warns twice before the end of
/// a track: at the time set in Settings ("One minute left"), then "30
/// seconds left" when Mixxx's own end-of-track warning starts (the number is
/// the real remaining time). Each warning is said once per approach to the
/// end, and only for decks that can be heard. Runs until the bridge goes away.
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
        let first_at = crate::config::settings().first_warning_seconds;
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
            let Some(warning) = time_warning(state, now, f64::from(first_at)) else { continue };
            if !ctx.announce.load(Ordering::Relaxed) {
                continue;
            }
            let text = match warning {
                Warning::First => crate::msg!("time_first_warning", time = time_words(first_at)),
                Warning::End(n) => crate::msg!("time_end_warning", n = n),
            };
            ctx.speech.queue_msg(crate::messages::on_deck_warning(ctx.deck(), deck, text));
        }
    }
}

/// The warning to give for this poll, if any. `first_at`: seconds before the
/// end for the first warning, 0 for none.
fn time_warning(state: &mut DeckWarnings, now: DeckTime, first_at: f64) -> Option<Warning> {
    if !now.loaded {
        *state = DeckWarnings::default();
        return None;
    }
    let rearmed = |said: Option<f64>| said.filter(|at| now.remaining <= at + WARNING_REARM_SECONDS);
    state.first_said_at = rearmed(state.first_said_at);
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
        state.first_said_at.get_or_insert(now.remaining);
        return Some(Warning::End(rounded_seconds(now.remaining)));
    }
    if first_at > 0.0 && state.first_said_at.is_none() && crosses(before, now.remaining, first_at) {
        state.first_said_at = Some(now.remaining);
        return Some(Warning::First);
    }
    None
}

/// Whole seconds, in steps of 5 from 10 seconds up: 29.6 -> 30, 7.4 -> 7.
fn rounded_seconds(remaining: f64) -> u32 {
    let seconds = if remaining >= 10.0 { (remaining / 5.0).round() * 5.0 } else { remaining.round().max(1.0) };
    seconds as u32
}

/// "one minute", "2 minutes", "90 seconds".
fn time_words(seconds: u32) -> String {
    match seconds {
        60 => "one minute".into(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        1 => "1 second".into(),
        s => format!("{s} seconds"),
    }
}

fn crosses(before: Option<f64>, now: f64, at: f64) -> bool {
    before.is_some_and(|b| b > at) && now <= at && now > 0.0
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
        let text = |g, k, v, p| global_text(g, k, v, p).map(|t| t.unwrap_or_default());
        assert_eq!(text("[AutoDJ]", "enabled", 1.0, Some(0.0)).as_deref(), Some("Auto DJ on"));
        assert_eq!(text("[Recording]", "status", 2.0, Some(1.0)).as_deref(), Some("Recording started"));
        assert_eq!(text("[Recording]", "status", 0.0, Some(2.0)).as_deref(), Some("Recording stopped"));
        assert_eq!(text("[Recording]", "status", 1.0, Some(0.0)), None); // getting ready
        assert_eq!(text("[Shoutcast]", "status", 3.0, Some(1.0)).as_deref(), Some("Live broadcast failed to connect"));
    }

    #[test]
    fn clipping_is_spoken_once_until_clean_again() {
        let mut seen = HashMap::new();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let quiet = Duration::from_secs(30);
        assert!(clipping_news(&mut seen, "[Main]", true, at(0), quiet));
        assert!(!clipping_news(&mut seen, "[Main]", false, at(1), quiet));
        assert!(!clipping_news(&mut seen, "[Main]", true, at(6), quiet)); // still clipping now and then
        assert!(!clipping_news(&mut seen, "[Main]", true, at(30), quiet));
        assert!(clipping_news(&mut seen, "[Main]", true, at(61), quiet)); // clean for 31 s
        assert!(clipping_news(&mut seen, "[Channel1]", true, at(61), quiet)); // channels are separate
    }

    fn playing(remaining: f64, end_of_track: bool) -> DeckTime {
        DeckTime { loaded: true, playing: true, audible: true, remaining, end_of_track }
    }

    const MINUTE: f64 = 60.0;

    #[test]
    fn first_warning_only_on_crossing() {
        assert!(crosses(Some(60.5), 59.6, MINUTE));
        assert!(!crosses(None, 40.0, MINUTE)); // short track just started
        assert!(!crosses(Some(50.0), 49.0, MINUTE)); // already below
        assert!(!crosses(Some(61.0), 0.0, MINUTE)); // stopped / ended
    }

    #[test]
    fn warns_once_per_approach_to_the_end() {
        let mut s = DeckWarnings::default();
        assert_eq!(time_warning(&mut s, playing(61.0, false), MINUTE), None);
        assert_eq!(time_warning(&mut s, playing(60.0, false), MINUTE), Some(Warning::First));
        assert_eq!(time_warning(&mut s, playing(31.0, false), MINUTE), None);
        assert_eq!(time_warning(&mut s, playing(29.6, true), MINUTE), Some(Warning::End(30)));
        // A loop near the end: back and forth, end warning off and on.
        for _ in 0..3 {
            assert_eq!(time_warning(&mut s, playing(38.0, false), MINUTE), None);
            assert_eq!(time_warning(&mut s, playing(28.0, true), MINUTE), None);
        }
        // Jumped back a long way: both warnings come again.
        assert_eq!(time_warning(&mut s, playing(120.0, false), MINUTE), None);
        assert_eq!(time_warning(&mut s, playing(60.0, false), MINUTE), Some(Warning::First));
    }

    #[test]
    fn a_loop_across_the_warning_time_warns_once() {
        let mut s = DeckWarnings::default();
        assert!(time_warning(&mut s, playing(62.0, false), MINUTE).is_none());
        assert!(time_warning(&mut s, playing(59.0, false), MINUTE).is_some());
        for _ in 0..3 {
            assert!(time_warning(&mut s, playing(62.0, false), MINUTE).is_none());
            assert!(time_warning(&mut s, playing(59.0, false), MINUTE).is_none());
        }
    }

    #[test]
    fn first_warning_time_comes_from_the_settings() {
        let mut s = DeckWarnings::default();
        assert!(time_warning(&mut s, playing(91.0, false), 90.0).is_none());
        assert_eq!(time_warning(&mut s, playing(89.5, false), 90.0), Some(Warning::First));
        let mut off = DeckWarnings::default();
        assert!(time_warning(&mut off, playing(61.0, false), 0.0).is_none());
        assert!(time_warning(&mut off, playing(59.0, false), 0.0).is_none());
        assert_eq!(time_words(60), "one minute");
        assert_eq!(time_words(120), "2 minutes");
        assert_eq!(time_words(90), "90 seconds");
    }

    #[test]
    fn no_warnings_for_decks_that_cant_be_heard() {
        let mut s = DeckWarnings::default();
        let silent = |remaining, end_of_track| DeckTime { audible: false, ..playing(remaining, end_of_track) };
        assert_eq!(time_warning(&mut s, silent(61.0, false), MINUTE), None);
        assert_eq!(time_warning(&mut s, silent(59.0, false), MINUTE), None);
        assert_eq!(time_warning(&mut s, silent(29.0, true), MINUTE), None);
        // Fader up during the end warning: said then, with the real time.
        assert_eq!(time_warning(&mut s, playing(22.0, true), MINUTE), Some(Warning::End(20)));
    }

    #[test]
    fn jumping_close_to_the_end_gives_the_real_time() {
        let mut s = DeckWarnings::default();
        assert_eq!(time_warning(&mut s, playing(12.4, true), MINUTE), Some(Warning::End(10)));
        assert_eq!(rounded_seconds(7.4), 7);
        assert_eq!(rounded_seconds(0.6), 1);
        // Loading another track starts over.
        assert_eq!(time_warning(&mut s, DeckTime { loaded: false, ..playing(0.0, false) }, MINUTE), None);
        assert_eq!(time_warning(&mut s, playing(12.0, true), MINUTE), Some(Warning::End(10)));
    }
}
