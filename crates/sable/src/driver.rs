use gpui::{Keystroke, Modifiers};

/// Parses a single space-delimited keystroke token (such as `space`, `shift-v`, `ctrl-d`, `?`, `!`)
/// into a GPUI `Keystroke` ready for `Window::dispatch_keystroke`.
pub fn parse_key_token(tok: &str) -> Result<Keystroke, String> {
    // Named tokens follow keycap spelling. A single letter retains its
    // case because g and G are different commands.
    let folded;
    let tok = if tok.len() > 1 {
        folded = tok.to_ascii_lowercase();
        folded.as_str()
    } else {
        tok
    };
    match tok {
        "space" | "spc" | "<space>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "space".into(),
            key_char: Some(" ".into()),
        }),
        "enter" | "return" | "ret" | "<cr>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "enter".into(),
            key_char: None,
        }),
        "escape" | "esc" | "<esc>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "escape".into(),
            key_char: None,
        }),
        "tab" | "<tab>" => Ok(Keystroke {
            modifiers: Modifiers::default(),
            key: "tab".into(),
            key_char: None,
        }),
        "backspace" | "bs" | "<bs>" => Ok(Keystroke {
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
            if let Some(rest) = other.strip_prefix("alt-") {
                return Ok(Keystroke {
                    modifiers: Modifiers {
                        alt: true,
                        ..Modifiers::default()
                    },
                    key: rest.to_owned(),
                    key_char: None,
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
            match other {
                "f7" | "f8" | "left" | "right" | "up" | "down" | "home" | "end" | "delete"
                | "pageup" | "pagedown" => Ok(Keystroke {
                    modifiers: Modifiers::default(),
                    key: other.to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_key_can_be_written_as_it_appears_on_screen() {
        for name in ["Enter", "Escape", "Tab", "Shift-Tab", "Backspace", "Space"] {
            let a = parse_key_token(name).unwrap();
            let b = parse_key_token(&name.to_ascii_lowercase()).unwrap();
            assert_eq!(a.key, b.key);
            assert_eq!(a.modifiers.shift, b.modifiers.shift);
            assert_eq!(a.key_char, b.key_char);
        }
        assert_eq!(parse_key_token("G").unwrap().key_char.as_deref(), Some("G"));
        assert_eq!(parse_key_token("g").unwrap().key_char.as_deref(), Some("g"));
        assert!(parse_key_sequence("g NoSuchKey").is_err());
    }
}
