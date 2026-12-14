use gpui::{Keystroke, Modifiers};

/// Parses a single space-delimited keystroke token (such as `space`, `shift-v`, `ctrl-d`, `?`, `!`)
/// into a GPUI `Keystroke` ready for `Window::dispatch_keystroke`.
pub fn parse_key_token(tok: &str) -> Result<Keystroke, String> {
    match tok {
        "space" | "SPC" | "<Space>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "space".into(),
            key_char: Some(" ".into()),
        }),
        "enter" | "return" | "RET" | "<CR>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "enter".into(),
            key_char: None,
        }),
        "escape" | "esc" | "ESC" | "<Esc>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "escape".into(),
            key_char: None,
        }),
        "tab" | "TAB" | "<Tab>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "tab".into(),
            key_char: None,
        }),
        "backspace" | "BS" | "<BS>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "backspace".into(),
            key_char: None,
        }),
        "?" | ">" | "<" | ":" | "/" | "!" | "," | ";" | "=" | "+" | "-" | "." | "_" => {
            Ok(Keystroke {
                modifiers: Modifiers::default(),
                key: tok.to_owned(),
                key_char: Some(tok.to_owned()),
            })
        }
        other => {
            if let Some(rest) = other.strip_prefix("shift-") {
                let upper = if rest.chars().count() == 1 {
                    rest.to_uppercase()
                } else {
                    rest.to_owned()
                };
                return Ok(Keystroke {
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                    key: rest.to_lowercase(),
                    key_char: (rest.chars().count() == 1).then_some(upper),
                });
            }
            if let Some(rest) = other.strip_prefix("ctrl-") {
                return Ok(Keystroke {
                    modifiers: Modifiers {
                        control: true,
                        ..Modifiers::default()
                    },
                    key: rest.to_lowercase(),
                    key_char: None,
                });
            }
            if other.chars().count() == 1 {
                let ch = other.chars().next().unwrap();
                let shift = ch.is_ascii_uppercase();
                return Ok(Keystroke {
                    modifiers: Modifiers {
                        shift,
                        ..Modifiers::default()
                    },
                    key: ch.to_lowercase().to_string(),
                    key_char: Some(other.to_owned()),
                });
            }
            match other.to_lowercase().as_str() {
                "left" | "right" | "up" | "down" | "home" | "end" | "delete" | "pageup"
                | "pagedown" => Ok(Keystroke {
                    modifiers: Modifiers::default(),
                    key: other.to_lowercase(),
                    key_char: None,
                }),
                _ => Err(format!("invalid key token `{other}`")),
            }
        }
    }
}

/// Parses a whitespace-separated key sequence into GPUI `Keystroke`s.
pub fn parse_key_sequence(seq: &str) -> Result<Vec<Keystroke>, String> {
    seq.split_whitespace().map(parse_key_token).collect()
}
