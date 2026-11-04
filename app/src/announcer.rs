//! Speaks changes happening in Mixxx: play/pause, sync, loops, hotcues, track
//! loading, end-of-track and one-minute warnings, clipping, samplers, Auto DJ,
//! recording, live broadcasting and the microphone. Changes made by Mixxx
//! Access hotkeys arrive here too, which is how toggles get their spoken
//! confirmation.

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
    "end_of_track",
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
/// Clipping is announced at most this often per channel.
const CLIPPING_REPEAT: Duration = Duration::from_secs(5);
/// "One minute left" when a playing deck's remaining time drops below this.
const MINUTE_WARNING_SECONDS: f64 = 60.0;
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

/// Runs until the bridge disconnects.
pub fn run(ctx: Arc<Context>, events: Receiver<Event>, mut last: Values) {
    // Hotcue set/cleared state as last spoken, see the debounce below.
    let mut announced_hotcues: HashMap<(String, String), bool> = HashMap::new();
    let mut clipping_spoken: HashMap<String, Instant> = HashMap::new();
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
        if !ctx.announce.load(Ordering::Relaxed) || ctx.is_quiet(&group, &key) {
            continue;
        }
        let on = value != 0.0;

        if key == "peak_indicator" {
            if !on {
                continue;
            }
            let now = Instant::now();
            if clipping_spoken.get(&group).is_some_and(|t| now.duration_since(*t) < CLIPPING_REPEAT) {
                continue;
            }
            clipping_spoken.insert(group.clone(), now);
            let channel = match deck_number(&group) {
                Some(deck) => format!("Deck {deck}"),
                None => "Main output".to_string(),
            };
            ctx.speech.queue(format!("{channel} clipping"));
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
                    format!("Deck {deck} has no track loaded")
                } else {
                    format!("Deck {deck} {}", if on { "playing" } else { "paused" })
                }
            }
            "sync_enabled" => format!("Deck {deck} sync {}", on_off(on)),
            "pfl" => format!("Deck {deck} headphones {}", on_off(on)),
            "keylock" => format!("Deck {deck} key lock {}", on_off(on)),
            "loop_enabled" => {
                if on {
                    let size = ctx.client.get(&group, "beatloop_size").unwrap_or(0.0);
                    format!("Deck {deck} loop {} beats", crate::format::number(size))
                } else {
                    format!("Deck {deck} loop off")
                }
            }
            "end_of_track" if on => format!("Deck {deck} track ending"),
            "track_loaded" => {
                if on {
                    // The skin's labels update right after the control does.
                    thread::sleep(Duration::from_millis(300));
                    let summary = ctx.track_summary(deck).unwrap_or_default();
                    format!("Deck {deck} loaded. {summary}")
                } else {
                    format!("Deck {deck} empty")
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
                format!("Deck {deck} hotcue {n} {}", if settled { "set" } else { "cleared" })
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

/// Polls the remaining time of playing decks once a second and says
/// "Deck 1, one minute left" when it drops below a minute. Only on a real
/// crossing, so loading a short track doesn't trigger it. Runs until the
/// bridge goes away.
pub fn run_time_warnings(ctx: Arc<Context>) {
    let mut last_remaining: HashMap<u8, f64> = HashMap::new();
    loop {
        thread::sleep(TIME_POLL);
        let decks = match ctx.client.get(NUM_DECKS.0, NUM_DECKS.1) {
            Ok(n) => n.round() as u8,
            Err(_) => return, // Mixxx is gone
        };
        for deck in 1..=decks {
            let group = format!("[Channel{deck}]");
            let playing = ctx.client.get(&group, "play").unwrap_or(0.0) != 0.0
                && ctx.client.get(&group, "track_loaded").unwrap_or(0.0) != 0.0;
            if !playing {
                last_remaining.remove(&deck);
                continue;
            }
            let Ok(remaining) = ctx.client.get(&group, "time_remaining") else { continue };
            let before = last_remaining.insert(deck, remaining);
            if crosses_minute(before, remaining) && ctx.announce.load(Ordering::Relaxed) {
                ctx.speech.queue(format!("Deck {deck}, one minute left"));
            }
        }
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
    fn minute_warning_only_on_crossing() {
        assert!(crosses_minute(Some(60.5), 59.6));
        assert!(!crosses_minute(None, 40.0)); // short track just started
        assert!(!crosses_minute(Some(50.0), 49.0)); // already below
        assert!(!crosses_minute(Some(61.0), 0.0)); // stopped / ended
    }
}
