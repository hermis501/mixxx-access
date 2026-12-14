//! Manual beatmatching help: how the current deck's tempo and beats compare
//! with the deck it is mixed against, and which way to adjust or nudge.
//! Mixxx's sync does this automatically; this is for DJs who match by hand.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crate::actions::Context;
use crate::bridge::{self, Client};
use crate::speech::Speech;

/// Below this the tempos count as the same.
const SAME_TEMPO: f64 = 0.005;
/// Tempo close enough that the beats can be lined up by nudging. Mixxx's
/// small tempo step is about 0.06 BPM at 120 BPM, so exact matches are rare.
const CLOSE_TEMPO: f64 = 0.05;

/// Beats this close are in sync (Settings; 10 ms, about what ears tolerate).
fn aligned_ms() -> f64 {
    crate::config::settings().beatmatch_aligned_ms
}

/// How often the monitor reports (Settings).
fn monitor_interval() -> Duration {
    Duration::from_secs_f64(crate::config::settings().beatmatch_interval.max(0.2))
}

fn text(message: Option<String>) -> String {
    message.unwrap_or_default()
}

/// The controls read for each deck, in this order.
const DECK_CONTROLS: [&str; 5] = ["track_loaded", "play", "bpm", "beat_distance", "volume"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeckBeat {
    pub deck: u8,
    pub loaded: bool,
    pub playing: bool,
    /// Current tempo, rate included.
    pub bpm: f64,
    /// Position since the last beat, 0..1.
    pub beat_distance: f64,
    pub volume: f64,
}

/// The current deck compared with the reference deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comparison {
    pub reference: u8,
    /// 1, or 2 / 0.5 when the current deck runs at double / half tempo.
    pub factor: f64,
    /// Current BPM minus the reference BPM (times the factor).
    pub tempo_difference: f64,
    /// Milliseconds the current deck's beats are ahead (positive) or behind
    /// (negative); None unless both decks play.
    pub offset_ms: Option<f64>,
    pub current_playing: bool,
    pub reference_playing: bool,
}

/// Every deck's beat state, read at one moment.
fn read_decks(client: &Client) -> bridge::Result<Vec<DeckBeat>> {
    let count = client.get("[App]", "num_decks")?.round().clamp(1.0, 8.0) as u8;
    let controls: Vec<(String, String)> = (1..=count)
        .flat_map(|deck| DECK_CONTROLS.iter().map(move |c| (format!("[Channel{deck}]"), c.to_string())))
        .collect();
    let values = client.get_many(&controls)?;
    Ok(values
        .chunks(DECK_CONTROLS.len())
        .zip(1..)
        .map(|(v, deck)| DeckBeat {
            deck,
            loaded: v[0] != 0.0,
            playing: v[1] != 0.0,
            bpm: v[2],
            beat_distance: v[3],
            volume: v[4],
        })
        .collect())
}

/// The deck to match against: another loaded deck, playing ones first, the
/// loudest of those.
pub fn choose_reference(decks: &[DeckBeat], current: u8) -> Option<&DeckBeat> {
    decks
        .iter()
        .filter(|d| d.deck != current && d.loaded)
        .max_by(|a, b| (a.playing, a.volume).partial_cmp(&(b.playing, b.volume)).unwrap_or(std::cmp::Ordering::Equal))
}

pub fn compare(current: &DeckBeat, reference: &DeckBeat) -> Option<Comparison> {
    if current.bpm <= 0.0 || reference.bpm <= 0.0 {
        return None;
    }
    // A track at about half or double the tempo is matched beat to every
    // other beat.
    let factor = [1.0, 2.0, 0.5]
        .into_iter()
        .min_by(|a, b| {
            let distance = |f: f64| (current.bpm / (reference.bpm * f)).ln().abs();
            distance(*a).total_cmp(&distance(*b))
        })
        .unwrap_or(1.0);
    let tempo_difference = current.bpm - reference.bpm * factor;
    let both_playing = current.playing && reference.playing;
    let offset_ms = both_playing.then(|| {
        // Compare in beats of the faster deck.
        let (phase_current, phase_reference, beat_bpm) = if factor > 1.0 {
            (current.beat_distance, (reference.beat_distance * 2.0).fract(), current.bpm)
        } else if factor < 1.0 {
            ((current.beat_distance * 2.0).fract(), reference.beat_distance, reference.bpm)
        } else {
            (current.beat_distance, reference.beat_distance, reference.bpm)
        };
        let mut offset = phase_current - phase_reference;
        offset -= offset.round();
        offset * 60_000.0 / beat_bpm
    });
    Some(Comparison {
        reference: reference.deck,
        factor,
        tempo_difference,
        offset_ms,
        current_playing: current.playing,
        reference_playing: reference.playing,
    })
}

fn tempo_text(c: &Comparison) -> String {
    let d = c.tempo_difference;
    text(if d.abs() < SAME_TEMPO {
        crate::msg!("beatmatch_same_tempo")
    } else if d > 0.0 {
        crate::msg!("beatmatch_faster", bpm = format!("{d:.2}"))
    } else {
        crate::msg!("beatmatch_slower", bpm = format!("{:.2}", -d))
    })
}

fn offset_text(ms: f64) -> String {
    let rounded = ms.abs().round();
    text(if ms.abs() < aligned_ms() {
        crate::msg!("beatmatch_aligned")
    } else if ms > 0.0 {
        crate::msg!("beatmatch_ahead", ms = rounded)
    } else {
        crate::msg!("beatmatch_behind", ms = rounded)
    })
}

/// The full report: "Against deck 2: 0.12 BPM faster, slow down. Beats 25
/// milliseconds ahead, nudge slower".
pub fn report_text(current: u8, c: &Comparison) -> String {
    let beats = match c.offset_ms {
        Some(ms) => offset_text(ms),
        None => paused_text(current, c),
    };
    let (deck, tempo) = (c.reference, tempo_text(c));
    text(match c.factor {
        f if f > 1.0 => crate::msg!("beatmatch_against_double", deck = deck, tempo = tempo, beats = beats),
        f if f < 1.0 => crate::msg!("beatmatch_against_half", deck = deck, tempo = tempo, beats = beats),
        _ => crate::msg!("beatmatch_against", deck = deck, tempo = tempo, beats = beats),
    })
}

fn paused_text(current: u8, c: &Comparison) -> String {
    text(crate::msg!("beatmatch_paused", deck = if c.current_playing { c.reference } else { current }))
}

/// The monitor's short report, and whether the decks are in sync.
pub fn short_text(current: u8, c: &Comparison) -> (String, bool) {
    let d = c.tempo_difference;
    if d.abs() >= CLOSE_TEMPO {
        let bpm = format!("{:.2}", d.abs());
        let message = if d > 0.0 {
            crate::msg!("beatmatch_monitor_slow_down", bpm = bpm)
        } else {
            crate::msg!("beatmatch_monitor_speed_up", bpm = bpm)
        };
        return (text(message), false);
    }
    match c.offset_ms {
        Some(ms) if ms.abs() >= aligned_ms() => {
            let rounded = ms.abs().round();
            let message = if ms > 0.0 {
                crate::msg!("beatmatch_monitor_ahead", ms = rounded)
            } else {
                crate::msg!("beatmatch_monitor_behind", ms = rounded)
            };
            (text(message), false)
        }
        Some(_) => (text(crate::msg!("beatmatch_monitor_in_sync")), true),
        None => (paused_text(current, c), true),
    }
}

/// Compares the current deck with the reference deck, or says why it can't.
fn current_comparison(client: &Client, deck: u8) -> bridge::Result<Result<Comparison, String>> {
    let decks = read_decks(client)?;
    let Some(current) = decks.iter().find(|d| d.deck == deck) else {
        return Ok(Err(text(crate::msg!("beatmatch_no_deck", deck = deck))));
    };
    if !current.loaded {
        return Ok(Err(text(crate::msg!("beatmatch_no_track", deck = deck))));
    }
    let Some(reference) = choose_reference(&decks, deck) else {
        return Ok(Err(text(crate::msg!("beatmatch_no_other"))));
    };
    Ok(compare(current, reference).ok_or_else(|| {
        let missing = if current.bpm <= 0.0 { deck } else { reference.deck };
        text(crate::msg!("beatmatch_no_bpm", deck = missing))
    }))
}

pub fn say(ctx: &Context, deck: u8) -> bridge::Result<()> {
    let text = match current_comparison(&ctx.client, deck)? {
        Ok(c) => report_text(deck, &c),
        Err(problem) => problem,
    };
    ctx.speech.say_msg(Some(text));
    Ok(())
}

/// Monitor on / off: while on, the comparison is repeated (every 1.5 s by
/// default, Settings) until
/// the beats are in sync; it speaks again when they drift apart.
pub fn toggle_monitor(ctx: &Context, deck: u8) -> bridge::Result<()> {
    let mut monitor = ctx.beatmatch_monitor.lock().unwrap();
    if let Some(running) = monitor.take() {
        running.store(false, Ordering::Relaxed);
        ctx.speech.say_msg(crate::msg!("beatmatch_monitor_off"));
        return Ok(());
    }
    let running = Arc::new(AtomicBool::new(true));
    *monitor = Some(running.clone());
    ctx.speech.say_msg(crate::msg!("beatmatch_monitor_on", deck = deck));
    let client = ctx.client.clone();
    let speech = ctx.speech.clone();
    thread::spawn(move || monitor_loop(&client, &speech, deck, &running));
    Ok(())
}

fn monitor_loop(client: &Client, speech: &Speech, deck: u8, running: &AtomicBool) {
    let mut last = String::new();
    // Let "monitor on" be heard first.
    thread::sleep(monitor_interval());
    while running.load(Ordering::Relaxed) {
        let (text, settled) = match current_comparison(client, deck) {
            Ok(Ok(c)) => short_text(deck, &c),
            Ok(Err(problem)) => (problem, true),
            Err(e) => {
                crate::applog::line(format!("beatmatch monitor stopped: {e}"));
                return;
            }
        };
        // Adjustment hints repeat; a settled state is said once.
        if !text.is_empty() && (!settled || text != last) {
            speech.say(text.as_str());
        }
        last = text;
        thread::sleep(monitor_interval());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(deck: u8, playing: bool, bpm: f64, beat_distance: f64, volume: f64) -> DeckBeat {
        DeckBeat { deck, loaded: true, playing, bpm, beat_distance, volume }
    }

    #[test]
    fn reference_is_the_loudest_playing_other_deck() {
        let decks = [
            deck(1, true, 120.0, 0.0, 1.0),
            deck(2, false, 120.0, 0.0, 1.0),
            deck(3, true, 120.0, 0.0, 0.5),
            deck(4, true, 120.0, 0.0, 0.8),
        ];
        assert_eq!(choose_reference(&decks, 1).unwrap().deck, 4);
        assert_eq!(choose_reference(&decks, 4).unwrap().deck, 1);
        let paused = [deck(1, true, 120.0, 0.0, 1.0), deck(2, false, 120.0, 0.0, 1.0)];
        assert_eq!(choose_reference(&paused, 1).unwrap().deck, 2);
        let mut empty = deck(2, true, 120.0, 0.0, 1.0);
        empty.loaded = false;
        assert!(choose_reference(&[paused[0], empty], 1).is_none());
    }

    #[test]
    fn tempo_and_beat_offset() {
        // 120 BPM: a beat is 500 ms; 0.05 beats = 25 ms.
        let c = compare(&deck(1, true, 120.12, 0.30, 1.0), &deck(2, true, 120.0, 0.25, 1.0)).unwrap();
        assert!((c.tempo_difference - 0.12).abs() < 1e-9);
        assert!((c.offset_ms.unwrap() - 25.0).abs() < 0.01);
        assert_eq!(report_text(1, &c), "Against deck 2: 0.12 BPM faster, slow down. Beats 25 milliseconds ahead, nudge slower");
        assert_eq!(short_text(1, &c), ("slow down 0.12".into(), false));

        // Offsets wrap around the beat: 0.95 vs 0.05 is 0.1 beats behind.
        let c = compare(&deck(1, true, 120.0, 0.95, 1.0), &deck(2, true, 120.0, 0.05, 1.0)).unwrap();
        assert!((c.offset_ms.unwrap() + 50.0).abs() < 0.01);
        assert_eq!(report_text(1, &c), "Against deck 2: same tempo. Beats 50 milliseconds behind, nudge faster");
        assert_eq!(short_text(1, &c), ("behind 50".into(), false));

        let c = compare(&deck(1, true, 120.02, 0.251, 1.0), &deck(2, true, 120.0, 0.25, 1.0)).unwrap();
        assert_eq!(report_text(1, &c), "Against deck 2: 0.02 BPM faster, slow down. Beats aligned");
        assert_eq!(short_text(1, &c), ("in sync".into(), true));
    }

    #[test]
    fn half_and_double_tempo() {
        let c = compare(&deck(1, true, 140.0, 0.5, 1.0), &deck(2, true, 70.0, 0.25, 1.0)).unwrap();
        assert_eq!(c.factor, 2.0);
        assert_eq!(c.offset_ms, Some(0.0));
        assert!(report_text(1, &c).starts_with("Against deck 2, at double tempo: same tempo"));
        let c = compare(&deck(1, true, 64.0, 0.25, 1.0), &deck(2, true, 127.0, 0.5, 1.0)).unwrap();
        assert_eq!(c.factor, 0.5);
        assert!((c.tempo_difference - 0.5).abs() < 1e-9);
    }

    #[test]
    fn paused_decks_get_tempo_only() {
        let c = compare(&deck(1, false, 120.0, 0.3, 1.0), &deck(2, true, 121.0, 0.25, 1.0)).unwrap();
        assert_eq!(c.offset_ms, None);
        assert_eq!(report_text(1, &c), "Against deck 2: 1.00 BPM slower, speed up. Deck 1 paused");
        assert!(compare(&deck(1, true, 0.0, 0.0, 1.0), &deck(2, true, 120.0, 0.0, 1.0)).is_none());
    }
}
