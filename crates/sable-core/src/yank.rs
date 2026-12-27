//! Canonical yank payloads, `ControlId`, `SableTone`, and the `ModalItem` compile-time contract.

use std::{fmt::Display, hash::Hash, sync::Arc};

use serde::{Serialize, Serializer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub enum SableTone {
    #[default]
    Neutral,
    Accent,
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum YankFormat {
    Plain,
    Json,
    Toml,
    Diff,
    Markdown,
}

/// Canonical yank payload written to SharedRegisterStore (`"0`) and the OS clipboard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum YankPayload {
    Inline(String),
    Line(String),
    Lines(Vec<String>),
    Structured {
        summary: String,
        body: String,
        format: YankFormat,
    },
}

impl YankPayload {
    pub fn inline(text: impl Into<String>) -> Self {
        Self::Inline(text.into())
    }

    pub fn line(text: impl Into<String>) -> Self {
        Self::Line(text.into())
    }

    pub fn structured(
        summary: impl Into<String>,
        body: impl Into<String>,
        format: YankFormat,
    ) -> Self {
        Self::Structured {
            summary: summary.into(),
            body: body.into(),
            format,
        }
    }

    pub fn is_linewise(&self) -> bool {
        !matches!(self, Self::Inline(_))
    }

    pub fn as_clipboard_text(&self) -> String {
        match self {
            Self::Inline(s) | Self::Line(s) => s.clone(),
            Self::Lines(rows) => rows.join("\n"),
            Self::Structured { body, .. } => body.clone(),
        }
    }

    pub fn as_single_line(&self) -> String {
        match self {
            Self::Inline(s) | Self::Line(s) => s.replace(['\r', '\n'], " "),
            Self::Lines(rows) => rows.join(" | "),
            Self::Structured { summary, .. } => summary.replace(['\r', '\n'], " "),
        }
    }

    pub fn status_summary(&self) -> String {
        match self {
            Self::Inline(s) | Self::Line(s) => s.lines().next().unwrap_or("").to_owned(),
            Self::Lines(rows) => format!("{} item(s)", rows.len()),
            Self::Structured { summary, .. } => summary.clone(),
        }
    }

    /// A line without text, which a row of a document can be.
    pub fn is_blank_line(&self) -> bool {
        matches!(self, Self::Line(text) if text.trim().is_empty())
    }

    pub fn is_non_empty(&self) -> bool {
        !self.as_clipboard_text().trim().is_empty()
    }

    /// Composes multiple single-item payloads into an order-preserving multi-row yank
    /// with embedded newlines flattened so `n` rows always produce `n` clipboard lines.
    pub fn compose_lines(payloads: &[YankPayload]) -> Self {
        Self::Lines(payloads.iter().map(Self::as_single_line).collect())
    }
}

/// Stable identifier for a rendered modal control target.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ControlId(Arc<str>);

impl Serialize for ControlId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl ControlId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into().into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for ControlId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Every domain item placed in a modal collection (Table, List, Tree, CardGrid, Picker)
/// MUST implement `ModalItem` so identity, single-row & multi-row yank, and universal `/`
/// search are guaranteed at compile time.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be placed in a modal collection until it implements `ModalItem`",
    label = "implement `ModalItem` so `yy`, Visual `y`, `/` search, and `:filter` work automatically",
    note = "minimal impl:\n  impl ModalItem for {Self} {{\n    type Key = String;\n    fn item_key(&self) -> String {{ self.id.clone() }}\n    fn yank_item(&self) -> YankPayload {{ YankPayload::line(self.id.clone()) }}\n    fn search_haystack(&self) -> String {{ self.id.to_lowercase() }}\n  }}"
)]
pub trait ModalItem: Clone + 'static {
    type Key: Clone + Eq + Hash + Display + 'static;

    fn item_key(&self) -> Self::Key;
    fn yank_item(&self) -> YankPayload;

    fn yank_selection(items: &[&Self]) -> YankPayload {
        let singles: Vec<YankPayload> = items.iter().map(|i| i.yank_item()).collect();
        YankPayload::compose_lines(&singles)
    }

    fn search_haystack(&self) -> String;
}
