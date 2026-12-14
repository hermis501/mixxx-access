//! Key names as people read them: "ctrl+alt+pageup" -> "Ctrl+Alt+Page Up".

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
}
