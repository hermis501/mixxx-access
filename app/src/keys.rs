//! Parsing of hotkey strings like "ctrl+alt+shift+f1", and back.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: HOT_KEY_MODIFIERS,
    pub vk: u32,
}

impl std::hash::Hash for Hotkey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.modifiers.0, self.vk).hash(state);
    }
}

impl Hotkey {
    pub fn ctrl(&self) -> bool {
        self.modifiers.0 & MOD_CONTROL.0 != 0
    }

    pub fn alt(&self) -> bool {
        self.modifiers.0 & MOD_ALT.0 != 0
    }

    pub fn shift(&self) -> bool {
        self.modifiers.0 & MOD_SHIFT.0 != 0
    }

    pub fn win(&self) -> bool {
        self.modifiers.0 & MOD_WIN.0 != 0
    }

    /// The config spelling: "ctrl+alt+shift+p".
    pub fn canonical(&self) -> String {
        let mut parts = Vec::new();
        for (on, name) in [(self.ctrl(), "ctrl"), (self.alt(), "alt"), (self.shift(), "shift"), (self.win(), "win")] {
            if on {
                parts.push(name.to_string());
            }
        }
        parts.push(key_name(self.vk).unwrap_or("?").to_string());
        parts.join("+")
    }
}

/// Named keys besides letters, digits and F1-F24. Punctuation is named after
/// its US layout character (VK_OEM_*); other layouts use the same places.
const NAMED: &[(&str, u32)] = &[
    ("up", 0x26),
    ("down", 0x28),
    ("left", 0x25),
    ("right", 0x27),
    ("space", 0x20),
    ("enter", 0x0D),
    ("tab", 0x09),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("insert", 0x2D),
    ("delete", 0x2E),
    ("escape", 0x1B),
    ("backspace", 0x08),
    ("comma", 0xBC),
    ("period", 0xBE),
    ("minus", 0xBD),
    ("plus", 0xBB),
    ("semicolon", 0xBA),
    ("quote", 0xDE),
    ("slash", 0xBF),
    ("backslash", 0xDC),
    ("backquote", 0xC0),
    ("openbracket", 0xDB),
    ("closebracket", 0xDD),
    ("pause", 0x13),
    ("scrolllock", 0x91),
    ("printscreen", 0x2C),
];

pub fn parse(text: &str) -> Result<Hotkey, String> {
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    let mut vk = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            "win" => modifiers |= MOD_WIN,
            key => {
                if vk.is_some() {
                    return Err(format!("'{text}': more than one key"));
                }
                vk = Some(virtual_key(key).ok_or_else(|| format!("'{text}': unknown key '{key}'"))?);
            }
        }
    }
    let vk = vk.ok_or_else(|| format!("'{text}': no key given"))?;
    Ok(Hotkey { modifiers, vk })
}

/// "Ctrl+Alt+P" or "ctrl+alt+p" -> "ctrl+alt+p"; unparsable text unchanged.
#[cfg(test)]
pub fn normalize(text: &str) -> String {
    parse(text).map(|k| k.canonical()).unwrap_or_else(|_| text.to_string())
}

fn virtual_key(name: &str) -> Option<u32> {
    let bytes = name.as_bytes();
    if bytes.len() == 1 && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return Some(bytes[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, vk)| *vk)
}

/// Config name of a virtual key, if Mixxx Access supports it.
pub fn key_name(vk: u32) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r",
        "s", "t", "u", "v", "w", "x", "y", "z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const FKEYS: [&str; 24] = [
        "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14",
        "f15", "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24",
    ];
    match vk {
        0x41..=0x5A => Some(LETTERS[(vk - 0x41) as usize]),
        0x30..=0x39 => Some(DIGITS[(vk - 0x30) as usize]),
        0x70..=0x87 => Some(FKEYS[(vk - 0x70) as usize]),
        _ => NAMED.iter().find(|(_, v)| *v == vk).map(|(n, _)| *n),
    }
}

/// Every key name, in the order the key editor offers them.
pub fn all_key_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = (0x41..=0x5A).chain(0x30..=0x39).filter_map(key_name).collect();
    names.extend((0x70..=0x87).filter_map(key_name));
    names.extend(NAMED.iter().map(|(n, _)| *n));
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_and_keys() {
        let k = parse("ctrl+alt+shift+f1").unwrap();
        assert_eq!(k.modifiers, MOD_CONTROL | MOD_ALT | MOD_SHIFT);
        assert_eq!(k.vk, 0x70);
        assert_eq!(parse("Ctrl+Alt+P").unwrap().vk, 'P' as u32);
        assert_eq!(parse("ctrl+alt+comma").unwrap().vk, 0xBC);
        assert_eq!(parse("ctrl+alt+openbracket").unwrap().vk, 0xDB);
        assert_eq!(parse("ctrl+alt+backspace").unwrap().vk, 0x08);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse("ctrl+alt").is_err());
        assert!(parse("ctrl+alt+p+q").is_err());
        assert!(parse("ctrl+alt+bogus").is_err());
    }

    #[test]
    fn canonical_round_trip() {
        assert_eq!(normalize("Shift+Ctrl+Alt+P"), "ctrl+alt+shift+p");
        assert_eq!(normalize("alt+f12"), "alt+f12");
        for name in all_key_names() {
            let text = format!("ctrl+{name}");
            assert_eq!(parse(&text).unwrap().canonical(), text);
        }
    }
}
