//! Plain-text list of the default keys and of every function (KEYS.txt in
//! releases), generated from the catalog so the documentation can't drift
//! from the code.

use crate::catalog;

pub fn default_key_list() -> Result<String, String> {
    let mut out = String::new();
    out.push_str("Mixxx Access - keys\n");
    out.push_str("===================\n\n");
    out.push_str("These keys work while a Mixxx window is in the foreground.\n");
    out.push_str("\"Current deck\" is the deck chosen with Ctrl+Alt+1 to Ctrl+Alt+4.\n");
    out.push_str("Press Ctrl+Alt+F12 in Mixxx to hear what any key does without using it.\n");
    out.push_str("Press Ctrl+Alt+Shift+F12 to open the key editor, where every function\n");
    out.push_str("below can get a key (also one tied to a single deck), or lose one.\n");
    out.push_str("\nSome keys do more when you hold them down:\n");
    out.push_str("- Functions named \"while held\" last as long as you hold the key, like\n");
    out.push_str("  the buttons of a DJ controller (nudge, fast rewind and forward, loop\n");
    out.push_str("  rolls). Cue (Ctrl+Alt+C) plays from the cue point while held.\n");
    out.push_str(&format!("- Keys marked \"{REPEATS}\" repeat while you hold them (volume,\n"));
    out.push_str("  EQ, filter, tempo, moving the beat grid...).\n");

    for category in catalog::categories() {
        let functions: Vec<_> = catalog::all()
            .iter()
            .filter(|f| f.category == category && !f.default_keys.is_empty())
            .collect();
        if functions.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{category}\n{}\n", "-".repeat(category.len())));
        for f in functions {
            let keys: Vec<String> = f.default_keys.iter().map(|k| pretty_key(k)).collect();
            let note = if repeats(f) { format!(" ({REPEATS})") } else { String::new() };
            out.push_str(&format!("{}: {}{note}\n", keys.join(", "), f.name));
        }
    }

    let title = "Functions without a default key";
    out.push_str(&format!("\n\n{title}\n{}\n", "=".repeat(title.len())));
    out.push_str("Give them a key in the key editor.\n");
    for category in catalog::categories() {
        let functions: Vec<_> = catalog::all()
            .iter()
            .filter(|f| f.category == category && f.default_keys.is_empty())
            .collect();
        if functions.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{category}\n{}\n", "-".repeat(category.len())));
        for f in functions {
            let note = if repeats(f) { format!(" ({REPEATS})") } else { String::new() };
            out.push_str(&format!("{}{note}\n", f.name));
        }
    }
    Ok(out)
}

const REPEATS: &str = "repeats when held";

/// Whether holding a key of this function repeats it (as the key map does).
fn repeats(f: &catalog::Function) -> bool {
    f.binding.repeat.unwrap_or_else(|| f.action.repeats())
}

/// "ctrl+alt+shift+pageup" -> "Ctrl+Alt+Shift+Page Up"
pub fn pretty_key(key: &str) -> String {
    key.split('+')
        .map(|part| {
            let part = part.trim().to_ascii_lowercase();
            let named = match part.as_str() {
                "ctrl" | "control" => "Ctrl",
                "alt" => "Alt",
                "shift" => "Shift",
                "win" => "Windows",
                "pageup" => "Page Up",
                "pagedown" => "Page Down",
                "comma" => "Comma",
                "period" => "Period",
                "minus" => "Minus",
                "plus" => "Plus",
                "openbracket" => "Open Bracket",
                "closebracket" => "Close Bracket",
                "semicolon" => "Semicolon",
                "quote" => "Quote",
                "slash" => "Slash",
                "backslash" => "Backslash",
                "backquote" => "Backquote",
                "backspace" => "Backspace",
                "scrolllock" => "Scroll Lock",
                "printscreen" => "Print Screen",
                _ => "",
            };
            if !named.is_empty() {
                return named.to_string();
            }
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_keys() {
        assert_eq!(pretty_key("ctrl+alt+shift+pageup"), "Ctrl+Alt+Shift+Page Up");
        assert_eq!(pretty_key("ctrl+alt+f12"), "Ctrl+Alt+F12");
        assert_eq!(pretty_key("ctrl+alt+p"), "Ctrl+Alt+P");
        assert_eq!(pretty_key("ctrl+alt+backquote"), "Ctrl+Alt+Backquote");
    }

    #[test]
    fn key_list_has_every_function() {
        let list = default_key_list().unwrap();
        let keyed = catalog::all().iter().filter(|f| !f.default_keys.is_empty()).count();
        let (with_keys, without) = list.split_once("Functions without a default key").unwrap();
        assert_eq!(with_keys.lines().filter(|l| l.starts_with("Ctrl+")).count(), keyed);
        assert!(with_keys.contains("\nTransport\n"));
        assert!(with_keys.contains("Ctrl+Alt+P: Play / pause\n"));
        assert!(with_keys.contains("Ctrl+Alt+R: Tempo up (repeats when held)\n"));
        assert!(with_keys.contains("Ctrl+Alt+Semicolon: Nudge slower while held\n"));
        assert!(without.contains(&catalog::by_id("sampler_16_start").unwrap().name));
    }
}
