//! Turning Mixxx control values into short spoken text.

/// How a value should be spoken. Values with `Parameter` in their doc are
/// normalized 0..1 knob positions; the rest are raw control values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Parameter as 0-100%.
    Percent,
    /// Parameter relative to the center: "center", "+30%", "-50%" (EQ, filter, gain).
    Offset,
    /// Parameter as left/center/right (crossfader).
    Balance,
    /// Parameter as cue/main shares (headphone mix: 0 = cue only, 1 = main only).
    CueMain,
    /// 0 = off, anything else = on.
    OnOff,
    /// Seconds as m:ss.
    Time,
    Bpm,
    /// BPM with two decimals, for beat grid editing (steps of 0.01).
    BpmPrecise,
    /// Mixxx ChromaticKey number.
    Key,
    Number,
    /// A number of beats: "4 beats", "1 beat", "0.5 beats".
    Beats,
}

impl Format {
    pub fn parse(name: &str) -> Option<Format> {
        Some(match name {
            "percent" => Format::Percent,
            "offset" => Format::Offset,
            "balance" => Format::Balance,
            "cue_main" => Format::CueMain,
            "onoff" => Format::OnOff,
            "time" => Format::Time,
            "bpm" => Format::Bpm,
            "bpm_precise" => Format::BpmPrecise,
            "key" => Format::Key,
            "number" => Format::Number,
            "beats" => Format::Beats,
            _ => return None,
        })
    }

    /// True if this format expects the normalized parameter rather than the value.
    pub fn uses_parameter(self) -> bool {
        matches!(self, Format::Percent | Format::Offset | Format::Balance | Format::CueMain)
    }

    pub fn speak(self, v: f64) -> String {
        match self {
            Format::Percent => format!("{}%", (v * 100.0).round()),
            Format::Offset => {
                let offset = ((v - 0.5) * 200.0).round();
                if offset == 0.0 {
                    "center".to_string()
                } else {
                    format!("{offset:+}%")
                }
            }
            Format::Balance => {
                let offset = ((v - 0.5) * 200.0).round();
                if offset == 0.0 {
                    "center".to_string()
                } else if offset < 0.0 {
                    format!("left {}%", -offset)
                } else {
                    format!("right {offset}%")
                }
            }
            Format::CueMain => {
                let main = (v * 100.0).round();
                if main == 50.0 {
                    "center".to_string()
                } else {
                    format!("cue {}%, main {main}%", 100.0 - main)
                }
            }
            Format::OnOff => if v != 0.0 { "on" } else { "off" }.to_string(),
            Format::Time => time(v),
            Format::Bpm => bpm(v),
            Format::BpmPrecise if v <= 0.0 => "no BPM".into(),
            Format::BpmPrecise => format!("{v:.2} BPM"),
            Format::Key => key(v),
            Format::Number => number(v),
            Format::Beats => beats(v),
        }
    }
}

pub fn time(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn bpm(v: f64) -> String {
    format!("{} BPM", number((v * 10.0).round() / 10.0))
}

/// "4", "0.5", "127.5": no trailing zeros.
pub fn number(v: f64) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// "4 beats", "1 beat".
pub fn beats(v: f64) -> String {
    let n = number(v);
    if n == "1" { "1 beat".to_string() } else { format!("{n} beats") }
}

/// Mixxx `mixxx::track::io::key::ChromaticKey`: 1-12 major from C,
/// 13-24 minor from C, 0 invalid. Spoken with the Camelot code DJs use.
pub fn key(v: f64) -> String {
    const NAMES: [&str; 12] = [
        "C", "D flat", "D", "E flat", "E", "F", "F sharp", "G", "A flat", "A", "B flat", "B",
    ];
    const MINOR_NAMES: [&str; 12] = [
        "C", "C sharp", "D", "E flat", "E", "F", "F sharp", "G", "G sharp", "A", "B flat", "B",
    ];
    const MAJOR_CAMELOT: [u8; 12] = [8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1];
    const MINOR_CAMELOT: [u8; 12] = [5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10];
    let k = v.round() as i64;
    match k {
        1..=12 => {
            let i = (k - 1) as usize;
            format!("{} major, {}B", NAMES[i], MAJOR_CAMELOT[i])
        }
        13..=24 => {
            let i = (k - 13) as usize;
            format!("{} minor, {}A", MINOR_NAMES[i], MINOR_CAMELOT[i])
        }
        _ => "no key".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats() {
        assert_eq!(Format::Beats.speak(4.0), "4 beats");
        assert_eq!(Format::Beats.speak(1.0), "1 beat");
        assert_eq!(Format::Beats.speak(0.5), "0.5 beats");
    }

    #[test]
    fn formats() {
        assert_eq!(time(92.4), "1:32");
        assert_eq!(bpm(127.96), "128 BPM");
        assert_eq!(bpm(127.46), "127.5 BPM");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(4.0), "4");
        assert_eq!(key(22.0), "A minor, 8A");
        assert_eq!(key(1.0), "C major, 8B");
        assert_eq!(key(0.0), "no key");
        assert_eq!(Format::Balance.speak(0.5), "center");
        assert_eq!(Format::Balance.speak(0.25), "left 50%");
        assert_eq!(Format::Offset.speak(0.65), "+30%");
        assert_eq!(Format::CueMain.speak(0.5), "center");
        assert_eq!(Format::CueMain.speak(0.25), "cue 75%, main 25%");
        assert_eq!(Format::Percent.speak(0.756), "76%");
        assert_eq!(Format::BpmPrecise.speak(127.987), "127.99 BPM");
        assert_eq!(Format::BpmPrecise.speak(0.0), "no BPM");
    }
}
