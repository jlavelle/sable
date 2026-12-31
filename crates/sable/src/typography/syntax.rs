//! Lex the original bytes once. A soft row can start halfway through a string.
use super::*;

/// Presentation hints for shell, JavaScript, TypeScript, Rust, JSON and diff.
/// Plain is the default for unknown content. Highlighting is not validation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceSyntax {
    #[default]
    Plain,
    Json,
    Diff,
    Shell,
    JavaScript,
    TypeScript,
    Rust,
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
    /// Map a language hint to a presentation, leaving unknown hints plain.
    pub fn from_hint(hint: &str) -> Self {
        match hint.trim().to_ascii_lowercase().as_str() {
            "sh" | "shell" | "bash" | "zsh" => Self::Shell,
            "js" | "javascript" | "jsx" => Self::JavaScript,
            "ts" | "typescript" | "tsx" => Self::TypeScript,
            "rs" | "rust" => Self::Rust,
            "json" => Self::Json,
            "diff" | "patch" => Self::Diff,
            _ => Self::Plain,
        }
    }

    pub(super) fn tokens(self, source: &str) -> Vec<Token> {
        match self {
            Self::Plain => Vec::new(),
            Self::Json => json(source),
            Self::Shell | Self::JavaScript | Self::TypeScript | Self::Rust => code(source, self),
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

fn code(source: &str, language: SourceSyntax) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let b = bytes[i];
        let shell = language == SourceSyntax::Shell;
        let boundary =
            i == 0 || bytes[i - 1].is_ascii_whitespace() || b";&|()".contains(&bytes[i - 1]);
        let ink = if (shell && boundary && b == b'#') || (!shell && bytes[i..].starts_with(b"//")) {
            i += 1;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            Ink::Meta
        } else if !shell && bytes[i..].starts_with(b"/*") {
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if language == SourceSyntax::Rust && bytes[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if bytes[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Ink::Meta
        } else if language == SourceSyntax::Rust
            && b == b'\''
            && bytes
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
            && bytes.get(i + 2) != Some(&b'\'')
        {
            i += 1;
            continue;
        } else if matches!(b, b'"' | b'\'' | b'`') {
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                i += 1;
                if c == b'\\' && i < bytes.len() {
                    i += 1;
                } else if c == b {
                    break;
                }
            }
            Ink::String
        } else if b.is_ascii_digit() {
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'_'))
            {
                i += 1;
            }
            Ink::Number
        } else if b.is_ascii_alphabetic() || b == b'_' {
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &source[start..i];
            let keywords = match language {
                SourceSyntax::Shell => {
                    " if then else elif fi for while do done case esac in function local export readonly return "
                }
                SourceSyntax::Rust => {
                    " fn let mut pub impl struct enum trait use mod match if else while for loop return async await move self Self const static type where unsafe as in ref dyn crate super true false "
                }
                _ => {
                    " const let var function return if else for while class extends import export from async await new throw try catch interface type enum implements public private readonly true false null undefined "
                }
            };
            if keywords
                .split_ascii_whitespace()
                .any(|keyword| keyword == word)
            {
                Ink::Literal
            } else if shell
                && (start == 0
                    || matches!(bytes[start - 1], b'$' | b'{')
                    || source[..start]
                        .trim_end_matches([' ', '\t'])
                        .ends_with([';', '|', '&', '\n']))
            {
                Ink::Key
            } else {
                continue;
            }
        } else {
            i += 1;
            continue;
        };
        debug_assert!(source.is_char_boundary(i));
        tokens.push((start..i, ink));
    }
    tokens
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
    fn code_languages_highlight_and_plain_does_not() {
        assert_eq!(SourceSyntax::from_hint("unknown"), SourceSyntax::Plain);
        assert_eq!(SourceSyntax::from_hint("TS"), SourceSyntax::TypeScript);
        for (syntax, sample) in [
            (SourceSyntax::Shell, "if true; then echo 'hi'; fi # comment"),
            (SourceSyntax::JavaScript, "const x = \"hi\"; // comment"),
            (SourceSyntax::TypeScript, "interface Foo { x: number }"),
            (SourceSyntax::Rust, "let x = \"hi\"; /* comment */"),
        ] {
            let tokens = syntax.tokens(sample);
            assert!(!tokens.is_empty(), "{syntax:?}");
            assert!(
                tokens
                    .iter()
                    .all(|(range, _)| sample.is_char_boundary(range.start)
                        && sample.is_char_boundary(range.end))
            );
            assert!(SourceSyntax::Plain.tokens(sample).is_empty());
        }
    }

    #[test]
    fn shell_highlights_commands_variables_and_comments() {
        let text = "cargo test && echo $HOME # job";
        let parts: Vec<_> = SourceSyntax::Shell
            .tokens(text)
            .into_iter()
            .map(|(range, ink)| (&text[range], ink))
            .collect();
        assert_eq!(
            parts,
            [
                ("cargo", Key),
                ("echo", Key),
                ("HOME", Key),
                ("# job", Meta)
            ]
        );
    }

    proptest::proptest! {
        #[test]
        fn partial_code_tokens_are_ordered_substrings(text in "(?s).{0,300}") {
            for syntax in [SourceSyntax::Shell, SourceSyntax::JavaScript, SourceSyntax::TypeScript, SourceSyntax::Rust] {
                let mut end = 0;
                for (range, _) in syntax.tokens(&text) {
                    assert!(end <= range.start && !range.is_empty());
                    end = range.end;
                    assert!(text.get(range).is_some());
                }
            }
        }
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
