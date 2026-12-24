//! Lex the original bytes once. A soft row can start halfway through a string.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceSyntax {
    #[default]
    Plain,
    Json,
    Diff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ink {
    Text,
    Key,
    String,
    Number,
    Literal,
    Meta,
    Addition,
    Removal,
}

impl Ink {
    pub(super) fn color(self, c: &crate::theme::ThemeColors) -> gpui::Hsla {
        match self {
            Self::Text => c.fg,
            Self::Key => c.info,
            Self::String => c.secondary,
            Self::Addition => c.success,
            Self::Number => c.warning,
            Self::Literal => c.accent,
            Self::Meta => c.fg_muted,
            Self::Removal => c.danger,
        }
    }
}

pub(super) type Token = (Range<usize>, Ink);

impl SourceSyntax {
    pub(super) fn tokens(self, source: &str) -> Vec<Token> {
        match self {
            Self::Plain => Vec::new(),
            Self::Json => json(source),
            Self::Diff => {
                let mut offset = 0;
                source
                    .split_inclusive('\n')
                    .map(|line| {
                        let start = offset;
                        offset += line.len();
                        let ink = if line.starts_with("+++ ") || line.starts_with("--- ") {
                            Ink::Meta
                        } else if line.starts_with('+') {
                            Ink::Addition
                        } else if line.starts_with('-') {
                            Ink::Removal
                        } else if line.starts_with("@@") {
                            Ink::Literal
                        } else {
                            Ink::Text
                        };
                        (start..offset, ink)
                    })
                    .collect()
            }
        }
    }
}

// Best-effort lexical highlighting for incomplete input. Structural punctuation
// is ASCII, so all emitted offsets lie on UTF-8 boundaries.
fn json(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut result = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let b = bytes[i];
        i += 1;
        let ink = match b {
            b'"' => {
                while let Some(&c) = bytes.get(i) {
                    if matches!(c, b'\r' | b'\n') {
                        break;
                    }
                    i += 1;
                    if c == b'"' {
                        break;
                    }
                    if c == b'\\' && bytes.get(i).is_some_and(|b| !matches!(b, b'\r' | b'\n')) {
                        i += 1;
                    }
                }
                if source[i..].trim_start().starts_with(':') {
                    Ink::Key
                } else {
                    Ink::String
                }
            }
            b'-' | b'0'..=b'9' | b'a'..=b'z' => {
                while bytes
                    .get(i)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
                {
                    i += 1;
                }
                match &source[start..i] {
                    "true" | "false" | "null" => Ink::Literal,
                    n if n.parse::<serde_json::Number>().is_ok() => Ink::Number,
                    _ => continue,
                }
            }
            _ => continue,
        };
        result.push((start..i, ink));
    }
    result
}

/// Convert original token boundaries to rendered byte lengths.
/// Every expanded tab consumes exactly one source byte.
pub(super) fn runs(tokens: &[Token], map: &selection::RowMap, len: usize) -> Vec<(usize, Ink)> {
    let mut result = Vec::new();
    let mut end = 0;
    let mut add = |next: usize, ink| {
        if next > end {
            result.push((next - end, ink));
            end = next;
        }
    };
    let mut extra = 0;
    let mut tabs = map.tabs.iter().peekable();
    let mut display = |byte: usize| {
        let offset = byte.saturating_sub(map.start);
        while let Some(tab) = tabs.next_if(|tab| tab.start < offset + extra) {
            extra += tab.len() - 1;
        }
        (offset + extra).min(len)
    };
    let first = tokens.partition_point(|(range, _)| range.end <= map.start);
    for (range, ink) in &tokens[first..] {
        let from = display(range.start);
        if from == len {
            break;
        }
        add(from, Ink::Text);
        add(display(range.end), *ink);
    }
    add(len, Ink::Text);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ink::*;

    #[test]
    fn json_understands_escapes_non_ascii_keys_literals_and_numbers() {
        let sample = r#"{"駅" : "quote \" and \\ and :","k"
: [true, false, null, -0.35E+4, 0, 8], "end": "unfinished"#;
        let pieces: Vec<_> = json(sample)
            .into_iter()
            .map(|(r, ink)| (&sample[r], ink))
            .collect();
        assert_eq!(
            pieces,
            [
                ("\"駅\"", Key),
                (r#""quote \" and \\ and :""#, String),
                ("\"k\"", Key),
                ("true", Literal),
                ("false", Literal),
                ("null", Literal),
                ("-0.35E+4", Number),
                ("0", Number),
                ("8", Number),
                ("\"end\"", Key),
                ("\"unfinished", String)
            ]
        );
        assert!(json("trueish -..e0 0b1").is_empty());
    }

    #[test]
    fn diff_preserves_headers_and_real_signs() {
        let patch = "--- a/a\n+++ b/a\n@@ -1 +1 @@\n---i\n+++i\n unchanged";
        assert_eq!(
            SourceSyntax::Diff
                .tokens(patch)
                .iter()
                .map(|t| t.1)
                .collect::<Vec<_>>(),
            [Meta, Meta, Literal, Removal, Addition, Text]
        );
    }
}
