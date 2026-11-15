//! Library, marker, hotcue, effect and sampler actions that need more than
//! setting a control: they read several controls (or the plugin's view of the
//! library) and speak a summary.

use std::thread;
use std::time::Duration;

use crate::actions::Context;
use crate::bridge::{self, Error};
use crate::format;

const PREVIEW: &str = "[PreviewDeck1]";
/// Hotcues covered by "say hotcues" (the ones in the key editor).
const HOTCUES: u8 = 16;
/// Effect units shown by stock skins.
const EFFECT_UNITS: u8 = 2;
const EFFECT_SLOTS: u8 = 3;
/// Let Mixxx's engine apply a press before reading the result.
const SETTLE: Duration = Duration::from_millis(80);

fn deck_group(deck: u8) -> String {
    format!("[Channel{deck}]")
}

/// Mixxx's "no position" value for cue, loop and intro/outro markers.
const NO_POSITION: f64 = -1.0;

/// Mixxx positions are in samples of the interleaved stereo signal. Markers
/// can sit slightly before the track start (analysis puts the intro there),
/// so only -1 means "not set".
fn position_seconds(position: f64, sample_rate: f64) -> Option<f64> {
    (position != NO_POSITION && sample_rate > 0.0).then(|| (position / sample_rate / 2.0).max(0.0))
}

fn press(ctx: &Context, group: &str, key: &str) -> bridge::Result<()> {
    ctx.client.set(group, key, 1.0)?;
    thread::sleep(Duration::from_millis(30));
    ctx.client.set(group, key, 0.0)?;
    Ok(())
}

fn check_track(ctx: &Context, group: &str) -> bridge::Result<()> {
    if ctx.client.get(group, "track_loaded")? == 0.0 {
        return Err(Error("no track loaded".into()));
    }
    Ok(())
}

// --- Library ----------------------------------------------------------------

/// "Song, by Artist. 128 BPM, key A minor, 4:05. Track 3 of 120."
pub fn say_selected_track(ctx: &Context) -> bridge::Result<()> {
    let track = ctx.client.selected_track()?;
    ctx.speech.say(selected_track_text(&track));
    Ok(())
}

pub fn selected_track_text(track: &bridge::SelectedTrack) -> String {
    let field = |id: &str| {
        track
            .fields
            .get(id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && *s != "-")
            .map(str::to_string)
    };
    let mut parts = Vec::new();
    match (field("title"), field("artist")) {
        (Some(title), Some(artist)) => parts.push(format!("{title}, by {artist}")),
        (Some(title), None) => parts.push(title),
        (None, Some(artist)) => parts.push(format!("by {artist}")),
        (None, None) => parts.push("Untitled track".to_string()),
    }
    let mut details = Vec::new();
    if let Some(bpm) = field("bpm").and_then(|b| b.parse::<f64>().ok()).filter(|b| *b > 0.0) {
        details.push(format::bpm(bpm));
    }
    if let Some(key) = field("key") {
        details.push(format!("key {key}"));
    }
    if let Some(duration) = field("duration") {
        details.push(duration);
    }
    if !details.is_empty() {
        parts.push(details.join(", "));
    }
    if track.rows > 0 {
        parts.push(format!("Track {} of {}", track.row, track.rows));
    }
    parts.join(". ")
}

/// Plays the selected library track in the preview deck, or stops the preview.
pub fn preview_toggle(ctx: &Context) -> bridge::Result<()> {
    if ctx.client.get(PREVIEW, "play")? != 0.0 {
        ctx.client.set(PREVIEW, "play", 0.0)?;
        ctx.speech.say("Preview stopped");
        return Ok(());
    }
    let track = ctx.client.selected_track()?;
    press(ctx, PREVIEW, "LoadSelectedTrackAndPlay")?;
    let title = track.fields.get("title").cloned().unwrap_or_default();
    ctx.speech.say(format!("Preview {title}"));
    Ok(())
}

// --- Markers and hotcues ------------------------------------------------------

/// Presses a marker control (loop in/out, intro start, outro end...) and says
/// what happened, e.g. "loop in 0:12", "intro start set at 0:05",
/// "jumped to outro end, 3:58". "_activate" controls jump to a marker that is
/// already set and set it otherwise; the others always set it.
pub fn marker(ctx: &Context, deck: u8, control: &str, position: &str, label: &str) -> bridge::Result<()> {
    let group = deck_group(deck);
    check_track(ctx, &group)?;
    let rate = ctx.client.get(&group, "track_samplerate")?;
    let before = position_seconds(ctx.client.get(&group, position)?, rate);
    press(ctx, &group, control)?;
    thread::sleep(SETTLE);
    let after = position_seconds(ctx.client.get(&group, position)?, rate);
    ctx.speech.say(marker_text(label, control.ends_with("_activate"), before, after));
    if after.is_some() && let Some((clear, label)) = clear_control(control, label) {
        *ctx.last_marker.lock().unwrap() = Some(LastMarker { deck, clear, label });
    }
    Ok(())
}

/// A marker that "clear marker" would remove.
#[derive(Debug, Clone, PartialEq)]
pub struct LastMarker {
    deck: u8,
    clear: String,
    label: String,
}

/// The control that clears what a marker key set, and its spoken name:
/// "intro_start_activate" -> "intro_start_clear"; loop in/out -> the loop.
fn clear_control(control: &str, label: &str) -> Option<(String, String)> {
    if let Some(name) = control.strip_suffix("_activate") {
        return Some((format!("{name}_clear"), label.to_string()));
    }
    matches!(control, "loop_in" | "loop_out").then(|| ("loop_remove".to_string(), "loop".to_string()))
}

pub fn clear_marker(ctx: &Context) -> bridge::Result<()> {
    let Some(marker) = ctx.last_marker.lock().unwrap().take() else {
        ctx.speech.say("No marker to clear. Set or jump to a marker first.");
        return Ok(());
    };
    press(ctx, &deck_group(marker.deck), &marker.clear)?;
    let deck = if marker.deck == ctx.deck() { String::new() } else { format!("Deck {} ", marker.deck) };
    ctx.speech.say(format!("{deck}{} cleared", marker.label));
    Ok(())
}

fn marker_text(label: &str, activate: bool, before: Option<f64>, after: Option<f64>) -> String {
    match (activate, before, after) {
        (_, _, None) => format!("{label} not set"),
        (true, Some(_), Some(at)) => format!("jumped to {label}, {}", format::time(at)),
        (true, None, Some(at)) => format!("{label} set at {}", format::time(at)),
        (false, _, Some(at)) => format!("{label} {}", format::time(at)),
    }
}

/// "Hotcue 1 0:00, hotcue 3 1:12" or "No hotcues".
pub fn say_hotcues(ctx: &Context, deck: u8) -> bridge::Result<()> {
    let group = deck_group(deck);
    check_track(ctx, &group)?;
    let rate = ctx.client.get(&group, "track_samplerate")?;
    let mut set = Vec::new();
    for n in 1..=HOTCUES {
        if ctx.client.get(&group, &format!("hotcue_{n}_status"))? == 0.0 {
            continue;
        }
        let position = ctx.client.get(&group, &format!("hotcue_{n}_position"))?;
        match position_seconds(position, rate) {
            Some(seconds) => set.push(format!("hotcue {n} {}", format::time(seconds))),
            None => set.push(format!("hotcue {n}")),
        }
    }
    ctx.speech.say(if set.is_empty() {
        crate::announcer::on_deck(ctx, deck, "no hotcues")
    } else if deck == ctx.deck() {
        crate::announcer::capitalize(&set.join(", "))
    } else {
        format!("Deck {deck}: {}", set.join(", "))
    });
    Ok(())
}

// --- Effects --------------------------------------------------------------------

/// "Effect unit 1, on deck 1: Echo on, Reverb off. Effect unit 2: empty."
pub fn say_effects(ctx: &Context) -> bridge::Result<()> {
    let decks = ctx.client.get("[App]", "num_decks").map(|n| n.round() as u8).unwrap_or(2);
    let mut units = Vec::new();
    for unit in 1..=EFFECT_UNITS {
        let unit_group = format!("[EffectRack1_EffectUnit{unit}]");
        let assigned: Vec<String> = (1..=decks)
            .filter(|deck| {
                ctx.client
                    .get(&unit_group, &format!("group_[Channel{deck}]_enable"))
                    .unwrap_or(0.0)
                    != 0.0
            })
            .map(|deck| deck.to_string())
            .collect();
        let mut effects = Vec::new();
        for slot in 1..=EFFECT_SLOTS {
            let slot_group = format!("[EffectRack1_EffectUnit{unit}_Effect{slot}]");
            if ctx.client.get(&slot_group, "loaded")? == 0.0 {
                continue;
            }
            let index = ctx.client.get(&slot_group, "loaded_effect")?.round() as i64;
            let name = ctx.client.effect_name(index)?;
            let on = ctx.client.get(&slot_group, "enabled")? != 0.0;
            effects.push(format!("{name} {}", if on { "on" } else { "off" }));
        }
        let routing = match assigned.len() {
            0 => String::new(),
            1 => format!(", on deck {}", assigned[0]),
            _ => format!(", on decks {}", assigned.join(" and ")),
        };
        let content = if effects.is_empty() { "empty".to_string() } else { effects.join(", ") };
        units.push(format!("Effect unit {unit}{routing}: {content}"));
    }
    ctx.speech.say(units.join(". "));
    Ok(())
}

/// Next or previous effect in a slot: "Effect unit 1: Echo".
pub fn change_effect(ctx: &Context, slot_group: &str, control: &str) -> bridge::Result<()> {
    press(ctx, slot_group, control)?;
    thread::sleep(SETTLE);
    // "[EffectRack1_EffectUnit2_Effect3]" -> unit 2, slot 3
    let mut numbers = slot_group
        .strip_prefix("[EffectRack1_EffectUnit")
        .unwrap_or("")
        .trim_end_matches(']')
        .split("_Effect");
    let unit = numbers.next().filter(|n| !n.is_empty()).unwrap_or("?");
    let slot = numbers.next().map(|n| format!(" slot {n}")).unwrap_or_default();
    let name = if ctx.client.get(slot_group, "loaded")? == 0.0 {
        "no effect".to_string()
    } else {
        let index = ctx.client.get(slot_group, "loaded_effect")?.round() as i64;
        ctx.client.effect_name(index)?
    };
    ctx.speech.say(format!("Effect unit {unit}{slot}: {name}"));
    Ok(())
}

// --- Samplers ---------------------------------------------------------------------

pub fn stop_samplers(ctx: &Context) -> bridge::Result<()> {
    let count = ctx.client.get("[App]", "num_samplers")?.round() as u32;
    for n in 1..=count {
        let group = format!("[Sampler{n}]");
        if ctx.client.get(&group, "play").unwrap_or(0.0) != 0.0 {
            press(ctx, &group, "stop")?;
        }
    }
    ctx.speech.say("Samplers stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn track(fields: &[(&str, &str)], row: u64, rows: u64) -> bridge::SelectedTrack {
        bridge::SelectedTrack {
            fields: fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>(),
            row,
            rows,
            selected: 1,
        }
    }

    #[test]
    fn selected_track_texts() {
        let t = track(&[("title", "Song"), ("artist", "Band"), ("bpm", "128.0"), ("key", "Am"), ("duration", "4:05")], 3, 120);
        assert_eq!(selected_track_text(&t), "Song, by Band. 128 BPM, key Am, 4:05. Track 3 of 120");
        let t = track(&[("title", "Tone"), ("bpm", "-"), ("artist", "")], 1, 1);
        assert_eq!(selected_track_text(&t), "Tone. Track 1 of 1");
        let t = track(&[], 0, 0);
        assert_eq!(selected_track_text(&t), "Untitled track");
    }

    #[test]
    fn positions_from_samples() {
        assert_eq!(position_seconds(88200.0, 44100.0), Some(1.0));
        assert_eq!(position_seconds(-1.0, 44100.0), None);
        assert_eq!(position_seconds(-648.0, 44100.0), Some(0.0)); // intro before the start
        assert_eq!(position_seconds(100.0, 0.0), None);
    }

    #[test]
    fn marker_clear_controls() {
        assert_eq!(
            clear_control("intro_end_activate", "intro end"),
            Some(("intro_end_clear".to_string(), "intro end".to_string()))
        );
        assert_eq!(clear_control("loop_out", "loop out"), Some(("loop_remove".to_string(), "loop".to_string())));
        assert_eq!(clear_control("hotcue_1_set", "x"), None);
    }

    #[test]
    fn marker_texts() {
        assert_eq!(marker_text("intro start", true, None, Some(5.0)), "intro start set at 0:05");
        assert_eq!(marker_text("outro end", true, Some(238.0), Some(238.0)), "jumped to outro end, 3:58");
        assert_eq!(marker_text("loop in", false, None, Some(12.0)), "loop in 0:12");
        assert_eq!(marker_text("loop out", false, Some(3.0), None), "loop out not set");
    }
}
