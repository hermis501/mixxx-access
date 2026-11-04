//! Beat grid editing without seeing the waveform.
//!
//! The grid is made audible with Mixxx's Metronome effect: with its Sync
//! option on it clicks exactly on the deck's beat grid. It is loaded into a
//! free slot of effect unit 4 and routed only to the deck being edited, so
//! the clicks follow that deck's volume, EQ and headphone (PFL) button. The
//! user then moves the grid (5 ms steps) or changes its tempo (0.01 BPM) by
//! ear until clicks and kicks coincide, with spoken feedback, and can measure
//! the playhead against the grid.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::actions::Context;
use crate::bridge::{self, Client, Error};
use crate::format;
use crate::speech::Speech;

const UNIT: &str = "[EffectRack1_EffectUnit4]";
const METRONOME_ID: &str = "org.mixxx.effects.metronome";
/// Slots of the unit we may use (Mixxx has 4 per unit).
const SLOTS: std::ops::RangeInclusive<u8> = 1..=4;
/// beats_translate_earlier/later move the grid by this much (Mixxx 2.5).
pub const MOVE_STEP_MS: i32 = 5;
/// Tap tempo is spoken once no tap came for this long.
const TAP_SETTLE: Duration = Duration::from_millis(1500);
/// Within this distance the playhead counts as "on the beat".
const ON_BEAT_MS: f64 = 2.0;

fn slot_group(slot: u8) -> String {
    format!("[EffectRack1_EffectUnit4_Effect{slot}]")
}

fn deck_group(deck: u8) -> String {
    format!("[Channel{deck}]")
}

fn routing_key(deck: u8) -> String {
    format!("group_[Channel{deck}]_enable")
}

/// Grid clicks currently on, with what to restore when turning them off.
pub struct Clicks {
    deck: u8,
    slot: u8,
    loaded_by_us: bool,
    slot_was_enabled: f64,
    mix: f64,
    mix_mode: f64,
    unit_enabled: f64,
}

#[derive(Default)]
pub struct State {
    clicks: Option<Clicks>,
    /// Grid moves in 5 ms steps per deck since the clicks were turned on.
    moved_steps: HashMap<u8, i32>,
    last_tap: Option<Instant>,
}

pub type Shared = Mutex<State>;

/// Turns grid clicks on for `deck`, or off if they are on (for any deck).
pub fn toggle_clicks(ctx: &Context, deck: u8) -> bridge::Result<()> {
    let mut state = ctx.beatgrid.lock().unwrap();
    if let Some(clicks) = state.clicks.take() {
        let was_deck = clicks.deck;
        turn_off(&ctx.client, clicks)?;
        if was_deck == deck {
            ctx.speech.say(format!("Grid clicks off for deck {deck}"));
            return Ok(());
        }
    }
    let clicks = turn_on(&ctx.client, deck)?;
    state.clicks = Some(clicks);
    state.moved_steps.insert(deck, 0);
    ctx.speech.say(format!(
        "Grid clicks on for deck {deck}. Play the track: the clicks are the beat grid."
    ));
    Ok(())
}

fn turn_on(client: &Client, deck: u8) -> bridge::Result<Clicks> {
    let index = client.effect_index(METRONOME_ID)?;
    if index == 0 {
        return Err(Error(
            "The Metronome effect is not available. Enable it in Mixxx preferences, Effects.".into(),
        ));
    }
    // Reuse a slot that already holds the metronome, else take an empty one.
    let mut chosen = None;
    for slot in SLOTS {
        let group = slot_group(slot);
        let loaded = client.get(&group, "loaded")? != 0.0;
        let effect = client.get(&group, "loaded_effect")?.round() as i64;
        if loaded && effect == index {
            chosen = Some((slot, false));
            break;
        }
        if !loaded && chosen.is_none() {
            chosen = Some((slot, true));
        }
    }
    let Some((slot, load)) = chosen else {
        return Err(Error("Effect unit 4 is full. Remove an effect from it first.".into()));
    };
    let group = slot_group(slot);
    if load {
        client.set(&group, "loaded_effect", index as f64)?;
    }
    let clicks = Clicks {
        deck,
        slot,
        loaded_by_us: load,
        slot_was_enabled: client.get(&group, "enabled")?,
        mix: client.get(UNIT, "mix")?,
        mix_mode: client.get(UNIT, "mix_mode")?,
        unit_enabled: client.get(UNIT, "enabled")?,
    };
    client.set(&group, "button_parameter1", 1.0)?; // Sync: click on the grid
    client.set(&group, "enabled", 1.0)?;
    client.set(UNIT, "mix_mode", 0.0)?; // dry/wet: the metronome adds clicks to the input
    client.set(UNIT, "mix", 1.0)?;
    client.set(UNIT, "enabled", 1.0)?;
    client.set(UNIT, &routing_key(deck), 1.0)?;
    Ok(clicks)
}

fn turn_off(client: &Client, clicks: Clicks) -> bridge::Result<()> {
    let group = slot_group(clicks.slot);
    client.set(UNIT, &routing_key(clicks.deck), 0.0)?;
    client.set(&group, "enabled", clicks.slot_was_enabled)?;
    if clicks.loaded_by_us {
        client.set(&group, "clear", 1.0)?;
        client.set(&group, "clear", 0.0)?;
    }
    client.set(UNIT, "mix", clicks.mix)?;
    client.set(UNIT, "mix_mode", clicks.mix_mode)?;
    client.set(UNIT, "enabled", clicks.unit_enabled)?;
    Ok(())
}

/// Mixxx saves effect routing on exit. If it was closed with grid clicks on,
/// they would come back on the next start; switch any such routing off.
pub fn cleanup_on_start(client: &Client, decks: u8) {
    let Ok(index) = client.effect_index(METRONOME_ID) else { return };
    if index == 0 {
        return;
    }
    let has_metronome = SLOTS.into_iter().any(|slot| {
        let group = slot_group(slot);
        client.get(&group, "loaded").unwrap_or(0.0) != 0.0
            && client.get(&group, "loaded_effect").unwrap_or(0.0).round() as i64 == index
    });
    if !has_metronome {
        return;
    }
    for deck in 1..=decks {
        if client.get(UNIT, &routing_key(deck)).unwrap_or(0.0) != 0.0 {
            let _ = client.set(UNIT, &routing_key(deck), 0.0);
            crate::applog::line(format!("grid clicks left on for deck {deck} last time: turned off"));
        }
    }
}

/// Moves the grid by `steps` x 5 ms (positive = later) and says where it is.
pub fn move_grid(ctx: &Context, deck: u8, steps: i32) -> bridge::Result<()> {
    let group = deck_group(deck);
    check_track(&ctx.client, &group)?;
    ctx.client.set(&group, "beats_translate_move", f64::from(steps))?;
    ctx.client.set(&group, "beats_translate_move", 0.0)?;
    let total = {
        let mut state = ctx.beatgrid.lock().unwrap();
        let moved = state.moved_steps.entry(deck).or_insert(0);
        *moved += steps;
        *moved * MOVE_STEP_MS
    };
    let direction = if steps > 0 { "later" } else { "earlier" };
    let total_text = match total {
        0 => "back where it was".to_string(),
        t if t > 0 => format!("total plus {t} milliseconds"),
        t => format!("total minus {} milliseconds", -t),
    };
    ctx.speech.say(format!("{direction}, {total_text}"));
    Ok(())
}

/// Taps the tempo (needs at least 4 taps); speaks the result once tapping stops.
pub fn tap(ctx: &Context, deck: u8) -> bridge::Result<()> {
    let group = deck_group(deck);
    check_track(&ctx.client, &group)?;
    ctx.client.set(&group, "bpm_tap", 1.0)?;
    ctx.client.set(&group, "bpm_tap", 0.0)?;
    let now = Instant::now();
    ctx.beatgrid.lock().unwrap().last_tap = Some(now);
    let (client, speech) = (ctx.client.clone(), ctx.speech.clone());
    let state = ctx.beatgrid.clone();
    thread::spawn(move || {
        thread::sleep(TAP_SETTLE);
        if state.lock().unwrap().last_tap != Some(now) {
            return; // a later tap will report
        }
        speak_bpm(&client, &speech, &group, "tapped");
    });
    Ok(())
}

fn speak_bpm(client: &Arc<Client>, speech: &Speech, group: &str, prefix: &str) {
    if let Ok(bpm) = client.get(group, "file_bpm") {
        speech.say(format!("{prefix} {}", format::Format::BpmPrecise.speak(bpm)));
    }
}

/// Where the playhead is relative to the grid: "12 milliseconds after the beat".
pub fn say_offset(ctx: &Context, deck: u8) -> bridge::Result<()> {
    let group = deck_group(deck);
    check_track(&ctx.client, &group)?;
    let bpm = ctx.client.get(&group, "file_bpm")?;
    let distance = ctx.client.get(&group, "beat_distance")?;
    if bpm <= 0.0 {
        ctx.speech.say("This track has no beat grid");
        return Ok(());
    }
    ctx.speech.say(offset_text(distance, bpm));
    Ok(())
}

/// `distance` is Mixxx's beat_distance: 0 on a beat, 0.5 halfway to the next.
fn offset_text(distance: f64, bpm: f64) -> String {
    let beat_ms = 60_000.0 / bpm;
    let after = distance * beat_ms;
    let before = (1.0 - distance) * beat_ms;
    if after.min(before) <= ON_BEAT_MS {
        "On the beat".to_string()
    } else if after <= before {
        format!("{} milliseconds after the beat", after.round())
    } else {
        format!("{} milliseconds before the beat", before.round())
    }
}

fn check_track(client: &Client, group: &str) -> bridge::Result<()> {
    if client.get(group, "track_loaded")? == 0.0 {
        return Err(Error("no track loaded".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets() {
        // 120 BPM: 500 ms per beat.
        assert_eq!(offset_text(0.0, 120.0), "On the beat");
        assert_eq!(offset_text(0.024, 120.0), "12 milliseconds after the beat");
        assert_eq!(offset_text(0.98, 120.0), "10 milliseconds before the beat");
        assert_eq!(offset_text(0.999, 120.0), "On the beat");
    }
}
