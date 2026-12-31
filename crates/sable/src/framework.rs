//! Typed modal UX algebra for `sable`: canonical yank, pure-MVU tables/edits/sorting,
//! infallible `#[must_use]` render-coupled controls, single shell-owned `LayerStack` with
//! exactly-once terminal `Msg`, type-erased `PickerSpec<Msg>`, `CustomModalSpec<Msg>`,
//! validated `LocalKeymap`, and strict-clamping bounded AX digests.

use std::{
    any::Any,
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    fmt::{self, Display},
    hash::Hash,
    marker::PhantomData,
    ops::RangeInclusive,
    rc::Rc,
};

use crate::scale::{logical, px};
use gpui::{
    AnyElement, App, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Window, div,
};
use serde::Serialize;

pub use sable_core::toast::{
    MAX_VISIBLE_TOASTS, ToastAction, ToastCard, ToastCountdown, ToastTone, VisibleToasts,
    select_visible_toasts,
};
pub use sable_core::yank::{ControlId, ModalItem, SableTone, YankFormat, YankPayload};
use sable_core::{
    core::{
        EmbeddedVimSubmode, ModalMode, Rect2D, SearchMatch, SharedAction, reserved_leader_keys,
        sable_match,
    },
    shell::{PaneId, RowPart, ScrollAlign, SelectionSet, SortDir, SplitLayout, TableSort},
};

pub use crate::primitives::ButtonStyle;
#[path = "command_bar.rs"]
mod command_bar;
#[path = "live_log.rs"]
mod live_log;
#[path = "local_image.rs"]
mod local_image;
pub use crate::target::RegionObservation;
use crate::{
    modal_shell::selection,
    primitives::{
        SableBadge, SableButton, SableCluster, SableCode, SableField, SableGrid, SableMeter,
        SableSparkline, SableStatus, SableSwitch,
    },
    row_window::{Child, TextRows, View},
    scroll_bar::ScrollBar,
    target::{
        BoundsBook, TargetKind, probe_clip_only, probe_clipped_target, probe_pane, probe_scroll,
        probe_target, section_caption,
    },
    theme::ThemeExt as _,
    vim_input::{FirstVimFrame, VimInput, VimInputState},
};
pub use command_bar::BarCommand;
pub(crate) use command_bar::CommandBar;
pub use live_log::LiveLog;
pub(crate) use live_log::LogState;
pub use local_image::{ImageFailure, LocalImage};

/// An action name and an optional visible shortcut. A press stays bound to
/// that action when leaving an editor reveals the shortcut. A new action
/// name cancels an unfinished press. Pass a plain string for a fixed label.
pub struct ButtonLabel {
    action: String,
    shortcut: Option<String>,
}

impl<S: Into<String>> From<S> for ButtonLabel {
    fn from(action: S) -> Self {
        Self {
            action: action.into(),
            shortcut: None,
        }
    }
}

impl ButtonLabel {
    /// Display a shortcut alongside the button. Bind the key in the keymap.
    pub fn shortcut(action: impl Into<String>, keys: impl Into<String>) -> Self {
        Self {
            action: action.into(),
            shortcut: Some(keys.into()),
        }
    }
    fn caption(&self) -> String {
        match &self.shortcut {
            Some(key) => format!("{}  ({key})", self.action),
            None => self.action.clone(),
        }
    }
}

fn choice_mark(colors: &crate::theme::ThemeColors, selected: bool) -> gpui::Div {
    let mut dot = div()
        .w(px(13.0))
        .h(px(13.0))
        .rounded_full()
        .flex_shrink_0()
        .border(px(1.))
        .border_color(if selected {
            colors.accent
        } else {
            colors.fg_muted
        })
        .flex()
        .items_center()
        .justify_center();
    if selected {
        dot = dot.child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(colors.accent));
    }
    dot
}

/// Type-erased table multi-row yank hook invoking `ModalItem::yank_selection` in view order.
pub type YankSelectionHook = Rc<dyn Fn(&[String]) -> Option<YankPayload>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum YankPolicy {
    Payload(YankPayload),
    Copy(YankPayload),
    NavigationOnly,
    ActionNoYank,
}

/// Opaque yank specification: `NavigationOnly` is strictly `pub(crate)` (framework chrome only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct YankSpec(pub(crate) YankPolicy);

impl YankSpec {
    pub fn payload(payload: YankPayload) -> Self {
        Self(YankPolicy::Payload(payload))
    }

    pub(crate) fn copy_on_activate(&self) -> Option<&YankPayload> {
        match &self.0 {
            YankPolicy::Copy(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn navigation_only() -> Self {
        Self(YankPolicy::NavigationOnly)
    }

    pub(crate) fn action_no_yank() -> Self {
        Self(YankPolicy::ActionNoYank)
    }

    pub fn as_payload(&self) -> Option<&YankPayload> {
        match &self.0 {
            YankPolicy::Payload(p) | YankPolicy::Copy(p) => Some(p),
            YankPolicy::NavigationOnly | YankPolicy::ActionNoYank => None,
        }
    }

    pub fn is_action_no_yank(&self) -> bool {
        matches!(self.0, YankPolicy::ActionNoYank)
    }
}

/// Pure-MVU inline table cell editor: committing dispatches `Msg` into `ModalApp::update`
/// rather than mutating `&mut T` directly.
#[derive(Clone, Copy)]
pub struct InlineCellEdit<T, Msg> {
    pub read: fn(&T) -> String,
    pub on_commit: fn(&T, String) -> Msg,
}

/// Pure-MVU declarative table column: `cell_yank: fn(&T) -> String` enforces characterwise
/// inline yank by type (the framework wraps it in `YankPayload::Inline`).
#[derive(Clone, Copy)]
pub struct TableColumn<T: ModalItem, Msg> {
    pub key: &'static str,
    pub title: &'static str,
    pub width_px: Option<f32>,
    pub cell_yank: fn(&T) -> String,
    pub sort_cmp: Option<fn(&T, &T) -> Ordering>,
    pub inline_edit: Option<InlineCellEdit<T, Msg>>,
    pub cell_render: Option<fn(&T) -> SableElement>,
}

// Columns with a width give way before one without a width drops below this.
const MIN_COLUMN_PX: f32 = 64.;

impl<T: ModalItem, Msg> TableColumn<T, Msg> {
    pub const fn new(key: &'static str, title: &'static str, cell_yank: fn(&T) -> String) -> Self {
        Self {
            key,
            title,
            width_px: None,
            cell_yank,
            sort_cmp: None,
            inline_edit: None,
            cell_render: None,
        }
    }

    pub const fn width(mut self, width_px: f32) -> Self {
        self.width_px = Some(width_px);
        self
    }

    pub const fn sortable(mut self, cmp: fn(&T, &T) -> Ordering) -> Self {
        self.sort_cmp = Some(cmp);
        self
    }

    pub const fn editable(
        mut self,
        read: fn(&T) -> String,
        on_commit: fn(&T, String) -> Msg,
    ) -> Self {
        self.inline_edit = Some(InlineCellEdit { read, on_commit });
        self
    }

    pub const fn render(mut self, render_fn: fn(&T) -> SableElement) -> Self {
        self.cell_render = Some(render_fn);
        self
    }
}

/// Shell-owned row state available when choosing a semantic highlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRowState {
    pub marked: bool,
    pub in_range: bool,
    pub focused: bool,
}

fn row_position(focused: Option<usize>, total: usize) -> String {
    match (focused, total) {
        (Some(index), _) => format!("Row {} of {total}", index + 1),
        (None, 1) => "1 row".into(),
        _ => format!("{total} rows"),
    }
}

#[test]
fn a_single_result_keeps_a_singular_tally_when_focus_moves_to_a_button() {
    assert_eq!(row_position(Some(0), 1), "Row 1 of 1");
    assert_eq!(row_position(None, 1), "1 row");
    assert_eq!(row_position(None, 0), "0 rows");
}

/// Presentation and pointer behavior. A click on the row focuses it.
#[derive(Default, Clone, Copy, Debug)]
pub struct TableOptions {
    /// Use smaller insets and gaps. The check and cell focus still reserve space.
    pub compact: bool,
    /// For a row that opens a detail view, let a second click do what Enter does.
    pub open_on_double_click: bool,
    /// Show a checkbox on every row. Focus starts there and Enter flips the
    /// mark, as `x` does anywhere on the row. `o` opens the row.
    pub checkboxes: bool,
    /// Draw a list, without column titles or stripes. Keep the table's name in
    /// the text above it. `:sort` still works.
    pub list: bool,
    /// Leave out the line under the rows with the position and the marks. The
    /// bottom bar then describes an open range or filter.
    pub hide_position: bool,
}

/// Persistent marks partitioned by the current table projection. A proposed
/// visual range is excluded until it is accepted with Enter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableSelection {
    /// Filter matches in view order, including rows outside the scroll clip.
    pub matching: Vec<String>,
    /// Marks outside this view, sorted by stable key.
    pub hidden: Vec<String>,
}

impl TableSelection {
    pub(crate) fn project(marks: &SelectionSet, rows: &[String]) -> Self {
        if marks.is_empty() {
            return Self::default();
        }
        let mut remaining: HashSet<&String> = marks.iter().collect();
        let matching = rows
            .iter()
            .filter(|id| remaining.remove(id))
            .cloned()
            .collect();
        let mut hidden: Vec<_> = remaining.into_iter().cloned().collect();
        hidden.sort();
        Self { matching, hidden }
    }
}

/// Draws a row of [UiFrame::list_with].
type RowView<'a, T, Msg> = &'a mut dyn FnMut(&T, &mut UiFrame<'_, Msg>) -> SableElement;

/// Whether the ID of a control holds the key of a row as a word of its own.
pub(crate) fn names_row(id: &str, key: &str) -> bool {
    let joins = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    !key.is_empty()
        && id.match_indices(key).any(|(at, _)| {
            !joins(id[..at].chars().next_back()) && !joins(id[at + key.len()..].chars().next())
        })
}

fn group_heading(name: &str, count: usize, colors: &crate::theme::ThemeColors) -> gpui::Div {
    let ink = gpui::HighlightStyle {
        color: Some(colors.accent),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let text =
        gpui::StyledText::new(format!("{name} {count}")).with_highlights([(0..name.len(), ink)]);
    let line = div()
        .w_full()
        .truncate()
        .text_size(px(12.))
        .text_color(colors.fg_muted);
    selection::styled(line, text, false)
}

/// Pure-MVU declarative table specification built strictly from `T: ModalItem` + `TableColumn<T, Msg>`.
pub struct TableSpec<T: ModalItem, Msg> {
    pub id: &'static str,
    pub columns: Vec<TableColumn<T, Msg>>,
    group: Option<fn(&T) -> String>,
    counts: fn(&T) -> bool,
    block: Option<fn(&T) -> Option<&str>>,
    block_gutter: f32,
    tight_rows: bool,
}

impl<T: ModalItem, Msg> TableSpec<T, Msg> {
    pub fn new(id: &'static str, columns: Vec<TableColumn<T, Msg>>) -> Self {
        Self {
            id,
            columns,
            group: None,
            counts: |_| true,
            block: None,
            block_gutter: 0.,
            tight_rows: false,
        }
    }

    /// Put a heading with the name and the number of rows above each group.
    /// Groups come in the order of their first rows and stay whole when the
    /// table is sorted. A group without a row in view or without a name has no
    /// heading.
    pub fn grouped_by(mut self, name: fn(&T) -> String) -> Self {
        self.group = Some(name);
        self
    }

    /// Choose which rows the number in a group's heading counts, such as only
    /// the parents in a list with unfolded children. All rows count by default.
    pub fn counted_by(mut self, counts: fn(&T) -> bool) -> Self {
        self.counts = counts;
        self
    }

    /// Draw neighbouring rows with the same name as one block, on a sunken
    /// surface and without space between them. Use it for the lines of a code
    /// or a log. Each row keeps its own focus, marks and copy. A row without a
    /// name stands alone. It applies to the rows of [UiFrame::list_with] and
    /// [UiFrame::live_list_with].
    pub fn in_blocks(mut self, name: fn(&T) -> Option<&str>) -> Self {
        self.block = Some(name);
        self
    }

    /// Leave this many logical pixels at the left of each block unshaded.
    /// Row content and focus rings stay in place.
    pub fn block_gutter(mut self, width: f32) -> Self {
        self.block_gutter = width.max(0.);
        self
    }

    /// Omit vertical padding between list rows, retaining the focus ring.
    /// Applies to [UiFrame::list_with] and [UiFrame::live_list_with].
    pub fn tight_rows(mut self) -> Self {
        self.tight_rows = true;
        self
    }

    /// Whether a row is in a block that goes on above it and below it.
    fn block_edges(&self, rows: &[T], at: usize) -> Option<(bool, bool)> {
        let name = |at: usize| self.block.and_then(|name| name(rows.get(at)?));
        let own = name(at)?;
        let above = at.checked_sub(1).and_then(name);
        Some((above == Some(own), name(at + 1) == Some(own)))
    }

    pub fn yank_row(&self, item: &T) -> YankPayload {
        item.yank_item()
    }

    pub fn yank_cell(&self, item: &T, col_idx: usize) -> Option<YankPayload> {
        self.columns
            .get(col_idx)
            .map(|c| YankPayload::inline((c.cell_yank)(item)))
    }

    /// Filter and sort without changing the model. A filter scopes actions,
    /// so it requires a contiguous phrase in [ModalItem::search_haystack].
    /// Ignore case and differences in whitespace between columns. Use `/` to
    /// jump to fuzzy matches without changing the set of eligible rows.
    pub fn view_indices(
        &self,
        rows: &[T],
        filter_query: &str,
        sort: Option<(&str, SortDir)>,
    ) -> Vec<usize> {
        let phrase = |text: &str| {
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let q = phrase(filter_query);
        let mut indices: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| q.is_empty() || phrase(&r.search_haystack()).contains(&q))
            .map(|(i, _)| i)
            .collect();

        if let Some((col_key, dir)) = sort
            && let Some(cmp) = self
                .columns
                .iter()
                .find(|c| c.key == col_key)
                .and_then(|c| c.sort_cmp)
        {
            indices.sort_by(|&a, &b| match dir {
                SortDir::Asc => cmp(&rows[a], &rows[b]),
                SortDir::Desc => cmp(&rows[b], &rows[a]),
            });
        }
        if let Some(name) = self.group {
            let mut order = HashMap::new();
            let places: Vec<usize> = rows
                .iter()
                .map(|row| {
                    let next = order.len();
                    *order.entry(name(row)).or_insert(next)
                })
                .collect();
            indices.sort_by_key(|&i| places[i]);
        }
        indices
    }

    /// Materializes multi-row `SelectionSet` strictly in the current sorted & filtered view order
    /// (never `HashSet` iteration order) before delegating to `T::yank_selection`.
    pub fn yank_ordered_selection(
        &self,
        rows: &[T],
        view_order: &[usize],
        selection: &SelectionSet,
    ) -> Option<YankPayload> {
        let ordered: Vec<&T> = view_order
            .iter()
            .filter_map(|&idx| rows.get(idx))
            .filter(|row| selection.contains(&row.item_key().to_string()))
            .collect();
        if ordered.is_empty() {
            None
        } else {
            Some(T::yank_selection(&ordered))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum FrameError {
    DuplicateControlId(String),
    InvalidLogKey { log: String, key: String },
    EmptyYankPayload(String),
    BlankOptionKey { group: String, position: usize },
    UnknownChoice { group: String, selected: String },
    ModalAppMismatch { expected: &'static str },
    DismissOutsideModal(String),
    CommandBarInModal(String),
    TableBelowModal(String),
    SecondSubmit(String),
    LinesInSingleLine(String),
}

impl Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLogKey { log, key } => write!(
                f,
                "[FRAME-LOG-KEY] log `{log}` needs a unique nonblank key per entry. Check `{key}`."
            ),
            Self::DuplicateControlId(id) => write!(
                f,
                "[FRAME-DUP-ID] duplicate control id `{id}` in UiFrame — assign a unique id per control"
            ),
            Self::DismissOutsideModal(id) => write!(
                f,
                "[FRAME-MODAL-DISMISS] skipped `{id}` outside a custom dialog. Use ui.action_button(id, label, None, msg) for a screen action."
            ),
            Self::CommandBarInModal(id) => write!(
                f,
                "[FRAME-MODAL-BAR] command bar `{id}` needs a screen pane. Use ordinary action buttons inside the dialog."
            ),
            Self::TableBelowModal(id) => write!(
                f,
                "[FRAME-DUP-TABLE] table `{id}` is already on the screen under this dialog. Give the dialog's table its own ID."
            ),
            Self::SecondSubmit(id) => write!(
                f,
                "[FRAME-SUBMIT] `{id}` is a second submit button in one pane or dialog. Ctrl+Enter needs a single answer. Use ui.action_button for the other one."
            ),
            Self::LinesInSingleLine(id) => write!(
                f,
                "[FRAME-FIELD-LINES] field `{id}` changed to single_line while its text has line breaks. It stays multiline so that none is lost. Keep it multiline while the text has several lines."
            ),
            Self::ModalAppMismatch { expected } => write!(
                f,
                "[FRAME-MODAL-APP] dialog body expects `{expected}`. Pass a method of this ModalApp to CustomModalSpec::live, e.g. Self::dialog."
            ),
            Self::BlankOptionKey { group, position } => write!(
                f,
                "[FRAME-OPTION-KEY] skipped option {position} in `{group}` because its key is blank. Use a stable key such as \"any\" for no filter."
            ),
            Self::UnknownChoice { group, selected } => write!(
                f,
                "[FRAME-CHOICE] `{group}` marks `{selected}` as selected, but no choice has that label. Pass one of its labels, or an empty string for none."
            ),
            Self::EmptyYankPayload(id) => write!(
                f,
                "[FRAME-EMPTY-YANK] control `{id}` declared empty YankPayload — return non-empty text or use action_button(..., None, ...). A row of list_with can be an empty line: YankPayload::line(\"\")"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeBlockOptions {
    pub title: Option<String>,
    pub first_line: usize,
    pub marked_lines: Vec<RangeInclusive<usize>>,
}

impl Default for CodeBlockOptions {
    fn default() -> Self {
        Self {
            title: None,
            first_line: 1,
            marked_lines: Vec::new(),
        }
    }
}

impl CodeBlockOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn first_line(mut self, first_line: usize) -> Self {
        self.first_line = first_line.max(1);
        self
    }

    pub fn mark_lines(mut self, range: RangeInclusive<usize>) -> Self {
        self.marked_lines.push(range);
        self
    }

    pub fn marked_lines(mut self, ranges: impl IntoIterator<Item = RangeInclusive<usize>>) -> Self {
        self.marked_lines.extend(ranges);
        self
    }
}

pub fn code_gutter_digits(first_line: usize, line_count: usize) -> usize {
    let first = first_line.max(1);
    let last = if line_count == 0 {
        first
    } else {
        first.saturating_add(line_count - 1)
    };
    let mut n = last;
    let mut digits = 1usize;
    while n >= 10 {
        n /= 10;
        digits += 1;
    }
    digits.max(2)
}

pub fn code_gutter_width_px(first_line: usize, line_count: usize) -> f32 {
    code_gutter_digits(first_line, line_count) as f32 * 7.5 + 5.0
}

pub fn is_line_marked(line_no: usize, marked_ranges: &[RangeInclusive<usize>]) -> bool {
    marked_ranges.iter().any(|r| r.contains(&line_no))
}

pub(crate) const SCROLL_EDGE_EPS_PX: f32 = 0.5;

pub(crate) struct MountedScroll {
    pub(crate) id: String,
    pub(crate) pane: PaneId,
    pub(crate) region: String,
}

impl MountedScroll {
    pub(crate) fn overlay(id: String) -> Self {
        Self {
            id,
            pane: PaneId::Overlay,
            region: String::new(),
        }
    }
}

pub(crate) fn content_clip_id(id: &str) -> String {
    format!("clip:content:{id}")
}

pub(crate) fn content_scroll_id_from_clip(clip_id: &str) -> Option<&str> {
    clip_id.strip_prefix("clip:content:")
}

#[path = "color.rs"]
mod color;
pub use color::SurfaceRole;
#[path = "typography.rs"]
mod typography;
pub use typography::*;

/// Semantic roles for reading and inspecting content. Sizes are in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRole {
    Title,
    Heading,
    Body,
    Label,
    Caption,
    Code,
}

impl TextRole {
    /// Font size and line height, in that order.
    pub fn metrics(self) -> (f32, f32) {
        match self {
            Self::Title => (26., 34.),
            Self::Heading => (18., 26.),
            Self::Body => (15., 23.),
            Self::Label => (13., 19.),
            Self::Caption => (12., 18.),
            Self::Code => (14., 21.),
        }
    }
}

/// Opaque element wrapper returned by `UiFrame` builders so app crates need zero direct `gpui` dependency.
#[must_use = "mount returned SableElement in your view tree or `check_invariants` flags a ghost target"]
pub struct SableElement(pub(crate) AnyElement);

impl SableElement {
    pub(crate) fn from_any(el: AnyElement) -> Self {
        Self(el)
    }

    pub(crate) fn into_any(self) -> AnyElement {
        self.0
    }

    pub fn empty() -> Self {
        Self(div().into_any_element())
    }

    pub fn stack(children: Vec<SableElement>) -> Self {
        Self::spaced_stack(8., children)
    }

    pub fn spaced_stack(gap: f32, children: Vec<SableElement>) -> Self {
        let mut el = div().w_full().flex().flex_col().gap(px(gap.max(0.)));
        for child in children {
            el = el.child(child.0);
        }
        Self(el.into_any_element())
    }

    pub fn row(children: Vec<SableElement>) -> Self {
        Self::spaced_row(8., children)
    }

    /// A row of vertically centered children with an explicit horizontal gap.
    pub fn spaced_row(gap: f32, children: Vec<Self>) -> Self {
        let mut el = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(gap.max(0.)));
        for child in children {
            el = el.child(child.0);
        }
        Self(el.into_any_element())
    }

    fn spread_layout(left: Self, right: Self) -> gpui::Div {
        div()
            .w_full()
            .flex()
            .flex_row()
            .justify_between()
            .gap(px(8.0))
            .child(left.0)
            .child(right.0)
    }

    /// Place two children at opposite ends, centered vertically.
    pub fn spread(left: Self, right: Self) -> Self {
        Self(
            Self::spread_layout(left, right)
                .items_center()
                .into_any_element(),
        )
    }

    /// Align the top edges of two children at opposite ends of a row.
    /// Use for actions beside a multi-line summary. The taller child still
    /// sets the row height, so give validation and success the same space.
    pub fn spread_top(left: Self, right: Self) -> Self {
        Self(
            Self::spread_layout(left, right)
                .items_start()
                .into_any_element(),
        )
    }

    pub fn grid(cols: u16, children: Vec<SableElement>) -> Self {
        let mut g = SableGrid::new(cols.max(1));
        for child in children {
            g = g.child(child.0);
        }
        Self(g.into_any_element())
    }

    pub fn card(
        title: impl Into<SharedString>,
        body: SableElement,
        footer: Option<SableElement>,
    ) -> Self {
        #[derive(IntoElement)]
        struct ThemedTile {
            title: SharedString,
            body: AnyElement,
            footer: Option<AnyElement>,
        }
        impl RenderOnce for ThemedTile {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                let mut el = selection::card(div())
                    .w_full()
                    .rounded(px(6.0))
                    .bg(colors.surface)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0));
                if !self.title.is_empty() {
                    el = el.child(selection::plain(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg_strong),
                        self.title,
                    ));
                }
                el = el.child(self.body);
                if let Some(f) = self.footer {
                    el = el.child(div().w_full().pt(px(4.0)).child(f));
                }
                el
            }
        }
        Self(
            ThemedTile {
                title: title.into(),
                body: body.0,
                footer: footer.map(|f| f.0),
            }
            .into_any_element(),
        )
    }

    pub fn padded(child: SableElement) -> Self {
        Self(div().w_full().p(px(10.0)).child(child.0).into_any_element())
    }

    pub fn grow(child: SableElement) -> Self {
        Self(div().flex_1().min_w_0().child(child.0).into_any_element())
    }

    /// Center prose in a column that shrinks with its viewport.
    pub fn reading_column(child: Self) -> Self {
        Self::measure(680., child)
    }

    /// Bound a centered column including its horizontal padding.
    pub fn measure(width: f32, child: Self) -> Self {
        Self::centered(
            width.max(24.),
            Self(
                div()
                    .w_full()
                    .min_w_0()
                    .py(px(20.))
                    .px(px(12.))
                    .child(child.0)
                    .into_any_element(),
            ),
        )
    }

    /// Center a full-height column while preserving the available height for a table or a scroll area.
    pub fn centered_fill(width: f32, child: Self) -> Self {
        Self(
            div()
                .size_full()
                .min_h_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .size_full()
                        .max_w(px(width.max(0.)))
                        .min_w_0()
                        .min_h_0()
                        .child(child.0),
                )
                .into_any_element(),
        )
    }

    /// Reserve at least this many logical pixels for a changing row. A taller
    /// child still grows naturally, for example when a message wraps.
    pub fn min_height(height: f32, child: Self) -> Self {
        Self(
            div()
                .w_full()
                .min_h(px(height.max(0.)))
                .child(child.0)
                .into_any_element(),
        )
    }

    /// Let a child fill the remaining height up to a limit. Short tables can use this to
    /// keep their footer and the following detail close to the last row.
    pub fn limited_height(height: f32, child: Self) -> Self {
        Self(
            div()
                .flex_1()
                .min_h_0()
                .max_h(px(height.max(0.)))
                .w_full()
                .flex()
                .flex_col()
                .child(child.0)
                .into_any_element(),
        )
    }

    /// Match a toolbar to the reading width without adding inner padding.
    pub fn centered(width: f32, child: Self) -> Self {
        Self(
            div()
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(width.max(0.)))
                        .min_w_0()
                        .child(child.0),
                )
                .into_any_element(),
        )
    }

    /// Wrapping text with a consistent role across both themes.
    pub fn typeset(role: TextRole, content: impl Into<String>) -> Self {
        TypeStyle::new(role).text(content)
    }

    pub fn text(content: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedText(String);
        impl RenderOnce for ThemedText {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                selection::plain(
                    div()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(cx.theme().colors.fg),
                    self.0,
                )
            }
        }
        Self(ThemedText(content.into()).into_any_element())
    }

    /// The heading that a grouped table draws, for a group without rows. It
    /// lines up with the headings and the text of a [TableOptions::list].
    pub fn group_heading(name: impl Into<String>, count: usize) -> Self {
        #[derive(IntoElement)]
        struct Heading(String, usize);
        impl RenderOnce for Heading {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                group_heading(&self.0, self.1, &cx.theme().colors)
                    .px(px(17.))
                    .py(px(6.))
            }
        }
        Self(Heading(name.into(), count).into_any_element())
    }

    pub fn muted_text(content: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedMutedText(String);
        impl RenderOnce for ThemedMutedText {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                selection::plain(
                    div()
                        .min_w_0()
                        .text_size(px(11.0))
                        .text_color(cx.theme().colors.fg_muted),
                    self.0,
                )
            }
        }
        Self(ThemedMutedText(content.into()).into_any_element())
    }

    pub fn code(content: impl Into<String>) -> Self {
        Self(SableCode::plain(content.into()).into_any_element())
    }

    pub fn badge(label: impl Into<String>, tone: SableTone) -> Self {
        Self(SableBadge::new(label.into(), tone).into_any_element())
    }

    pub fn status(label: impl Into<String>, tone: SableTone) -> Self {
        Self(SableStatus::new(label.into(), tone).into_any_element())
    }

    pub fn meter(value: f32, max: f32) -> Self {
        Self(SableMeter::new(value, max).into_any_element())
    }

    /// Full-width line chart. Samples share a fixed zero-based scale.
    pub fn line_chart(series: Vec<(SableTone, Vec<Option<f32>>)>, ceiling: f32) -> Self {
        Self(
            crate::primitives::SablePlot {
                series,
                ceiling,
                stacked: false,
            }
            .into_any_element(),
        )
    }

    /// Stacked bars with a common bucket width. Set the ceiling to the largest stack total.
    pub fn stacked_bars(series: Vec<(SableTone, Vec<Option<f32>>)>, ceiling: f32) -> Self {
        Self(
            crate::primitives::SablePlot {
                series,
                ceiling,
                stacked: true,
            }
            .into_any_element(),
        )
    }

    pub fn sparkline(samples: Vec<f32>, tone: SableTone) -> Self {
        Self(SableSparkline::new(samples, tone).into_any_element())
    }

    /// `hint` is a line below the input for help or an error. It adds height,
    /// so pass `Some(" ")` while there is nothing to say if an error can
    /// appear there later.
    pub fn field(label: impl Into<String>, hint: Option<&str>, child: SableElement) -> Self {
        let mut f = SableField::new(label.into()).child(child.0);
        if let Some(h) = hint {
            f = f.hint(h.to_owned());
        }
        Self(f.into_any_element())
    }

    /// Give side-by-side children the remaining height. Combine [Self::column]
    /// and [Self::grow] to give each side its own [UiFrame::scroll_area].
    pub fn fill_row(children: Vec<Self>) -> Self {
        let mut row = div()
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(8.));
        for item in children {
            row = row.child(item.0);
        }
        Self(row.into_any_element())
    }

    /// Full-height flex column that propagates remaining vertical height to children (e.g. tables).
    pub fn fill_stack(children: Vec<SableElement>) -> Self {
        Self::spaced_fill_stack(8., children)
    }

    /// A full-height stack with an explicit gap, useful above and below a scroll area.
    pub fn spaced_fill_stack(gap: f32, children: Vec<Self>) -> Self {
        let mut el = div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(gap.max(0.)));
        for child in children {
            el = el.child(child.0);
        }
        Self(el.into_any_element())
    }

    /// Padded full-height pane container that propagates vertical height to tables and splits.
    pub fn padded_fill(child: SableElement) -> Self {
        Self(
            div()
                .size_full()
                .min_h_0()
                .p(px(10.0))
                .flex()
                .flex_col()
                .child(child.0)
                .into_any_element(),
        )
    }

    /// Bordered panel card that flex-fills available vertical space (theme-aware).
    pub fn panel_card(
        header: Option<SableElement>,
        body: SableElement,
        footer: Option<SableElement>,
    ) -> Self {
        #[derive(IntoElement)]
        struct ThemedPanelCard {
            header: Option<AnyElement>,
            body: AnyElement,
            footer: Option<AnyElement>,
        }
        impl RenderOnce for ThemedPanelCard {
            fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
                let mut el = selection::card(div())
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(6.0));
                if let Some(h) = self.header {
                    el = el.child(div().w_full().py(px(2.0)).child(h));
                }
                el = el.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(self.body),
                );
                if let Some(f) = self.footer {
                    el = el.child(div().w_full().pt(px(4.0)).child(f));
                }
                el
            }
        }
        Self(
            ThemedPanelCard {
                header: header.map(|h| h.0),
                body: body.0,
                footer: footer.map(|f| f.0),
            }
            .into_any_element(),
        )
    }

    /// Crisp 2-column form row: fixed-width label on left, full-width control + optional hint on right.
    pub fn field_row(label: impl Into<String>, control: SableElement, hint: Option<&str>) -> Self {
        #[derive(IntoElement)]
        struct ThemedFieldRow {
            label: String,
            control: AnyElement,
            hint: Option<String>,
        }
        impl RenderOnce for ThemedFieldRow {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                let mut right = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(self.control);
                if let Some(h) = self.hint {
                    right = right.child(selection::plain(
                        div().text_size(px(11.0)).text_color(colors.fg_muted),
                        h,
                    ));
                }
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(12.0))
                    .child(selection::plain(
                        div()
                            .w(px(136.0))
                            .flex_shrink_0()
                            .pt(px(6.0))
                            .text_size(px(12.0))
                            .text_color(colors.fg_muted),
                        self.label,
                    ))
                    .child(right)
            }
        }
        Self(
            ThemedFieldRow {
                label: label.into(),
                control: control.0,
                hint: hint.map(str::to_owned),
            }
            .into_any_element(),
        )
    }

    /// Primary line + subtle muted secondary subtitle (e.g. PR title + git branch).
    pub fn title_sub(title: impl Into<String>, sub: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedTitleSub {
            title: String,
            sub: String,
        }
        impl RenderOnce for ThemedTitleSub {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(selection::plain(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .text_color(colors.fg_strong),
                        self.title,
                    ))
                    .child(selection::plain(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(10.5))
                            .text_color(colors.fg_muted),
                        self.sub,
                    ))
            }
        }
        Self(
            ThemedTitleSub {
                title: title.into(),
                sub: sub.into(),
            }
            .into_any_element(),
        )
    }

    /// Single-line non-wrapping monospace pill (e.g. service slug in table cell).
    pub fn pill(label: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedPill(String);
        impl RenderOnce for ThemedPill {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                let mono = cx.theme().metrics.font_mono.clone();
                div()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(colors.surface)
                    .whitespace_nowrap()
                    .font_family(mono)
                    .text_size(px(11.0))
                    .text_color(colors.fg)
                    .child(self.0)
            }
        }
        Self(ThemedPill(label.into()).into_any_element())
    }

    /// Compact key-value metadata row for inspectors and telemetry panels.
    pub fn kv_row(key: impl Into<String>, value: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedKvRow {
            key: String,
            value: String,
        }
        impl RenderOnce for ThemedKvRow {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                let mono = cx.theme().metrics.font_mono.clone();
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .py(px(2.0))
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(11.5))
                            .text_color(colors.fg_muted)
                            .child(self.key),
                    )
                    .child(
                        div()
                            .font_family(mono)
                            .text_size(px(11.5))
                            .text_color(colors.accent)
                            .child(self.value),
                    )
            }
        }
        Self(
            ThemedKvRow {
                key: key.into(),
                value: value.into(),
            }
            .into_any_element(),
        )
    }
}

#[derive(Clone)]
pub struct RegisteredControl<Msg> {
    pub id: ControlId,
    pub pane: PaneId,
    pub region: Rc<str>,
    pub scroll_clip: Option<Rc<str>>,
    pub label: String,
    pub search_haystack: String,
    pub yank: YankSpec,
    pub kind: TargetKind,
    pub on_activate: Option<Msg>,
    pub(crate) field_edit: Option<InlineEditHook<Msg>>,
    pub on_row_move: Option<(Msg, Msg)>,
    pub on_row_delete: Option<Msg>,
    pub table_id: Option<&'static str>,
    pub table_row_key: Option<String>,
    pub table_cell_yanks: Vec<String>,
    pub table_col_key: Option<&'static str>,
    pub(crate) cell_edits: Option<CellEdits<Msg>>,
    /// The group of options this one belongs to.
    pub(crate) option: Option<GroupOption>,
    pub(crate) opens_on_double_click: bool,
    pub(crate) opens_picker: bool,
    pub(crate) submits: bool,
    pub(crate) marks: FieldMarks,
    /// Where the ring can stand inside a row, in reading order.
    pub(crate) parts: Option<Rc<[RowPart]>>,
    /// The key and title of each column that the table can be sorted by.
    pub(crate) sortable: Option<Rc<[(&'static str, &'static str)]>>,
    /// The paragraph that holds this link.
    pub(crate) paragraph: Option<Rc<str>>,
    /// The list row that this control stands in.
    pub(crate) inside: Option<RowHome>,
    /// A row of [UiFrame::list_with].
    pub(crate) is_document_row: bool,
    /// A row away from the view is not laid out.
    pub(crate) drawn: bool,
}

#[derive(Clone)]
pub(crate) struct RowHome {
    pub(crate) table: &'static str,
    pub(crate) row: Rc<str>,
}

/// What an app says about a field's current value.
#[derive(Clone, Default)]
pub(crate) struct FieldMarks {
    pub(crate) missing: bool,
    pub(crate) error: Option<String>,
}

impl<Msg> RegisteredControl<Msg> {
    pub(crate) fn blank(
        id: ControlId,
        pane: PaneId,
        region: Rc<str>,
        label: String,
        search_haystack: String,
        yank: YankSpec,
        kind: TargetKind,
    ) -> Self {
        Self {
            id,
            pane,
            region,
            scroll_clip: None,
            label,
            search_haystack,
            yank,
            kind,
            on_activate: None,
            field_edit: None,
            on_row_move: None,
            on_row_delete: None,
            table_id: None,
            table_row_key: None,
            table_cell_yanks: Vec::new(),
            table_col_key: None,
            cell_edits: None,
            option: None,
            opens_on_double_click: false,
            opens_picker: false,
            submits: false,
            marks: FieldMarks::default(),
            parts: None,
            sortable: None,
            paragraph: None,
            inside: None,
            is_document_row: false,
            drawn: true,
        }
    }

    pub(crate) fn cell_edit(&self, part: RowPart) -> Option<InlineEditHook<Msg>> {
        self.cell_edits.as_ref()?(part.column()?)
    }

    pub(crate) fn first_part(&self) -> RowPart {
        self.parts().first().copied().unwrap_or_default()
    }

    /// The table whose row this is, or is in.
    pub(crate) fn row_table(&self) -> Option<&'static str> {
        let own = self.table_id.filter(|_| self.table_row_key.is_some());
        own.or(self.inside.as_ref().map(|row| row.table))
    }

    pub(crate) fn parts(&self) -> &[RowPart] {
        self.parts.as_deref().unwrap_or_default()
    }

    pub(crate) fn sortable(&self) -> &[(&'static str, &'static str)] {
        self.sortable.as_deref().unwrap_or_default()
    }

    pub(crate) fn cell_yank(&self, part: RowPart) -> Option<&String> {
        self.table_cell_yanks.get(self.cell_index(part)?)
    }

    pub(crate) fn cell_index(&self, part: RowPart) -> Option<usize> {
        let column = part.column()?;
        let mut columns = self.parts().iter().filter_map(|p| p.column());
        columns.position(|c| c == column)
    }

    pub(crate) fn owning_table(&self) -> Option<&'static str> {
        match self.kind {
            TargetKind::TableAction { table } | TargetKind::TableFilterReset { table } => {
                Some(table)
            }
            _ => self.table_id.or(self.inside.as_ref().map(|row| row.table)),
        }
    }

    // Editors and literal copy commands preserve whitespace. A document can
    // have empty lines.
    // All other data controls still need a non-blank representation.
    pub(crate) fn invalid_yank(&self) -> bool {
        self.yank.as_payload().is_some_and(|p| {
            self.yank.copy_on_activate().is_none()
                && !matches!(
                    (&self.kind, p),
                    (TargetKind::VimField { .. }, YankPayload::Inline(_))
                )
                && !p.is_non_empty()
                && !(self.is_document_row && p.is_blank_line())
        })
    }
}

impl<Msg: fmt::Debug> fmt::Debug for RegisteredControl<Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisteredControl")
            .field("id", &self.id)
            .field("pane", &self.pane)
            .field("kind", &self.kind)
            .finish()
    }
}

/// The text of a field or cell and the message that stores another.
pub type InlineEditHook<Msg> = (String, Rc<dyn Fn(String) -> Msg>);
/// Finds the edit of a row's cell by its column.
pub(crate) type CellEdits<Msg> = Rc<dyn Fn(&str) -> Option<InlineEditHook<Msg>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupOption {
    pub(crate) group: String,
    pub(crate) selected: bool,
}

#[derive(Clone, Debug)]
pub struct EditableRowActions<Msg> {
    pub on_activate: Msg,
    pub on_move_up: Msg,
    pub on_move_down: Msg,
    pub on_delete: Msg,
}

pub type MsgDispatcher<Msg> = Rc<dyn Fn(Msg, &mut Window, &mut App)>;
pub type FocusSetter = Rc<dyn Fn(String, &mut App)>;
pub type SortCycler = Rc<dyn Fn(&'static str, &'static str, &mut App)>;
pub type VimClickHandler = Rc<dyn Fn(String, gpui::Point<gpui::Pixels>, &mut App)>;

/// Shell-owned runtime hooks passed into `UiFrame` during `ModalShell::render`.
pub struct ShellRenderEnv<'a, Msg> {
    pub bounds_book: BoundsBook,
    pub focus_handle: FocusHandle,
    pub focused_id: String,
    pub(crate) focus_stop: String,
    pub(crate) part: RowPart,
    pub search_query: String,
    pub search_match: SearchMatch,
    pub editing_cell: Option<(&'static str, String)>,
    pub mode: ModalMode,
    pub dispatcher: MsgDispatcher<Msg>,
    pub set_focus: FocusSetter,
    pub activate_shell_button: FocusSetter,
    pub toggle_row_mark: FocusSetter,
    pub cycle_sort: SortCycler,
    pub on_vim_click: VimClickHandler,
    pub table_selections: &'a HashMap<&'static str, SelectionSet>,
    pub table_sorts: &'a HashMap<&'static str, TableSort>,
    pub table_filters: &'a HashMap<&'static str, String>,
    pub current_rows: &'a HashMap<&'static str, String>,
    pub empty_filter_escape: Option<&'static str>,
    pub(crate) refiltered: Option<&'static str>,
    /// Controls that wait for the focus.
    pub(crate) wanted: Vec<String>,
    /// Where a search started. Its row stays drawn to go back to.
    pub(crate) search_origin: Option<String>,
    /// Register the controls of every row, also of those that aren't drawn.
    pub(crate) registers_all: bool,
    pub table_scrolls: &'a mut HashMap<&'static str, ScrollHandle>,
    pub content_scrolls: &'a mut HashMap<String, ScrollHandle>,
    pub vim_fields: &'a HashMap<String, Entity<VimInputState>>,
    pub cell_editor: Entity<VimInputState>,
    pub visual_ids: HashSet<String>,
    pub open_range: Option<(&'static str, &'a [String])>,
    pub unnamed_register: String,
    pub app_cx: &'a App,
}

/// A field and its live value for one frame. Created by [UiFrame::vim_editor].
/// Use the same handle to build the input and to preview what it displays.
#[must_use = "Mount the editor with single_line or multiline"]
pub struct VimEditor<'a> {
    id: String,
    draft: &'a str,
    active: Option<(String, EmbeddedVimSubmode)>,
    required: bool,
    error: Option<String>,
    placeholder: SharedString,
}

struct FieldLook {
    rows: Option<usize>,
    placeholder: SharedString,
}

impl VimEditor<'_> {
    /// Includes text still in Insert. When idle this borrows the draft.
    pub fn value(&self) -> &str {
        self.active.as_ref().map_or(self.draft, |(text, _)| text)
    }

    /// An idle field can have focus. Only the active editor has a submode.
    pub fn mode(&self) -> Option<EmbeddedVimSubmode> {
        self.active.as_ref().map(|(_, mode)| *mode)
    }

    /// `]r` and `[r` visit this field while it is empty.
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// Say what is wrong with [Self::value]. `]e` and `[e` visit the field
    /// and show the message in the status bar.
    pub fn error(mut self, message: Option<impl Into<String>>) -> Self {
        self.error = message.map(Into::into);
        self
    }

    /// Muted text shown while the field is empty and not being edited.
    /// The label must still say what the field is for.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into().into();
        self
    }

    fn look(&self, rows: Option<usize>) -> FieldLook {
        FieldLook {
            rows,
            placeholder: self.placeholder.clone(),
        }
    }

    fn marks(&self) -> FieldMarks {
        FieldMarks {
            missing: self.required && self.value().trim().is_empty(),
            error: self.error.clone(),
        }
    }

    /// Mount a single-line field. The label supplies search text.
    pub fn single_line<M: Clone + 'static>(
        &self,
        ui: &mut UiFrame<M>,
        label: impl Into<String>,
        on_commit: impl Fn(String) -> M + 'static,
    ) -> SableElement {
        let look = self.look(None);
        ui.vim_field_layout(&self.id, label, self.draft, look, self.marks(), on_commit)
    }

    /// Mount a field where Enter in Insert adds a newline.
    pub fn multiline<M: Clone + 'static>(
        &self,
        ui: &mut UiFrame<M>,
        label: impl Into<String>,
        on_commit: impl Fn(String) -> M + 'static,
    ) -> SableElement {
        self.multiline_rows(ui, label, 4, on_commit)
    }

    /// Mount a soft-wrapped field with space for this many visual rows, at
    /// least one. Enter in Insert adds a newline at any height. Changing the
    /// height preserves an active edit, so a message box can start with one
    /// row and take more as [Self::value] gets longer.
    pub fn multiline_rows<M: Clone + 'static>(
        &self,
        ui: &mut UiFrame<M>,
        label: impl Into<String>,
        rows: usize,
        on_commit: impl Fn(String) -> M + 'static,
    ) -> SableElement {
        let look = self.look(Some(rows.max(1)));
        ui.vim_field_layout(&self.id, label, self.draft, look, self.marks(), on_commit)
    }
}

/// How a scroll area takes its height.
#[derive(Clone, Copy)]
enum ScrollFit {
    Fill,
    Content,
}

impl ScrollFit {
    fn apply<E: Styled>(self, mut el: E) -> E {
        match self {
            Self::Fill => el.flex_1(),
            Self::Content => {
                let style = el.style();
                style.size.height = Some(gpui::Length::Auto);
                style.flex_basis = Some(gpui::Length::Auto);
                style.flex_grow = Some(0.);
                // Everything beside it keeps its height.
                style.flex_shrink = Some(1000.);
                el
            }
        }
    }
}

/// Infallible render-coupled frame builder: records any `FrameError` into the frame sink
/// (failing `check_invariants`) and returns a `#[must_use]` `SableElement` wrapped in a live
/// `BoundsBook` prepaint probe.
pub struct UiFrame<'a, Msg: Clone + 'static> {
    pub(crate) window: Option<&'a Window>,
    pub(crate) viewport: Rect2D,
    pub(crate) command_bars: Vec<CommandBar<Msg>>,
    active_pane: PaneId,
    observed_width: std::cell::Cell<Option<f32>>,
    active_region: Rc<str>,
    pub(crate) active_clip: Option<String>,
    pub(crate) tables_below: Option<&'a HashMap<&'static str, Rc<[String]>>>,
    pub(crate) feedback_active_layer: bool,
    seen_ids: HashSet<ControlId>,
    controls: &'a mut Vec<RegisteredControl<Msg>>,
    frame_errors: &'a mut Vec<FrameError>,
    env: Option<ShellRenderEnv<'a, Msg>>,
    // Reading hides the painted focus ring, while app views still need the
    // same semantic focus to derive previews and the current data item.
    pub(crate) logs: Option<&'a mut HashMap<String, LogState>>,
    pub(crate) reading_areas: HashMap<Rc<str>, Vec<TextRows>>,
    // Only a custom overlay frame receives the model. Keep type erasure
    // inside the shell, as for subscriptions. Authors render against &A.
    pub(crate) modal_app: Option<&'a dyn Any>,
    pub(crate) parked_focus: Option<&'a str>,
    pub(crate) last_columns: Option<&'a HashMap<PaneId, String>>,
    pub(crate) next_focus: Option<&'a str>,
    pub(crate) next_column: Option<(PaneId, &'a str)>,
    pub(crate) requested_vim_fields: &'a mut Vec<(String, String, bool)>,
    pub(crate) requested_tables: &'a mut Vec<&'static str>,
    pub(crate) requested_content_scrolls: Option<&'a mut Vec<String>>,
    requested_content_scroll_entries: Option<&'a mut Vec<MountedScroll>>,
    pub(crate) table_row_order: &'a mut HashMap<&'static str, Rc<[String]>>,
    table_yank_hooks: &'a mut HashMap<&'static str, YankSelectionHook>,
}

impl<'a, Msg: Clone + 'static> UiFrame<'a, Msg> {
    #[allow(clippy::too_many_arguments)]
    pub fn headless(
        pane: PaneId,
        controls: &'a mut Vec<RegisteredControl<Msg>>,
        frame_errors: &'a mut Vec<FrameError>,
        requested_vim_fields: &'a mut Vec<(String, String, bool)>,
        requested_tables: &'a mut Vec<&'static str>,
        requested_content_scrolls: &'a mut Vec<String>,
        table_row_order: &'a mut HashMap<&'static str, Rc<[String]>>,
        table_yank_hooks: &'a mut HashMap<&'static str, YankSelectionHook>,
    ) -> Self {
        Self {
            active_pane: pane,
            command_bars: Vec::new(),
            window: None,
            observed_width: Default::default(),
            active_region: pane.region_target_id().into(),
            active_clip: None,
            tables_below: None,
            feedback_active_layer: true,
            seen_ids: HashSet::new(),
            controls,
            frame_errors,
            viewport: Rect2D::new(0., 0., 1240., 800.),
            env: None,
            logs: None,
            reading_areas: HashMap::new(),
            modal_app: None,
            parked_focus: None,
            next_focus: None,
            next_column: None,
            last_columns: None,
            requested_vim_fields,
            requested_tables,
            requested_content_scrolls: Some(requested_content_scrolls),
            requested_content_scroll_entries: None,
            table_row_order,
            table_yank_hooks,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_gpui(
        pane: PaneId,
        controls: &'a mut Vec<RegisteredControl<Msg>>,
        frame_errors: &'a mut Vec<FrameError>,
        requested_vim_fields: &'a mut Vec<(String, String, bool)>,
        requested_tables: &'a mut Vec<&'static str>,
        requested_content_scroll_entries: &'a mut Vec<MountedScroll>,
        table_row_order: &'a mut HashMap<&'static str, Rc<[String]>>,
        table_yank_hooks: &'a mut HashMap<&'static str, YankSelectionHook>,
        env: ShellRenderEnv<'a, Msg>,
    ) -> Self {
        Self {
            active_pane: pane,
            command_bars: Vec::new(),
            window: None,
            observed_width: Default::default(),
            active_region: pane.region_target_id().into(),
            active_clip: None,
            tables_below: None,
            feedback_active_layer: true,
            seen_ids: HashSet::new(),
            controls,
            frame_errors,
            viewport: env.bounds_book.viewport(),
            env: Some(env),
            logs: None,
            reading_areas: HashMap::new(),
            modal_app: None,
            parked_focus: None,
            next_focus: None,
            next_column: None,
            last_columns: None,
            requested_vim_fields,
            requested_tables,
            requested_content_scrolls: None,
            requested_content_scroll_entries: Some(requested_content_scroll_entries),
            table_row_order,
            table_yank_hooks,
        }
    }

    /// Logical viewport width for choosing compact presentations.
    pub fn viewport_width(&self) -> f32 {
        self.viewport.w
    }

    /// Logical viewport height for choosing which panes to mount.
    pub fn viewport_height(&self) -> f32 {
        self.viewport.h
    }

    /// Logical width of this pane before inner padding. Use it to choose
    /// columns inside a split. On first mount it falls back to the window
    /// width. Sable rebuilds the view when the measured width differs.
    /// Use `viewport_width` to decide which panes to mount.
    pub fn pane_width(&self) -> f32 {
        let width = self
            .env
            .as_ref()
            .and_then(|env| env.bounds_book.get(self.active_pane.region_target_id()))
            .map_or_else(|| self.viewport_width(), |r| r.w);
        self.observed_width.set(Some(width));
        width
    }

    pub fn in_pane(
        &mut self,
        pane: PaneId,
        f: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        self.in_pane_opt(pane, |ui| Some(f(ui)))
            .unwrap_or_else(SableElement::empty)
    }

    pub(crate) fn in_pane_opt(
        &mut self,
        pane: PaneId,
        f: impl FnOnce(&mut Self) -> Option<SableElement>,
    ) -> Option<SableElement> {
        let prev_pane = self.active_pane;
        let prev_region = self.active_region.clone();
        let prev_clip = self.active_clip.clone();
        self.active_pane = pane;
        self.active_region = pane.region_target_id().into();
        self.active_clip = None;
        let last_width = self.observed_width.take();
        let el = f(self);
        let measured = self.observed_width.replace(last_width);
        self.active_pane = prev_pane;
        self.active_region = prev_region;
        self.active_clip = prev_clip;
        el.map(|inner| {
            if let Some(env) = &self.env {
                let mut view =
                    crate::target::probe_view_pane(&env.bounds_book, pane, inner.into_any());
                if let Some(width) = measured {
                    let book = env.bounds_book.clone();
                    view = view.on_children_prepainted(move |_, window, cx| {
                        if book
                            .get_current_epoch(pane.region_target_id())
                            .is_some_and(|r| (r.w - width).abs() > 0.5)
                        {
                            window.defer(cx, |window, _| window.refresh());
                        }
                    });
                }
                SableElement::from_any(view.into_any_element())
            } else {
                inner
            }
        })
    }

    pub fn in_scroll_clip(
        &mut self,
        clip_id: &'static str,
        scroll: Option<&ScrollHandle>,
        f: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        let prev = self.active_clip.clone();
        self.active_clip = Some(clip_id.to_owned());
        let inner = f(self);
        self.active_clip = prev;
        if let Some(env) = &self.env {
            let mut scroller = div()
                .id(SharedString::from(clip_id))
                .size_full()
                .overflow_y_scroll()
                .child(inner.into_any());
            if let Some(sh) = scroll {
                scroller = scroller.track_scroll(sh);
            }
            SableElement::from_any(
                probe_clip_only(&env.bounds_book, clip_id, scroller).into_any_element(),
            )
        } else {
            inner
        }
    }

    /// Group controls in one column of a [SableElement::fill_row]. Vertical
    /// movement stays in the column or visits shared controls (e.g. a
    /// toolbar). Horizontal movement can cross columns on the same visual row.
    /// Use [ShellCtx::focus_in_column] to reach a specific control on activation.
    pub fn focus_column(
        &mut self,
        name: &str,
        build: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        let previous = std::mem::replace(&mut self.active_region, format!("column:{name}").into());
        let element = build(self);
        self.active_region = previous;
        element
    }

    /// Children participate in spatial navigation. A read-only body gets a
    /// keyboard stop on its scrollbar only while it overflows vertically.
    pub fn scroll_area(
        &mut self,
        id: impl Into<String>,
        f: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        self.scroll_area_as(id, ScrollFit::Fill, f)
    }

    /// A [Self::scroll_area] that is only as tall as its content, so what
    /// follows it in a [SableElement::fill_stack] stands right below. It
    /// scrolls once the content no longer fits in the stack.
    pub fn fitted_scroll_area(
        &mut self,
        id: impl Into<String>,
        f: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        self.scroll_area_as(id, ScrollFit::Content, f)
    }

    fn scroll_area_as(
        &mut self,
        id: impl Into<String>,
        fit: ScrollFit,
        f: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        let id = id.into();
        let clip_id = content_clip_id(&id);
        let prev_clip = self.active_clip.replace(clip_id);
        let before_controls = self.controls.len();
        let child = f(self);
        self.active_clip = prev_clip;
        let target = (self.controls.len() == before_controls)
            .then(|| self.scroll_target(&id))
            .flatten();
        self.render_scroll_content(id, vec![child.into_any()], target, None, fit)
    }

    fn scroll_target(&mut self, id: &str) -> Option<ControlId> {
        // Keep the probe for layout and feedback. The shell checks the measured
        // overflow before exposing this target to navigation, hints and search.
        let ctrl = self.blank_control(
            ControlId::new(format!("scroll:{id}")),
            format!("Scroll {id}"),
            format!("scroll {id}").to_lowercase(),
            YankSpec::navigation_only(),
            TargetKind::ScrollRegion {
                scroll_id: id.to_owned(),
            },
            None,
        );
        self.emit_control(ctrl)
    }

    /// Wrap already built content. Use [`Self::scroll_area`] to register child
    /// controls in this clip or give overflowing prose a keyboard stop.
    pub fn scroll_content(&mut self, id: impl Into<String>, child: SableElement) -> SableElement {
        self.render_scroll_content(
            id.into(),
            vec![child.into_any()],
            None,
            None,
            ScrollFit::Fill,
        )
    }

    fn render_scroll_content(
        &mut self,
        id: String,
        children: Vec<AnyElement>,
        target: Option<ControlId>,
        anchor: Option<live_log::Anchor>,
        fit: ScrollFit,
    ) -> SableElement {
        if let Some(scrolls) = self.requested_content_scrolls.as_deref_mut()
            && !scrolls.contains(&id)
        {
            scrolls.push(id.clone());
        }
        if let Some(entries) = self.requested_content_scroll_entries.as_deref_mut() {
            entries.retain(|scroll| scroll.id != id);
            entries.push(MountedScroll {
                id: id.clone(),
                pane: self.active_pane,
                region: self.active_region.to_string(),
            });
        }
        let Some(env) = self.env.as_mut() else {
            return SableElement::stack(children.into_iter().map(SableElement).collect());
        };
        let clip_id = content_clip_id(&id);
        let sh = env.content_scrolls.entry(id.clone()).or_default().clone();
        let scroller = fit
            .apply(div().id(SharedString::from(format!("sable-content-scroll-{id}"))))
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&sh)
            .children(children);
        let mut viewport = div().flex_1().min_w_0().flex().flex_col().overflow_hidden();
        if let Some(anchor) = anchor {
            viewport = viewport.relative().child(anchor.probe(sh.clone()));
        }
        let colors = env.app_cx.theme().colors.clone();
        let scroll = ContentScrollInfo::measure(&sh);
        let mut row = fit
            .apply(selection::scope(
                div(),
                &env.bounds_book,
                self.active_pane,
                Some((&id, sh.clone())),
            ))
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .flex()
            .flex_row()
            .child(viewport.child(fit.apply(probe_scroll(
                &env.bounds_book,
                &clip_id,
                &sh,
                scroller,
            ))));
        if scroll.overflows() {
            let focused = target
                .as_ref()
                .is_some_and(|id| env.focused_id == id.as_str());
            let mut bar = ScrollBar::vertical(&id, sh.clone()).focused(focused);
            if target.is_some() {
                bar = bar.color(colors.fg_muted);
            }
            row = row.child(bar);
        }
        if let Some(target) = target {
            row = fit
                .apply(probe_pane(&env.bounds_book, target.as_str(), row))
                .p(px(1.));
        }
        SableElement::from_any(row.into_any_element())
    }

    /// What `/` looks for while it is typed, and what `n` and `N` look for
    /// afterwards. A row that hides text can add this to its
    /// [ModalItem::search_haystack] when [Self::search_matches] finds it in the
    /// hidden text, so that the search stops at the row.
    pub fn search_query(&self) -> Option<&str> {
        let query = self.env.as_ref()?.search_query.trim();
        (!query.is_empty()).then_some(query)
    }

    /// Whether a text contains [Self::search_query], by the rule for the
    /// controls on the screen. Letters with gaps between them don't count.
    pub fn search_matches(&self, text: &str) -> bool {
        self.search_query()
            .is_some_and(|query| SearchMatch::Contains.accepts(text, query))
    }

    /// Inside a table this names the part with the ring, such as
    /// `trips:check:7`, `trips:row:7` or `trips:cell:7:gate`.
    pub fn focused_id(&self) -> &str {
        self.parked_focus
            .or_else(|| self.env.as_ref().map(|e| e.focus_stop.as_str()))
            .unwrap_or("")
    }

    /// Which control should this layout keep mounted? Includes a pending
    /// [ShellCtx::focus_control] request for a newly opened view. If that
    /// control stays absent, the next frame reflects the actual focus.
    /// Behind a dialog it returns the saved focus for dismissal.
    /// Use [Self::focused_id] for the current keyboard target.
    pub fn focus_destination(&self) -> &str {
        self.next_focus.unwrap_or_else(|| self.focused_id())
    }

    /// Which [Self::focus_column] to keep when only one fits in a screen
    /// pane. Honors a pending [ShellCtx::focus_in_column] request, otherwise
    /// remembers the last column across shared toolbars and dialogs. Choose
    /// the initial column when this returns `None`.
    pub fn active_column(&self) -> Option<&str> {
        if let Some((pane, name)) = self.next_column
            && pane == self.active_pane
        {
            return Some(name);
        }
        self.last_columns?
            .get(&self.active_pane)
            .map(String::as_str)
    }

    /// Current filter query, including when every row was filtered out.
    pub fn table_filter(&self, table_id: &str) -> Option<&str> {
        self.env
            .as_ref()?
            .table_filters
            .get(table_id)
            .map(String::as_str)
    }

    /// Mount beside [Self::table_filter] while the query is active. When a
    /// filter hides the last row, focus moves to this button. Send the reset
    /// message to `update` and call `ctx.set_table_filter(table, "")` there.
    /// The app can clear other criteria in the same update.
    pub fn table_filter_reset(
        &mut self,
        table: &'static str,
        id: impl Into<String>,
        label: impl Into<String>,
        on_reset: Msg,
    ) -> SableElement {
        self.task_button(
            id.into(),
            label.into(),
            ButtonStyle::Secondary,
            TargetKind::TableFilterReset { table },
            on_reset,
        )
    }

    /// A command on this table, such as reviewing a set of marked rows.
    /// If the button disappears after a dialog, keep the next action in the
    /// same table. A surviving row or button keeps its own focus.
    pub fn table_action_button(
        &mut self,
        table: &'static str,
        id: impl Into<String>,
        label: impl Into<String>,
        style: ButtonStyle,
        on_activate: Msg,
    ) -> SableElement {
        self.task_button(
            id.into(),
            label.into(),
            style,
            TargetKind::TableAction { table },
            on_activate,
        )
    }

    /// Number of rows remaining after filtering an already mounted table.
    pub fn table_row_count(&self, table_id: &str) -> Option<usize> {
        self.table_row_order.get(table_id).map(|rows| rows.len())
    }

    /// Can the user invoke Normal row commands here? Check after mounting
    /// the table, before advertising shortcuts. For example, Enter accepts
    /// a proposed range even though the focused row hasn't changed.
    pub fn row_commands_available(&self, table_id: &str) -> bool {
        let Some(env) = &self.env else { return false };
        env.mode.is_quiescent()
            && env.part.column().is_none()
            && self.controls.iter().any(|c| {
                c.id.as_str() == env.focused_id
                    && c.table_id == Some(table_id)
                    && c.table_row_key.is_some()
            })
    }

    /// The row a toolbar command would act on without marks. See
    /// [ShellCtx::current_row]. Call after mounting the table.
    pub fn current_row(&self, table_id: &str) -> Option<&str> {
        let env = self.env.as_ref()?;
        let focused = self
            .controls
            .iter()
            .find(|c| c.id.as_str() == env.focused_id && c.table_id == Some(table_id))
            .and_then(|c| c.table_row_key.as_deref());
        focused.or_else(|| {
            let key = env.current_rows.get(table_id)?;
            let rows = self.table_row_order.get(table_id)?;
            rows.contains(key).then_some(key.as_str())
        })
    }

    /// Call after mounting the table in this frame. Use the matching keys
    /// for the preview, then check [ShellCtx::selected_keys] at dispatch.
    pub fn table_selection(&self, table_id: &str) -> Option<TableSelection> {
        let order = self.table_row_order.get(table_id)?;
        Some(
            self.env
                .as_ref()
                .and_then(|e| e.table_selections.get(table_id))
                .map(|marks| TableSelection::project(marks, order))
                .unwrap_or_default(),
        )
    }

    /// The rows of an open range in view order, also those that aren't drawn,
    /// to show what a command would act on. None without a range in this table.
    /// Works before and after mounting the table.
    pub fn open_range(&self, table_id: &str) -> Option<Vec<String>> {
        let env = self.env.as_ref()?;
        let (_, keys) = env.open_range.filter(|(table, _)| *table == table_id)?;
        let Some(rows) = self.table_row_order.get(table_id) else {
            return Some(keys.to_vec());
        };
        let chosen = rows.iter().filter(|key| env.visual_ids.contains(*key));
        Some(chosen.cloned().collect()).filter(|keys: &Vec<_>| !keys.is_empty())
    }

    /// Total marks, including filtered-out keys. For actions on matching
    /// rows use [ShellCtx::selected_keys] in the table's current order.
    pub fn selected_count(&self, table_id: &'static str) -> usize {
        self.env
            .as_ref()
            .and_then(|e| e.table_selections.get(table_id))
            .map(|s| s.len())
            .unwrap_or(0)
    }

    pub fn unnamed_register(&self) -> &str {
        self.env
            .as_ref()
            .map(|e| e.unnamed_register.as_str())
            .unwrap_or("")
    }

    /// Name static content for pinned feedback without adding a keyboard stop.
    pub fn feedback_region(&self, name: &str, child: SableElement) -> SableElement {
        self.region(name, child)
    }

    /// Send a message when the child comes into view, even partway, and
    /// again if it leaves and returns. Use a stable, unique ID per item.
    /// A remounted child can send the message again, so check the cache
    /// before starting a read.
    pub fn on_visible(&self, id: &str, child: SableElement, message: Msg) -> SableElement {
        let Some(env) = &self.env else {
            return child;
        };
        let dispatch = env.dispatcher.clone();
        let key = SharedString::from(format!("visible:{id}"));
        let active = self.feedback_active_layer;
        let view =
            div()
                .w_full()
                .child(child.0)
                .on_children_prepainted(move |children, window, cx| {
                    let state =
                        window.use_keyed_state(key.clone(), cx, |_, _| std::cell::Cell::new(false));
                    let mask = window.content_mask().bounds;
                    let visible = active && children.iter().any(|b| b.intersects(&mask));
                    if !state.read(cx).replace(visible) && visible {
                        let dispatch = dispatch.clone();
                        let message = message.clone();
                        window.defer(cx, move |window, cx| dispatch(message, window, cx));
                    }
                });
        SableElement::from_any(view.into_any_element())
    }

    /// Name a block for `ShellCtx::reveal_region` and pinned feedback. This
    /// measures the block inside its scroll area without making it a control.
    pub fn region(&self, name: &str, child: SableElement) -> SableElement {
        let Some(env) = &self.env else {
            return child;
        };
        if !self.feedback_active_layer {
            // Preserve layout under the scrim without giving covered text a hit region.
            return SableElement::from_any(
                div().relative().min_w_0().child(child.0).into_any_element(),
            );
        }
        SableElement::from_any(
            crate::target::probe_named_region(
                &env.bounds_book,
                name,
                self.active_clip.clone(),
                child.0,
            )
            .min_w_0()
            .into_any_element(),
        )
    }

    pub fn section_header(
        &self,
        title: impl Into<String>,
        hint: impl Into<String>,
    ) -> SableElement {
        let title = title.into();
        let hint = hint.into();
        if let Some(env) = &self.env {
            let active = env.focused_id.starts_with(self.active_pane.label())
                || self
                    .controls
                    .iter()
                    .any(|c| c.id.as_str() == env.focused_id && c.pane == self.active_pane);
            SableElement::from_any(
                section_caption(title, hint, active, env.app_cx).into_any_element(),
            )
        } else {
            SableElement::text(title)
        }
    }

    fn is_hit(&self, haystack: &str) -> bool {
        let Some(env) = &self.env else {
            return false;
        };
        env.search_match.accepts(haystack, &env.search_query)
    }

    fn wrap_probed(&self, id: &str, haystack: &str, el: AnyElement) -> SableElement {
        let Some(env) = &self.env else {
            return SableElement::from_any(el);
        };
        let focused = env.focused_id == id;
        let hit = self.is_hit(haystack);
        let wrapped = if let Some(clip) = &self.active_clip {
            probe_clipped_target(
                &env.bounds_book,
                id.to_owned(),
                clip.clone(),
                focused,
                hit,
                env.app_cx,
                el,
            )
        } else {
            probe_target(
                &env.bounds_book,
                id.to_owned(),
                focused,
                hit,
                env.app_cx,
                el,
            )
        };
        SableElement::from_any(wrapped.into_any_element())
    }

    // A light theme can use its deepest background for the dialog itself.
    fn well(&self, colors: &crate::theme::ThemeColors) -> gpui::Hsla {
        if self.active_pane == PaneId::Overlay {
            colors.dialog_field()
        } else {
            colors.bg_deep
        }
    }

    fn emit_control(&mut self, ctrl: RegisteredControl<Msg>) -> Option<ControlId> {
        if ctrl.invalid_yank() {
            self.frame_errors
                .push(FrameError::EmptyYankPayload(ctrl.id.to_string()));
            return None;
        }
        if !self.seen_ids.insert(ctrl.id.clone()) {
            self.frame_errors
                .push(FrameError::DuplicateControlId(ctrl.id.to_string()));
            return None;
        }
        let id = ctrl.id.clone();
        self.controls.push(ctrl);
        Some(id)
    }

    fn blank_control(
        &self,
        id: ControlId,
        label: String,
        haystack: String,
        yank: YankSpec,
        kind: TargetKind,
        on_activate: Option<Msg>,
    ) -> RegisteredControl<Msg> {
        let mut ctrl = RegisteredControl::blank(
            id,
            self.active_pane,
            self.active_region.clone(),
            label,
            haystack,
            yank,
            kind,
        );
        ctrl.scroll_clip = self.active_clip.as_deref().map(Rc::from);
        ctrl.on_activate = on_activate;
        ctrl
    }

    fn render_button_el(
        &self,
        id: &str,
        label: impl Into<String>,
        style: ButtonStyle,
        msg: Msg,
    ) -> AnyElement {
        let mut btn = SableButton::new(id.to_owned(), label.into()).style(style);
        if let Some(env) = &self.env {
            let disp = env.dispatcher.clone();
            let set_f = env.set_focus.clone();
            let id_s = id.to_owned();
            btn = btn
                .focused(env.focused_id == id)
                .on_click(move |_, win, cx| {
                    set_f(id_s.clone(), cx);
                    disp(msg.clone(), win, cx);
                });
        }
        btn.into_any_element()
    }

    /// Copy literal text on click, activation or control yank. Whitespace
    /// is data. The empty string leaves the clipboard unchanged.
    /// Use [VimEditor::value] for the text currently visible during editing.
    pub fn copy_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
    ) -> SableElement {
        self.shell_button(
            ControlId::new(id),
            label.into(),
            TargetKind::Action,
            YankSpec(YankPolicy::Copy(YankPayload::inline(value))),
        )
    }

    /// Give a custom modal a visible Cancel button. Activation takes the
    /// same path as Escape or the shell's Close button, popping the layer
    /// before sending [CustomModalSpec::on_dismiss] exactly once.
    pub fn dismiss_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
    ) -> SableElement {
        let id = ControlId::new(id);
        if self.modal_app.is_none() {
            self.frame_errors
                .push(FrameError::DismissOutsideModal(id.to_string()));
            return SableElement::text(format!("[FRAME-ERR: {id}]"));
        }
        self.shell_button(
            id,
            label.into(),
            TargetKind::ModalDismiss,
            YankSpec::action_no_yank(),
        )
    }

    fn shell_button(
        &mut self,
        id: ControlId,
        label: String,
        kind: TargetKind,
        yank: YankSpec,
    ) -> SableElement {
        let hay = label.to_lowercase();
        let ctrl = self.blank_control(id, label, hay, yank, kind, None);
        self.shell_button_control(ctrl, ButtonStyle::Secondary, None)
    }

    fn shell_button_control(
        &mut self,
        ctrl: RegisteredControl<Msg>,
        style: ButtonStyle,
        action: Option<&str>,
    ) -> SableElement {
        let (id, label, hay) = (
            ctrl.id.clone(),
            ctrl.label.clone(),
            ctrl.search_haystack.clone(),
        );
        if self.emit_control(ctrl).is_none() {
            return SableElement::text(format!("[FRAME-ERR: {id}]"));
        }
        let mut button = if let Some(action) = action {
            SableButton::for_action(id.as_str(), action, label.into())
        } else {
            SableButton::new(id.as_str().to_owned(), label)
        }
        .style(style);
        if let Some(env) = &self.env {
            let activate = env.activate_shell_button.clone();
            let key = id.as_str().to_owned();
            button = button.focused(env.focused_id == key);
            button = button.on_click(move |_, _, cx| activate(key.clone(), cx));
        }
        self.wrap_probed(id.as_str(), &hay, button.into_any_element())
    }

    /// Data-bearing button: requires a non-empty `YankPayload`.
    pub fn button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        yank: YankPayload,
        on_activate: Msg,
    ) -> SableElement {
        self.styled_button(id, label, ButtonStyle::Secondary, yank, on_activate)
    }

    pub fn styled_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        style: ButtonStyle,
        yank: YankPayload,
        on_activate: Msg,
    ) -> SableElement {
        self.styled_action_button(id, label.into(), style, Some(yank), on_activate)
    }

    /// Pure side-effect trigger with explicit `Option<YankPayload>` (`None` tracked in `non_yankable_actions`).
    pub fn action_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<ButtonLabel>,
        yank: Option<YankPayload>,
        on_activate: Msg,
    ) -> SableElement {
        self.styled_action_button(id, label, ButtonStyle::Secondary, yank, on_activate)
    }

    /// The main action of a form, which `Ctrl+Enter` presses from any control
    /// in the same pane or dialog. A field being edited commits first, so
    /// check the draft in `update` when handling the message.
    pub fn submit_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<ButtonLabel>,
        on_submit: Msg,
    ) -> SableElement {
        let id = id.into();
        let pane = self.active_pane;
        if self.controls.iter().any(|c| c.submits && c.pane == pane) {
            self.frame_errors.push(FrameError::SecondSubmit(id.clone()));
        }
        let button =
            self.styled_action_button(id.as_str(), label, ButtonStyle::Primary, None, on_submit);
        if let Some(ctrl) = self.controls.iter_mut().find(|c| c.id.as_str() == id) {
            ctrl.submits = true;
        }
        button
    }

    pub fn styled_action_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<ButtonLabel>,
        style: ButtonStyle,
        yank: Option<YankPayload>,
        on_activate: Msg,
    ) -> SableElement {
        let command = label.into();
        let label = command.caption();
        let hay = label.to_lowercase();
        let spec = match yank {
            Some(p) => YankSpec::payload(p),
            None => YankSpec::action_no_yank(),
        };
        let ctrl = self.blank_control(
            ControlId::new(id),
            label,
            hay,
            spec,
            TargetKind::Action,
            Some(on_activate),
        );
        self.shell_button_control(ctrl, style, Some(&command.action))
    }

    /// A pointer click updates surrounding content without committing or
    /// leaving the active editor. Use for actions independent of its draft,
    /// such as showing new messages. Save and Post use ordinary buttons.
    pub fn keep_editing_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        on_activate: Msg,
    ) -> SableElement {
        self.task_button(
            id.into(),
            label.into(),
            ButtonStyle::Secondary,
            TargetKind::KeepEditing,
            on_activate,
        )
    }

    fn task_button(
        &mut self,
        id: String,
        label: String,
        style: ButtonStyle,
        kind: TargetKind,
        msg: Msg,
    ) -> SableElement {
        let ctrl = self.blank_control(
            ControlId::new(id),
            label.clone(),
            label.to_lowercase(),
            YankSpec::action_no_yank(),
            kind,
            Some(msg),
        );
        self.shell_button_control(ctrl, style, None)
    }

    pub fn toggle(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        checked: bool,
        on_toggle: Msg,
    ) -> SableElement {
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = label.to_lowercase();
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            label.clone(),
            hay.clone(),
            YankSpec::payload(YankPayload::inline(format!("{label}={checked}"))),
            TargetKind::Toggle,
            Some(on_toggle.clone()),
        );
        match self.emit_control(ctrl) {
            Some(_) => {
                let mut sw = SableSwitch::new(
                    SharedString::from(ctrl_id.as_str().to_owned()),
                    label,
                    checked,
                );
                if let Some(env) = &self.env {
                    let disp = env.dispatcher.clone();
                    let set_f = env.set_focus.clone();
                    let id_s = ctrl_id.as_str().to_owned();
                    sw = sw.on_change(move |_, win, cx| {
                        set_f(id_s.clone(), cx);
                        disp(on_toggle.clone(), win, cx);
                    });
                }
                let switch = self.wrap_probed(ctrl_id.as_str(), &hay, sw.into_any_element());
                SableElement(
                    div()
                        .max_w_full()
                        .flex_shrink_0()
                        .child(switch.0)
                        .into_any_element(),
                )
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    /// Give each option a unique nonblank key. Use `("any", "Any")` for no filter.
    /// Segmented choice strip where EVERY option is an individual first-class spatial target
    /// (`{id}:{option_key}`) with its own focus ring, `h/l` step, `f` hint, `/` search, and `yy` yank.
    pub fn segmented(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        selected: &str,
        options: &[(&str, &str)],
        on_select: impl Fn(String) -> Msg + 'static,
    ) -> SableElement {
        let group_id = id.into();
        let group_label = label.into();
        let on_sel_rc: Rc<dyn Fn(String) -> Msg> = Rc::new(on_select);
        let mut items: Vec<AnyElement> = Vec::with_capacity(options.len());

        for (i, &(opt_key, opt_label)) in options.iter().enumerate() {
            if opt_key.trim().is_empty() {
                self.frame_errors.push(FrameError::BlankOptionKey {
                    group: group_id.clone(),
                    position: i + 1,
                });
                continue;
            }
            let full_id = format!("{group_id}:{opt_key}");
            let ctrl_id = ControlId::new(full_id);
            let hay = format!("{group_label} {opt_label} {opt_key}").to_lowercase();
            let msg = (on_sel_rc)(opt_key.to_owned());
            let mut ctrl = self.blank_control(
                ctrl_id.clone(),
                opt_label.to_owned(),
                hay.clone(),
                YankSpec::payload(YankPayload::inline(opt_key)),
                TargetKind::Choice,
                Some(msg.clone()),
            );
            let is_sel = opt_key == selected;
            ctrl.option = Some(GroupOption {
                group: group_id.clone(),
                selected: is_sel,
            });
            let item_el = match self.emit_control(ctrl) {
                Some(_) => {
                    let el = if let Some(env) = &self.env {
                        let colors = env.app_cx.theme().colors.clone();
                        let disp = env.dispatcher.clone();
                        let set_f = env.set_focus.clone();
                        let id_s = ctrl_id.as_str().to_owned();
                        let mut pill = div()
                            .id(SharedString::from(format!("sable-seg-{id_s}")))
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .whitespace_nowrap()
                            .on_click(move |_, win, cx| {
                                set_f(id_s.clone(), cx);
                                disp(msg.clone(), win, cx);
                            })
                            .child(opt_label.to_owned());
                        let hover = if is_sel {
                            colors.accent.alpha(0.28)
                        } else {
                            colors.fg_strong.alpha(0.07)
                        };
                        let pressed = colors.accent.alpha(0.34);
                        pill = pill
                            .hover(move |s| s.bg(hover))
                            .active(move |s| s.bg(pressed));
                        if is_sel {
                            pill = pill
                                .bg(colors.accent.alpha(0.22))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg_strong);
                        } else {
                            pill = pill.text_color(colors.fg_alt);
                        }
                        pill.into_any_element()
                    } else {
                        div().child(opt_label.to_owned()).into_any_element()
                    };
                    self.wrap_probed(ctrl_id.as_str(), &hay, el).0
                }
                None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")).0,
            };
            items.push(item_el);
        }

        let track = if let Some(env) = &self.env {
            let colors = env.app_cx.theme().colors.clone();
            let mut row = div()
                .rounded(px(6.0))
                .bg(self.well(&colors))
                .p(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0));
            for item in items {
                row = row.child(item);
            }
            div()
                .flex()
                .flex_row()
                .items_center()
                .child(row)
                .into_any_element()
        } else {
            let mut row = div().flex().flex_row().gap(px(2.0));
            for item in items {
                row = row.child(item);
            }
            row.into_any_element()
        };
        SableElement(track)
    }

    /// Give each option a unique nonblank key. Use `("any", "Any")` for no filter.
    /// Radio group where EVERY option is an individual first-class spatial target
    /// (`{id}:{option_key}`) with its own focus ring, `h/l` step, `f` hint, `/` search, and `yy` yank.
    pub fn radio_group(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        selected: &str,
        options: &[(&str, &str)],
        on_select: impl Fn(String) -> Msg + 'static,
    ) -> SableElement {
        let group_id = id.into();
        let group_label = label.into();
        let on_sel_rc: Rc<dyn Fn(String) -> Msg> = Rc::new(on_select);
        let mut items: Vec<AnyElement> = Vec::with_capacity(options.len());

        for (i, &(opt_key, opt_label)) in options.iter().enumerate() {
            if opt_key.trim().is_empty() {
                self.frame_errors.push(FrameError::BlankOptionKey {
                    group: group_id.clone(),
                    position: i + 1,
                });
                continue;
            }
            let full_id = format!("{group_id}:{opt_key}");
            let ctrl_id = ControlId::new(full_id);
            let hay = format!("{group_label} {opt_label} {opt_key}").to_lowercase();
            let msg = (on_sel_rc)(opt_key.to_owned());
            let mut ctrl = self.blank_control(
                ctrl_id.clone(),
                opt_label.to_owned(),
                hay.clone(),
                YankSpec::payload(YankPayload::inline(opt_key)),
                TargetKind::Choice,
                Some(msg.clone()),
            );
            let is_sel = opt_key == selected;
            ctrl.option = Some(GroupOption {
                group: group_id.clone(),
                selected: is_sel,
            });
            let item_el = match self.emit_control(ctrl) {
                Some(_) => {
                    let el = if let Some(env) = &self.env {
                        let colors = env.app_cx.theme().colors.clone();
                        let disp = env.dispatcher.clone();
                        let set_f = env.set_focus.clone();
                        let id_s = ctrl_id.as_str().to_owned();
                        let dot = choice_mark(&colors, is_sel);
                        let mut opt = div()
                            .id(SharedString::from(format!("sable-rad-{id_s}")))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(if is_sel {
                                colors.accent.alpha(0.14)
                            } else {
                                self.well(&colors)
                            })
                            .cursor_pointer()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .on_click(move |_, win, cx| {
                                set_f(id_s.clone(), cx);
                                disp(msg.clone(), win, cx);
                            })
                            .child(dot)
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(12.0))
                                    .font_weight(if is_sel {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_sel { colors.fg_strong } else { colors.fg })
                                    .child(opt_label.to_owned()),
                            );
                        if !is_sel {
                            opt = opt.hover(|s| s.bg(colors.surface));
                        }
                        opt.into_any_element()
                    } else {
                        div().child(opt_label.to_owned()).into_any_element()
                    };
                    self.wrap_probed(ctrl_id.as_str(), &hay, el).0
                }
                None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")).0,
            };
            items.push(item_el);
        }

        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        for item in items {
            row = row.child(div().max_w_full().flex_shrink_0().child(item));
        }
        SableElement(row.into_any_element())
    }

    /// A single full-width option for switching between records with their own status.
    /// Use distinct IDs such as `trip:basel`. The dot tracks `selected` independently
    /// of keyboard focus. The label, optional badge and detail share one hit target,
    /// hint, search entry and yank. Use [Self::radio_group] for short choices.
    pub fn choice_card(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        detail: impl Into<String>,
        selected: bool,
        badge: Option<(&str, SableTone)>,
        on_select: Msg,
    ) -> SableElement {
        let id = ControlId::new(id);
        let label = label.into();
        let detail = detail.into();
        let mut text = format!("{label}  {detail}");
        if let Some((status, _)) = badge {
            text.push_str("  ");
            text.push_str(status);
        }
        let hay = text.to_lowercase();
        let ctrl = self.blank_control(
            id.clone(),
            label.clone(),
            hay.clone(),
            YankSpec::payload(YankPayload::inline(text)),
            TargetKind::Choice,
            Some(on_select.clone()),
        );
        if self.emit_control(ctrl).is_none() {
            return SableElement::text(format!("[FRAME-ERR: {id}]"));
        }
        let Some(env) = &self.env else {
            return SableElement::text(label);
        };
        let colors = &env.app_cx.theme().colors;
        let mut title = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .child(choice_mark(colors, selected))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.fg_strong)
                    .child(label),
            );
        if let Some((status, tone)) = badge {
            title = title.child(SableBadge::new(status.to_owned(), tone));
        }
        let disp = env.dispatcher.clone();
        let set_focus = env.set_focus.clone();
        let key = id.as_str().to_owned();
        let card = div()
            .id(SharedString::from(format!("sable-card-{key}")))
            .w_full()
            .min_w_0()
            .px(px(9.))
            .py(px(6.))
            .rounded(px(5.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .bg(if selected {
                colors.accent.alpha(0.14)
            } else {
                colors.bg_sunken
            })
            .hover(|s| {
                s.bg(if selected {
                    colors.accent.alpha(0.22)
                } else {
                    colors.surface
                })
            })
            .cursor_pointer()
            .on_click(move |_, win, cx| {
                set_focus(key.clone(), cx);
                disp(on_select.clone(), win, cx);
            })
            .child(title)
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(colors.fg)
                    .child(detail),
            );
        self.wrap_probed(id.as_str(), &hay, card.into_any_element())
    }

    pub fn filter_chips(
        &mut self,
        prefix: &str,
        active_id: &str,
        chips: &[(&str, &str)],
        on_pick: impl Fn(String) -> Msg,
    ) -> SableElement {
        let mut cluster = SableCluster::new();
        for &(cid, lbl) in chips {
            let full_id = format!("{prefix}:{cid}");
            let style = if cid == active_id {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Ghost
            };
            let ctrl_id = ControlId::new(full_id);
            let hay = format!("chip filter {lbl}").to_lowercase();
            let msg = on_pick(cid.to_owned());
            let ctrl = self.blank_control(
                ctrl_id.clone(),
                lbl.to_owned(),
                hay.clone(),
                YankSpec::payload(YankPayload::inline(cid)),
                TargetKind::Toggle,
                Some(msg.clone()),
            );
            let el = match self.emit_control(ctrl) {
                Some(_) => {
                    let btn = self.render_button_el(ctrl_id.as_str(), lbl, style, msg);
                    self.wrap_probed(ctrl_id.as_str(), &hay, btn)
                }
                None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
            };
            cluster = cluster.child(el.into_any());
        }
        SableElement::from_any(cluster.into_any_element())
    }

    pub fn picker_trigger(
        &mut self,
        id: impl Into<String>,
        display_label: impl Into<String>,
        yank: YankPayload,
        on_open: Msg,
    ) -> SableElement {
        let display = display_label.into();
        let ctrl_id = ControlId::new(id);
        let hay = display.to_lowercase();
        let mut ctrl = self.blank_control(
            ctrl_id.clone(),
            display.clone(),
            hay.clone(),
            YankSpec::payload(yank),
            TargetKind::Action,
            Some(on_open.clone()),
        );
        ctrl.opens_picker = true;
        match self.emit_control(ctrl) {
            Some(_) => {
                let el = if let Some(env) = &self.env {
                    let colors = env.app_cx.theme().colors.clone();
                    let mono = env.app_cx.theme().metrics.font_mono.clone();
                    let disp = env.dispatcher.clone();
                    let set_f = env.set_focus.clone();
                    let id_s = ctrl_id.as_str().to_owned();
                    div()
                        .id(SharedString::from(format!("sable-pick-{id_s}")))
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(5.0))
                        .bg(self.well(&colors))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .on_click(move |_, win, cx| {
                            set_f(id_s.clone(), cx);
                            disp(on_open.clone(), win, cx);
                        })
                        .child(
                            div()
                                .font_family(mono)
                                .text_size(px(12.0))
                                .text_color(colors.fg_strong)
                                .child(display.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(colors.fg_muted)
                                .child("RET search ▾"),
                        )
                        .into_any_element()
                } else {
                    div().child(display).into_any_element()
                };
                self.wrap_probed(ctrl_id.as_str(), &hay, el)
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    /// Bind the draft and live preview to a single field ID. Read
    /// [VimEditor::value] when rendering, even before mounting the field
    /// in a scroll area. In `update` save the draft delivered by the
    /// commit callback. A click can commit and then submit in one frame.
    pub fn vim_editor<'v>(&self, id: impl Into<String>, draft: &'v str) -> VimEditor<'v> {
        let id = id.into();
        let active = self
            .active_field(&id)
            .map(|field| (field.display_value(), field.submode()));
        VimEditor {
            id,
            draft,
            active,
            required: false,
            error: None,
            placeholder: SharedString::default(),
        }
    }

    /// Current editor text for a live preview. Returns `None` when this field
    /// isn't being edited. Persist the value delivered by [Self::vim_field]'s
    /// commit callback, since a button can outlive the preview that built it.
    pub fn editing_value(&self, id: &str) -> Option<String> {
        self.active_field(id).map(VimInputState::display_value)
    }

    /// The current Vim mode of the field being edited. Focus alone doesn't
    /// tell you whether Enter will open the editor or leave it.
    pub fn editing_mode(&self, id: &str) -> Option<sable_core::core::EmbeddedVimSubmode> {
        self.active_field(id).map(VimInputState::submode)
    }

    fn active_field(&self, id: &str) -> Option<&VimInputState> {
        let env = self.env.as_ref()?;
        if env.focused_id != id
            || !matches!(env.mode, ModalMode::VimEdit { .. })
            || env.editing_cell.is_some()
        {
            return None;
        }
        let field = env.vim_fields.get(id)?.read(env.app_cx);
        field.is_active_edit().then_some(field)
    }

    /// For a live preview, [Self::vim_editor] binds the input and its
    /// displayed value to the same ID.
    ///
    /// The shell owns the `vim-engine-rs` buffer and routes IME input during paint.
    /// Leaving the field delivers its value through `on_commit`, including when a
    /// click activates another control. Store the draft here and validate it when
    /// handling Save. A Save message built in the previous frame can be stale.
    /// A control yank copies the exact field value, including whitespace. An
    /// empty editor leaves the clipboard and registers untouched.
    pub fn vim_field(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: &str,
        multiline: bool,
        on_commit: impl Fn(String) -> Msg + 'static,
    ) -> SableElement {
        let look = FieldLook {
            rows: multiline.then_some(4),
            placeholder: SharedString::default(),
        };
        self.vim_field_layout(id, label, value, look, FieldMarks::default(), on_commit)
    }

    fn vim_field_layout(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: &str,
        FieldLook { rows, placeholder }: FieldLook,
        marks: FieldMarks,
        on_commit: impl Fn(String) -> Msg + 'static,
    ) -> SableElement {
        let multiline = rows.is_some();
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = format!("{label} {value}").to_lowercase();
        self.requested_vim_fields
            .push((ctrl_id.as_str().to_owned(), value.to_owned(), multiline));
        let mut ctrl = self.blank_control(
            ctrl_id.clone(),
            label,
            hay.clone(),
            YankSpec::payload(YankPayload::inline(value)),
            TargetKind::VimField { multiline },
            None,
        );
        ctrl.field_edit = Some((value.to_owned(), Rc::new(on_commit)));
        ctrl.marks = marks;
        match self.emit_control(ctrl) {
            Some(_) => {
                if let Some(env) = &self.env
                    && let Some(entity) = env.vim_fields.get(ctrl_id.as_str())
                {
                    let focused = env.focused_id == ctrl_id.as_str();
                    let click_cb = env.on_vim_click.clone();
                    let id_s = ctrl_id.as_str().to_owned();
                    let vim = VimInput::new(
                        SharedString::from(ctrl_id.as_str().to_owned()),
                        entity.clone(),
                    )
                    .visible_rows(rows)
                    .placeholder(Some(placeholder))
                    .ui_focused(focused)
                    .show_entry_hint(env.mode.is_quiescent())
                    .in_dialog(self.active_pane == PaneId::Overlay)
                    .ime_focus(env.focus_handle.clone())
                    .on_mouse_down(move |ev, _, cx| {
                        click_cb(id_s.clone(), ev.position, cx);
                    });
                    // The editor and its hit box must fit the measured target.
                    // A minimum here can steal clicks from the next column.
                    let wrapped = div().flex_1().min_w_0().child(vim).into_any_element();
                    self.wrap_probed(ctrl_id.as_str(), &hay, wrapped)
                } else if let Some(env) = &self.env {
                    let field = FirstVimFrame {
                        id: SharedString::from(ctrl_id.as_str().to_owned()),
                        value: value.to_owned(),
                        rows,
                        placeholder: Some(placeholder),
                        focused: env.focused_id == ctrl_id.as_str(),
                        entry_hint: env.mode.is_quiescent(),
                        in_dialog: self.active_pane == PaneId::Overlay,
                    };
                    let placeholder = div().flex_1().min_w_0().child(field).into_any_element();
                    self.wrap_probed(ctrl_id.as_str(), &hay, placeholder)
                } else {
                    SableElement::text(value.to_owned())
                }
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    pub fn tree_branch(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        expanded: bool,
        on_toggle: Msg,
    ) -> SableElement {
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = label.to_lowercase();
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            label.clone(),
            hay.clone(),
            YankSpec::payload(YankPayload::inline(label.clone())),
            TargetKind::TreeItem {
                has_children: true,
                expanded,
                branch_id: ctrl_id.as_str().to_owned(),
            },
            Some(on_toggle.clone()),
        );
        match self.emit_control(ctrl) {
            Some(_) => {
                let glyph = if expanded { "▾" } else { "▸" };
                let el = if let Some(env) = &self.env {
                    let colors = env.app_cx.theme().colors.clone();
                    let disp = env.dispatcher.clone();
                    let set_f = env.set_focus.clone();
                    let id_s = ctrl_id.as_str().to_owned();
                    div()
                        .id(SharedString::from(format!("sable-tb-{id_s}")))
                        .w_full()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .on_click(move |_, win, cx| {
                            set_f(id_s.clone(), cx);
                            disp(on_toggle.clone(), win, cx);
                        })
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(colors.fg_muted)
                                .child(glyph),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg)
                                .child(label.clone()),
                        )
                        .into_any_element()
                } else {
                    div().child(format!("{glyph} {label}")).into_any_element()
                };
                self.wrap_probed(ctrl_id.as_str(), &hay, el)
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    pub fn tree_leaf(
        &mut self,
        id: impl Into<String>,
        branch_id: &'static str,
        label: impl Into<String>,
        active: bool,
        yank: YankPayload,
        on_activate: Msg,
    ) -> SableElement {
        self.tree_leaf_counted(id, branch_id, label, None, active, yank, on_activate)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tree_leaf_counted(
        &mut self,
        id: impl Into<String>,
        branch_id: &'static str,
        label: impl Into<String>,
        count: Option<usize>,
        active: bool,
        yank: YankPayload,
        on_activate: Msg,
    ) -> SableElement {
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = label.to_lowercase();
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            label.clone(),
            hay.clone(),
            YankSpec::payload(yank),
            TargetKind::TreeItem {
                has_children: false,
                expanded: false,
                branch_id: branch_id.to_owned(),
            },
            Some(on_activate.clone()),
        );
        match self.emit_control(ctrl) {
            Some(_) => {
                let el = if let Some(env) = &self.env {
                    let colors = env.app_cx.theme().colors.clone();
                    let mono = env.app_cx.theme().metrics.font_mono.clone();
                    let disp = env.dispatcher.clone();
                    let set_f = env.set_focus.clone();
                    let id_s = ctrl_id.as_str().to_owned();
                    let mut row = div()
                        .id(SharedString::from(format!("sable-tl-{id_s}")))
                        .w_full()
                        .pl(px(20.0))
                        .pr(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .on_click(move |_, win, cx| {
                            set_f(id_s.clone(), cx);
                            disp(on_activate.clone(), win, cx);
                        });
                    if active {
                        row = row.bg(colors.surface_raised);
                    }
                    row = row.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if active { colors.fg_strong } else { colors.fg })
                            .child(label.clone()),
                    );
                    if let Some(n) = count {
                        row = row.child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .bg(self.well(&colors))
                                .font_family(mono)
                                .text_size(px(10.5))
                                .text_color(colors.fg_muted)
                                .child(n.to_string()),
                        );
                    }
                    row.into_any_element()
                } else {
                    div().child(label).into_any_element()
                };
                self.wrap_probed(ctrl_id.as_str(), &hay, el)
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    /// Row that `Alt+j` and `Alt+k` move, `dd` deletes and Enter activates.
    /// The bottom bar names those keys while the row has focus.
    pub fn editable_list_row(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        yank: YankPayload,
        actions: EditableRowActions<Msg>,
    ) -> SableElement {
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = label.to_lowercase();
        let mut ctrl = self.blank_control(
            ctrl_id.clone(),
            label.clone(),
            hay.clone(),
            YankSpec::payload(yank),
            TargetKind::EnvItem { index: 0 },
            Some(actions.on_activate.clone()),
        );
        ctrl.on_row_move = Some((actions.on_move_up, actions.on_move_down));
        ctrl.on_row_delete = Some(actions.on_delete);
        match self.emit_control(ctrl) {
            Some(_) => {
                let el = if let Some(env) = &self.env {
                    let colors = env.app_cx.theme().colors.clone();
                    let mono = env.app_cx.theme().metrics.font_mono.clone();
                    let disp = env.dispatcher.clone();
                    let set_f = env.set_focus.clone();
                    let id_s = ctrl_id.as_str().to_owned();
                    let act = actions.on_activate;
                    div()
                        .id(SharedString::from(format!("sable-er-{id_s}")))
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(self.well(&colors))
                        .cursor_pointer()
                        .on_click(move |_, win, cx| {
                            set_f(id_s.clone(), cx);
                            disp(act.clone(), win, cx);
                        })
                        .child(
                            div()
                                .font_family(mono)
                                .text_size(px(12.0))
                                .text_color(colors.fg_strong)
                                .child(label.clone()),
                        )
                        .into_any_element()
                } else {
                    div().child(label).into_any_element()
                };
                self.wrap_probed(ctrl_id.as_str(), &hay, el)
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    /// Registers ALL filter-visible `ModalItem` rows logically (never early-returning on a single
    /// row error so no partial frames occur).
    pub fn collection<T: ModalItem>(
        &mut self,
        prefix: &str,
        rows: &[T],
        on_activate: impl Fn(&T) -> Msg,
    ) -> SableElement {
        let mut items = Vec::with_capacity(rows.len());
        for (idx, row) in rows.iter().enumerate() {
            let key = row.item_key().to_string();
            let ctrl_id = ControlId::new(format!("{prefix}:{key}"));
            let hay = row.search_haystack();
            let msg = on_activate(row);
            let ctrl = self.blank_control(
                ctrl_id.clone(),
                key.clone(),
                hay.clone(),
                YankSpec::payload(row.yank_item()),
                TargetKind::CollectionRow { index: idx },
                Some(msg.clone()),
            );
            match self.emit_control(ctrl) {
                Some(_) => {
                    let el = self.render_button_el(
                        ctrl_id.as_str(),
                        row.yank_item().status_summary(),
                        ButtonStyle::Ghost,
                        msg,
                    );
                    items.push(self.wrap_probed(ctrl_id.as_str(), &hay, el));
                }
                None => items.push(SableElement::text(format!("[FRAME-ERR: {ctrl_id}]"))),
            }
        }
        SableElement::stack(items)
    }

    /// Full modal-native `Table`: shell owns view-only sort permutation, `SelectionSet`, `ScrollHandle`,
    /// `w` and `b` over the parts of a row, inline `VimInput` cell editing, `/` search, `:filter`, `:sort`, and view-order `yy`!
    /// Native flex-fill sticky-header modal table: single aligned sortable header row,
    /// full-row focus + visual range highlighting, proportional vertical scrollbar thumb,
    /// and live scroll position footer (showing exact remaining rows above/below).
    pub fn table<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        self.table_with_tone(spec, rows, |_, _| None, on_row_activate)
    }

    /// Highlight exceptional rows without replacing their check, range indicator or focus ring.
    /// Return `None` for the ordinary row treatment.
    pub fn table_with_tone<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        tone: impl Fn(&T, TableRowState) -> Option<SableTone>,
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        self.render_table(
            spec,
            rows,
            TableOptions::default(),
            tone,
            None,
            on_row_activate,
        )
    }

    /// Use the same columns, row identities and shell behavior at either density.
    pub fn table_with_options<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        options: TableOptions,
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        self.render_table(spec, rows, options, |_, _| None, None, on_row_activate)
    }

    /// A list whose rows are drawn with `ui`, so that they can hold links,
    /// buttons and fields. Only rows near the view are drawn, which suits a
    /// long document with a row for each line. IDs inside a row need the key
    /// of the row as a word of its own, such as `comment:7`. The columns of
    /// `spec` name what `:sort` can order by, and are not drawn.
    pub fn list_with<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        options: TableOptions,
        row_view: impl FnMut(&T, &mut UiFrame<'_, Msg>) -> SableElement,
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        if let Some(logs) = &mut self.logs
            && let Some(state) = logs.get_mut(&format!("clip:table:{}", spec.id))
        {
            state.tail = None;
        }
        self.draw_list(spec, rows, options, row_view, on_row_activate)
    }

    fn draw_list<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        options: TableOptions,
        mut row_view: impl FnMut(&T, &mut UiFrame<'_, Msg>) -> SableElement,
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        let options = TableOptions {
            list: true,
            ..options
        };
        self.render_table(
            spec,
            rows,
            options,
            |_, _| None,
            Some(&mut row_view),
            on_row_activate,
        )
    }

    /// The row that has the focus, itself or through a control inside it.
    fn row_of(&self, stop: &str, table: &str, keys: &[String], parts: &[RowPart]) -> Option<usize> {
        let logs = self.logs.as_deref();
        let home = logs
            .and_then(|logs| logs.get(&format!("clip:table:{table}")))
            .and_then(|log| log.inside.get(stop));
        if let Some(home) = home {
            return keys.iter().position(|key| key == home);
        }
        let rest = stop.strip_prefix(table)?;
        if let Some(own) = rest.strip_prefix(":row:") {
            return keys.iter().position(|key| key == own);
        }
        rest.starts_with(':').then_some(())?;
        keys.iter().position(|key| {
            stop.contains(key.as_str())
                && RowPart::find(parts, &format!("{table}:row:{key}"), stop).is_some()
        })
    }

    fn plan_rows(
        &mut self,
        table: &'static str,
        keys: &Rc<[String]>,
        haystacks: &[String],
        cursor: Option<usize>,
        editing: Option<usize>,
        holds_cursor: bool,
    ) -> (Vec<Child>, Option<(usize, live_log::Inset)>) {
        let (Some(env), Some(logs)) = (&mut self.env, &mut self.logs) else {
            return ((0..keys.len()).map(Child::Row).collect(), None);
        };
        let mut keep = Vec::from_iter(editing);
        if keys.len() > 1 {
            let kept: Vec<_> = env.wanted.iter().chain(&env.search_origin).collect();
            let wanted = |key: &String| kept.iter().any(|id| names_row(id, key));
            keep.extend((0..keys.len()).filter(|row| wanted(&keys[*row])));
        }
        // The first layout can already need to reveal a noninitial row.
        let handle = env.table_scrolls.entry(table).or_default().clone();
        let state = logs.entry(format!("clip:table:{table}")).or_default();
        let (plan, held) = state.plan_table(
            keys.clone(),
            haystacks.iter().map(String::len).collect(),
            &View {
                handle: &handle,
                page: env.bounds_book.viewport().h,
                cursor,
                holds_cursor,
                from_top: state.asks_for_top || env.refiltered == Some(table) && cursor.is_none(),
                reading: self.reading_areas.get(table).map(Vec::as_slice),
                keep,
                keeps_place: state.tail.is_some(),
                at_end: state.shows_end,
            },
        );
        (plan.children, held)
    }

    fn render_table<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        options: TableOptions,
        tone: impl Fn(&T, TableRowState) -> Option<SableTone>,
        mut row_view: Option<RowView<'_, T, Msg>>,
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        let table_id = spec.id;
        // Two mounted copies would fight over one scroll position.
        if self
            .tables_below
            .is_some_and(|tables| tables.contains_key(table_id))
        {
            let error = FrameError::TableBelowModal(table_id.to_owned());
            let hint = error.to_string();
            self.frame_errors.push(error);
            return SableElement::text(hint);
        }
        self.requested_tables.push(table_id);
        let clip_id = format!("clip:table:{table_id}");
        if let Some(env) = &self.env {
            env.bounds_book
                .nest_clip(&clip_id, self.active_clip.as_deref());
        }

        let (filter_q, sort_state) = if let Some(env) = &self.env {
            (
                env.table_filters.get(table_id).cloned().unwrap_or_default(),
                env.table_sorts.get(table_id).cloned(),
            )
        } else {
            (String::new(), None)
        };

        let sort_arg = sort_state.as_ref().map(|s| (s.column.as_str(), s.dir));
        let view_indices = spec.view_indices(rows, &filter_q, sort_arg);
        let visible_rows: Rc<[T]> = view_indices.iter().map(|&i| rows[i].clone()).collect();
        let visible_keys: Rc<[String]> = visible_rows
            .iter()
            .map(|row| row.item_key().to_string())
            .collect();
        let haystacks: Vec<String> = visible_rows
            .iter()
            .map(ModalItem::search_haystack)
            .collect();

        self.table_row_order.insert(table_id, visible_keys.clone());
        if let Some(logs) = &mut self.logs {
            let state = logs.entry(clip_id.clone()).or_default();
            state.hides_position = options.hide_position;
        }
        self.go_to_end(table_id, &visible_keys);
        let (rows_for_yank, keys_for_yank) = (visible_rows.clone(), visible_keys.clone());
        self.table_yank_hooks.insert(
            table_id,
            Rc::new(move |keys: &[String]| {
                let wanted: HashSet<&String> = keys.iter().collect();
                let selected: Vec<&T> = rows_for_yank
                    .iter()
                    .zip(&*keys_for_yank)
                    .filter(|(_, key)| wanted.contains(key))
                    .map(|(row, _)| row)
                    .collect();
                (!selected.is_empty()).then(|| T::yank_selection(&selected))
            }),
        );

        let sortable: Rc<[_]> = spec
            .columns
            .iter()
            .filter(|column| column.sort_cmp.is_some())
            .map(|column| (column.key, column.title))
            .collect();
        struct HeaderCell {
            tid: Option<String>,
            label: String,
            width_px: Option<f32>,
            col_key: Option<&'static str>,
        }
        // Register sortable column headers (aligned 1-to-1 with data columns below!)
        let mut header_cells: Vec<HeaderCell> = Vec::with_capacity(spec.columns.len());
        for col in spec.columns.iter().filter(|_| !options.list) {
            let ind = sort_state
                .as_ref()
                .filter(|s| s.column == col.key)
                .map(|s| format!(" {}", s.dir.indicator()))
                .unwrap_or_default();
            let lbl = format!("{}{ind}", col.title);
            if col.sort_cmp.is_some() {
                let col_tid = format!("{table_id}:col:{}", col.key);
                let hay = format!("sort {}", col.title).to_lowercase();
                let mut ctrl = self.blank_control(
                    ControlId::new(col_tid.clone()),
                    lbl.clone(),
                    hay,
                    YankSpec::payload(YankPayload::inline(col.title)),
                    TargetKind::ColumnHeader {
                        column: col.key.to_owned(),
                    },
                    None,
                );
                ctrl.table_id = Some(table_id);
                ctrl.table_col_key = Some(col.key);
                ctrl.sortable = Some(sortable.clone());
                let emitted = self.emit_control(ctrl).is_some();
                header_cells.push(HeaderCell {
                    tid: emitted.then_some(col_tid),
                    label: lbl,
                    width_px: col.width_px,
                    col_key: Some(col.key),
                });
            } else {
                header_cells.push(HeaderCell {
                    tid: None,
                    label: lbl,
                    width_px: col.width_px,
                    col_key: None,
                });
            }
        }

        let cells: &[TableColumn<T, Msg>] = if row_view.is_some() {
            &[]
        } else {
            &spec.columns
        };
        let editors: Rc<[_]> = cells
            .iter()
            .filter_map(|c| c.inline_edit.as_ref().map(|e| (c.key, e.read, e.on_commit)))
            .collect();
        let parts: Rc<[RowPart]> = options
            .checkboxes
            .then_some(RowPart::Check)
            .into_iter()
            .chain([RowPart::Whole])
            .chain(cells.iter().map(|column| RowPart::Cell(column.key)))
            .collect();
        let editing_row = self
            .env
            .as_ref()
            .and_then(|env| env.editing_cell.as_ref())
            .filter(|(table, _)| *table == table_id)
            .and_then(|(_, row)| visible_keys.iter().position(|key| key == row));
        let focused_row = self
            .env
            .as_ref()
            .and_then(|env| self.row_of(&env.focused_id, table_id, &visible_keys, &parts));
        let (children, held) = self.plan_rows(
            table_id,
            &visible_keys,
            &haystacks,
            focused_row.or_else(|| {
                let stop = self.parked_focus.or(self.next_focus)?;
                self.row_of(stop, table_id, &visible_keys, &parts)
            }),
            editing_row,
            row_view.is_some(),
        );

        // Register ALL filter-visible rows logically (preserving off-screen /, n/N, V, G!)
        let on_act_rc: Rc<dyn Fn(&T) -> Msg> = Rc::new(on_row_activate);
        let mut drawn = children.iter().filter_map(Child::row).peekable();
        let mut views = Vec::new();
        let mut owners = HashMap::new();
        let row_clip: Rc<str> = clip_id.as_str().into();
        let registers_all = self.env.as_ref().is_some_and(|env| env.registers_all);
        self.controls.reserve(visible_rows.len());
        self.seen_ids.reserve(visible_rows.len());
        for (idx, (row, hay)) in visible_rows.iter().zip(haystacks).enumerate() {
            let key = visible_keys[idx].clone();
            let row_id = ControlId::new([table_id, ":row:", &key].concat());
            let cell_yanks: Vec<String> = cells.iter().map(|c| (c.cell_yank)(row)).collect();
            let cell_edits = (!editors.is_empty()).then(|| {
                let (editors, row) = (editors.clone(), row.clone());
                Rc::new(move |column: &str| {
                    let &(_, read, on_commit) = editors.iter().find(|(key, ..)| *key == column)?;
                    let edited = row.clone();
                    let commit: Rc<dyn Fn(String) -> Msg> =
                        Rc::new(move |next| on_commit(&edited, next));
                    Some((read(&row), commit))
                }) as CellEdits<Msg>
            });
            let is_drawn = drawn.next_if_eq(&idx).is_some();
            // The table's hook can copy a row that is not drawn.
            let yank = if is_drawn || row_view.is_none() {
                YankSpec::payload(row.yank_item())
            } else {
                YankSpec::navigation_only()
            };
            let mut ctrl = self.blank_control(
                row_id.clone(),
                key.clone(),
                hay,
                yank,
                TargetKind::CollectionRow { index: idx },
                Some((on_act_rc)(row)),
            );
            ctrl.scroll_clip = Some(row_clip.clone());
            ctrl.table_id = Some(table_id);
            ctrl.table_row_key = Some(key.clone());
            ctrl.sortable = Some(sortable.clone());
            ctrl.table_cell_yanks = cell_yanks;
            ctrl.cell_edits = cell_edits;
            ctrl.opens_on_double_click = options.open_on_double_click;
            ctrl.parts = Some(parts.clone());
            ctrl.drawn = is_drawn;
            ctrl.is_document_row = row_view.is_some();
            let _ = self.emit_control(ctrl);
            if (is_drawn || registers_all)
                && let Some(row_view) = &mut row_view
            {
                let clip = self.active_clip.replace(clip_id.clone());
                let first = self.controls.len();
                let view = row_view(row, self);
                self.active_clip = clip;
                let home = RowHome {
                    table: table_id,
                    row: row_id.as_str().into(),
                };
                let mut inside = Vec::new();
                for control in &mut self.controls[first..] {
                    control.inside.get_or_insert_with(|| home.clone());
                    owners.insert(control.id.to_string(), key.clone());
                    inside.push(control.id.to_string());
                }
                if is_drawn {
                    views.push((view, Rc::<[String]>::from(inside)));
                }
            }
        }
        let mut views = views.into_iter();
        let Some(env) = &mut self.env else {
            return SableElement::text(format!("Table {table_id} ({} rows)", visible_rows.len()));
        };
        let scroll_handle = env.table_scrolls.entry(table_id).or_default().clone();
        let (heights, window_state) = match self.logs.as_deref_mut() {
            Some(logs) => {
                let state = logs.entry(clip_id.clone()).or_default();
                state.inside = owners;
                (state.headings.clone(), state.window.clone())
            }
            None => Default::default(),
        };

        let partial = window_state.borrow().is_partial();
        let colors = env.app_cx.theme().colors.clone();
        let persisted_set: HashSet<String> = env
            .table_selections
            .get(table_id)
            .map(|s| s.visible_marked(&visible_keys))
            .unwrap_or_default()
            .into_iter()
            .collect();
        let sel_count = persisted_set.len();
        let hidden = env
            .table_selections
            .get(table_id)
            .map_or(0, |s| s.len().saturating_sub(sel_count));
        // Local keys can occur in several independent tables on one screen.
        let active_table = env
            .focused_id
            .strip_prefix(table_id)
            .is_some_and(|s| s.starts_with(":row:"));
        let vis_count = visible_keys
            .iter()
            .filter(|key| active_table && env.visual_ids.contains(*key))
            .count();

        let range_unmarks = vis_count > 0
            && visible_keys
                .iter()
                .filter(|key| env.visual_ids.contains(*key))
                .all(|key| persisted_set.contains(key));

        // Match the row's inset, focus ring and range marker on the left,
        // and its inset, focus ring and scrollbar on the right. A spacer
        // child here would introduce another gap after the last column.
        let (inset, gap, gutter, vertical) = if options.compact {
            (4., 4., 14., 3.)
        } else {
            (10., 10., 20., 6.)
        };
        let vertical = if options.list && spec.tight_rows {
            0.
        } else {
            vertical
        };
        let gutter = if options.checkboxes { 22. } else { gutter };
        // The inset of a list also holds the mark of a row.
        let inset = if options.list { 10. } else { inset };
        let mut header_row = div()
            .w_full()
            .pl(px(inset + 3.))
            .pr(px(inset + 7.))
            .py(px(vertical))
            .flex_shrink_0()
            .rounded_t(px(5.0))
            .bg(colors.bg_sunken)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(gap))
            .child(
                div()
                    .w(px(gutter))
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(colors.fg_muted)
                    .child(""),
            );

        for HeaderCell {
            tid: col_tid_opt,
            label: lbl,
            width_px: width_opt,
            col_key: col_key_opt,
        } in header_cells
        {
            let base = if let (Some(tid), Some(ck)) = (col_tid_opt, col_key_opt) {
                let cyc = env.cycle_sort.clone();
                let focused = env.focused_id == tid;
                let btn = div()
                    .id(SharedString::from(format!("sable-hdr-{tid}")))
                    .w_full()
                    .px(px(3.))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if focused {
                        colors.accent
                    } else {
                        colors.fg_muted
                    })
                    .whitespace_nowrap()
                    .on_click(move |_, _, cx| cyc(table_id, ck, cx))
                    .child(lbl);
                probe_target(&env.bounds_book, tid, focused, false, env.app_cx, btn)
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .px(px(4.))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.fg_muted)
                    .whitespace_nowrap()
                    .child(lbl)
                    .into_any_element()
            };
            let cell = match width_opt {
                Some(w) => div().w(px(w)).min_w_0(),
                None => div().flex_1().min_w(px(MIN_COLUMN_PX)),
            };
            // Match the padding and the reserved border of a data cell.
            header_row = header_row.child(cell.overflow_hidden().child(base));
        }

        // 2. Build data rows with full-row focus ring, distinct UiVisual band & pixel-aligned columns
        let mut row_elements = Vec::with_capacity(children.len());
        let groups: Vec<String> = spec
            .group
            .map(|name| visible_rows.iter().map(name).collect())
            .unwrap_or_default();
        let mut group_sizes: HashMap<&str, usize> = HashMap::new();
        for (name, row) in groups.iter().zip(&*visible_rows) {
            *group_sizes.entry(name).or_default() += usize::from((spec.counts)(row));
        }

        let mut first_vis_idx: Option<usize> = None;
        let mut last_vis_idx: Option<usize> = None;
        let drawn: Vec<usize> = children.iter().filter_map(Child::row).collect();

        let mut hold = None;
        for child in &children {
            let row_idx = match *child {
                Child::Row(index) => index,
                Child::Gap(height) => {
                    row_elements.push(div().w_full().flex_shrink_0().h(px(height)));
                    continue;
                }
            };
            let item = &visible_rows[row_idx];
            let key = visible_keys[row_idx].clone();
            let row_tid = format!("{table_id}:row:{key}");
            let is_focused = focused_row == Some(row_idx);
            let (view, inside) = views.next().unzip();
            if env.bounds_book.is_visible(&row_tid) {
                if first_vis_idx.is_none() {
                    first_vis_idx = Some(row_idx);
                }
                last_vis_idx = Some(row_idx);
            }
            let is_visual = active_table && env.visual_ids.contains(&key);
            let is_marked = persisted_set.contains(&key);
            let is_hit = env
                .search_match
                .accepts(&item.search_haystack(), &env.search_query);

            let block = view.as_ref();
            let block = block.and_then(|_| spec.block_edges(&visible_rows, row_idx));
            let (goes_up, goes_down) = block.unwrap_or_default();
            let set_f = env.set_focus.clone();
            let activate = env.activate_shell_button.clone();
            let click_tid = row_tid.clone();
            let (book, inside) = (env.bounds_book.clone(), inside.unwrap_or_default());
            // An editor is one line. Keep a taller row from collapsing under it.
            let height = (editing_row == Some(row_idx))
                .then(|| env.bounds_book.get(&row_tid))
                .flatten()
                .map_or(0., |row| row.h);
            let mut row_div = div()
                .id(SharedString::from(format!("sable-r-{table_id}-{key}")))
                .w_full()
                .min_h(px(height))
                .px(px(inset))
                .pt(px(if goes_up { 0. } else { vertical }))
                .pb(px(if goes_down { 0. } else { vertical }))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(gap))
                .on_click(move |event, _, cx| {
                    let at = event.position();
                    let (x, y) = (logical(at.x), logical(at.y));
                    if inside.iter().any(|id| book.covers(id, x, y)) {
                        return;
                    }
                    if options.open_on_double_click && event.click_count() == 2 {
                        activate(click_tid.clone(), cx);
                    } else {
                        set_f(click_tid.clone(), cx);
                    }
                });

            // Keep the gutter, columns and scroll anchor fixed as a range crosses
            // existing marks. Checks survive cancellation. A plus is tentative.
            let (fill, marker) = if is_visual {
                (colors.accent.alpha(0.22), colors.accent)
            } else if is_marked {
                (colors.accent.alpha(0.14), gpui::transparent_black())
            } else if is_focused {
                (colors.surface, gpui::transparent_black())
            } else if row_idx % 2 == 1 && !options.list {
                (colors.surface.alpha(0.35), gpui::transparent_black())
            } else {
                (gpui::transparent_black(), gpui::transparent_black())
            };
            let highlight = tone(
                item,
                TableRowState {
                    marked: is_marked,
                    in_range: is_visual,
                    focused: is_focused,
                },
            );
            let fill = highlight.map_or(fill, |tone| colors.tone(tone).alpha(0.22));
            let hover = if is_visual || is_marked || highlight.is_some() {
                fill.opacity(0.70)
            } else {
                colors.fg_strong.alpha(0.06)
            };
            let mark = if is_visual && range_unmarks {
                "−"
            } else if is_marked {
                "✓"
            } else if is_visual {
                "+"
            } else {
                ""
            };
            let gutter_cell = div()
                .w(px(gutter))
                .flex_shrink_0()
                .text_size(px(14.))
                .line_height(px(18.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.fg_strong);
            let mark_control = if options.checkboxes {
                let toggle = env.toggle_row_mark.clone();
                let id = row_tid.clone();
                gutter_cell
                    .id(SharedString::from(format!("sable-check-{row_tid}")))
                    .h(px(20.))
                    .flex()
                    .justify_center()
                    .items_center()
                    .on_click(move |event, _, cx| {
                        cx.stop_propagation();
                        if event.click_count() <= 1 {
                            toggle(id.clone(), cx);
                        }
                    })
                    .child({
                        let id = RowPart::Check.id_in(&row_tid);
                        let focused = is_focused && env.part == RowPart::Check;
                        let check = div()
                            .w(px(16.))
                            .h(px(16.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if is_marked {
                                colors.accent
                            } else {
                                colors.bg_deep
                            })
                            .text_color(if is_marked {
                                colors.fg_on_accent
                            } else {
                                colors.fg_strong
                            })
                            .hover(|el| {
                                el.bg(colors.accent.alpha(0.52))
                                    .text_color(colors.fg_strong)
                            })
                            .child(mark);
                        probe_clipped_target(
                            &env.bounds_book,
                            id,
                            clip_id.clone(),
                            focused,
                            false,
                            env.app_cx,
                            check,
                        )
                        .p(px(1.))
                    })
                    .into_any_element()
            } else if options.list {
                // The mark stands in the inset, so the text starts at the
                // edge and stays there when a row is marked.
                row_div = row_div.relative();
                gutter_cell
                    .absolute()
                    .left_0()
                    .w(px(inset + 2.))
                    .text_size(px(11.))
                    .text_center()
                    .child(mark)
                    .into_any_element()
            } else {
                gutter_cell.child(mark).into_any_element()
            };
            row_div = row_div
                .bg(fill)
                .hover(move |style| style.bg(hover))
                .border_l(px(2.))
                .border_color(marker)
                .child(mark_control);

            if let Some(view) = view {
                row_div = row_div.items_start();
                let cell = div().w_full().border(px(1.)).px(px(3.)).child(view.0);
                let cell = cell.border_color(gpui::transparent_black());
                let mut place = div().relative().flex_1().min_w_0();
                if block.is_some() {
                    // The surface also fills the room of the focus ring, or a
                    // seam shows between two rows. The row's own color lies
                    // over it, or a range would color only a block's edges.
                    let hit = colors.warning.alpha(if is_hit { 0.10 } else { 0. });
                    let edge = |goes_on: bool| px(if goes_on { 0. } else { 6. });
                    let reach = |goes_on: bool| px(if goes_on { -1. } else { 0. });
                    let layer = |color| {
                        div()
                            .absolute()
                            .left(px(spec.block_gutter))
                            .right_0()
                            .top(reach(goes_up))
                            .bottom(reach(goes_down))
                            .rounded_t(edge(goes_up))
                            .rounded_b(edge(goes_down))
                            .bg(color)
                    };
                    place = place.children([colors.bg_sunken, hit, fill].map(layer));
                }
                let cell = div().relative().w_full().overflow_hidden().child(cell);
                row_div = row_div.child(place.child(cell));
            }
            for (col_idx, col) in cells.iter().enumerate() {
                let part = RowPart::Cell(col.key);
                let has_inline_edit = env.part == part && col.inline_edit.is_some();
                let cell_inner = if has_inline_edit && editing_row == Some(row_idx) {
                    // The editor draws its own ring.
                    probe_clipped_target(
                        &env.bounds_book,
                        part.id_in(&row_tid),
                        clip_id.clone(),
                        false,
                        false,
                        env.app_cx,
                        VimInput::new("sable-inline-cell-vim", env.cell_editor.clone())
                            .ui_focused(true)
                            .ime_focus(env.focus_handle.clone()),
                    )
                    .w_full()
                    .into_any_element()
                } else {
                    let base_el = match col.cell_render {
                        Some(rf) => (rf)(item).into_any(),
                        None => selection::passive(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(12.0))
                                .text_color(if col_idx == 0 {
                                    colors.fg_strong
                                } else {
                                    colors.fg
                                }),
                            (col.cell_yank)(item),
                        )
                        .into_any_element(),
                    };
                    let cell = if is_focused && env.part == part {
                        probe_clipped_target(
                            &env.bounds_book,
                            part.id_in(&row_tid),
                            clip_id.clone(),
                            true,
                            false,
                            env.app_cx,
                            base_el,
                        )
                    } else {
                        div()
                            .border(px(1.))
                            .border_color(gpui::transparent_black())
                            .child(base_el)
                    };
                    cell.w_full().px(px(3.)).into_any_element()
                };
                let cell_wrap = match col.width_px {
                    Some(w) => div().w(px(w)).min_w_0(),
                    None => div().flex_1().min_w(px(MIN_COLUMN_PX)),
                };
                row_div = row_div.child(cell_wrap.overflow_hidden().child(cell_inner));
            }

            // Measure the actual row. A pane can be wider than the table,
            // especially when the table is centered or shares a column.
            let has_ring = env.focused_id == row_tid && env.part == RowPart::Whole;
            let mut probed_row = probe_clipped_target(
                &env.bounds_book,
                row_tid,
                clip_id.clone(),
                has_ring,
                is_hit,
                env.app_cx,
                row_div,
            )
            .w_full()
            .into_any_element();
            if let Some((_, inset)) = held.filter(|(index, _)| *index == row_idx) {
                hold = Some(live_log::Anchor::on(&mut probed_row, inset));
            }
            if partial {
                let text = &env.bounds_book.text;
                let row = text.track_row(div().w_full().relative(), &key);
                probed_row = row.child(probed_row).into_any_element();
            }
            // A heading shares the child of its first row. The scroll handle
            // finds a row by its number among the children.
            let child = div().w_full().flex_shrink_0();
            let heading = groups
                .get(row_idx)
                .filter(|name| !name.is_empty())
                .filter(|name| row_idx == 0 || groups[row_idx - 1] != **name)
                .map(|name| {
                    group_heading(name, group_sizes[name.as_str()], &colors)
                        .px(px(inset + 7.))
                        .pt(px(if row_idx == 0 { vertical } else { 14. }))
                        .pb(px(vertical))
                });
            let Some(heading) = heading else {
                row_elements.push(child.child(probed_row));
                continue;
            };
            let heights = heights.clone();
            let heading = if partial {
                let text = &env.bounds_book.text;
                (text.track_row(div().w_full().relative(), &key)).child(heading)
            } else {
                heading
            };
            row_elements.push(
                child
                    .on_children_prepainted(move |parts, _, _| {
                        if let [heading, row] = parts[..] {
                            let height = row.top() - heading.top();
                            heights.borrow_mut().insert(key.clone(), height);
                        }
                    })
                    .child(heading)
                    .child(probed_row),
            );
        }

        // 3. Scroll viewport + proportional vertical scrollbar thumb
        // Direct children let GPUI reveal the focused key during layout,
        // before painting any frames with its new row number.
        let scroll_div = div()
            .id(SharedString::from(format!("{table_id}-scroll")))
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&scroll_handle)
            .children(row_elements);

        let total = visible_rows.len();
        let (first_v, last_v) = match (first_vis_idx, last_vis_idx) {
            (Some(a), Some(b)) => (a, b),
            _ => (0, total.saturating_sub(1)),
        };
        let above = first_v;
        let below = total.saturating_sub(last_v + 1);
        let max_off = logical(scroll_handle.max_offset().y).abs();
        let scrollable = max_off > 1.0 || above > 0 || below > 0;
        let scrollbar = if scrollable {
            ScrollBar::vertical(table_id, scroll_handle.clone()).into_any_element()
        } else {
            div().w(px(6.0)).h_full().flex_shrink_0().into_any_element()
        };

        let (book, settling) = (env.bounds_book.clone(), scroll_handle.clone());
        let viewport_row = selection::scope(
            div(),
            &book,
            self.active_pane,
            Some((table_id, scroll_handle.clone())),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .flex()
        .flex_row()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .relative()
                .children(hold.map(|hold| hold.probe(scroll_handle.clone())))
                .child(probe_scroll(
                    &env.bounds_book,
                    &clip_id,
                    &scroll_handle,
                    scroll_div,
                )),
        )
        .child(scrollbar);

        // The footer always occupies one line. A banner appearing above the rows
        // would move the item being marked and reduce the visible range.
        let mut left = Vec::new();
        if vis_count > 0 {
            left.push(format!("Range {vis_count}"));
            if sel_count > 0 {
                left.push(format!("{sel_count} marked"));
            }
            if hidden > 0 {
                left.push(format!("{hidden} hidden"));
            }
        } else if hidden > 0 {
            left.push(format!("{sel_count} marked here · {hidden} hidden"));
        } else {
            if sel_count > 0 {
                left.push(format!("{sel_count} selected"));
            }
            left.push(row_position(focused_row, total));
        }
        let right = if total == 0 {
            if filter_q.is_empty() {
                String::new()
            } else if env.empty_filter_escape != Some(table_id) {
                "No matches · :filter clear".into()
            } else if hidden > 0 {
                "Esc clear filter".into()
            } else {
                "No matches · Esc clear filter".into()
            }
        } else if vis_count > 0 {
            let verb = if range_unmarks { "unmark" } else { "mark" };
            format!("Enter {verb} · Esc cancel")
        } else if focused_row.is_none() || !env.mode.is_quiescent() {
            if above + below > 0 {
                format!("↑ {above} above   ↓ {below} below")
            } else {
                String::new()
            }
        } else if env.part.column().is_some() {
            "yy copy cell · Esc back".into()
        } else if hidden > 0 {
            if sel_count > 0 {
                format!("yy copy {sel_count} · X clear all")
            } else {
                "yy copy row".into()
            }
        } else if sel_count > 0 {
            "yy copy · X clear".into()
        } else if above + below > 0 {
            format!("↑ {above} above   ↓ {below} below")
        } else if env.part == RowPart::Check {
            if options.open_on_double_click {
                "Enter mark · o open · v range".into()
            } else {
                "Enter mark · v range".into()
            }
        } else if options.open_on_double_click {
            "Enter open · x mark · v range".into()
        } else {
            "x mark · v range".into()
        };
        let scroll_footer = div()
            .w_full()
            .px(px(inset))
            .h(px(26.))
            .flex_shrink_0()
            .rounded_b(px(5.))
            .bg(if options.list {
                gpui::transparent_black()
            } else {
                colors.bg_sunken
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(px(gap))
            .text_size(px(12.))
            .text_color(colors.fg_alt)
            .child(
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(left.join(" · ")),
            )
            .child(div().min_w_0().truncate().child(right));
        let body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .children((!options.list).then_some(header_row))
            .child(viewport_row)
            .on_children_prepainted(move |_, window, cx| {
                // The footer was built from the previous frame. Sorting and
                // wheel input can move both edges without changing row count.
                let visible = |row: &&usize| {
                    let key = &visible_keys[**row];
                    book.is_visible(&format!("{table_id}:row:{key}"))
                };
                let unsettled = window_state.borrow_mut().settle(&settling);
                if unsettled
                    || first_vis_idx.as_ref() != drawn.iter().find(visible)
                    || last_vis_idx.as_ref() != drawn.iter().rfind(visible)
                {
                    window.defer(cx, |window, _| window.refresh());
                }
            })
            .children((!options.hide_position).then_some(scroll_footer));

        SableElement::from_any(body.into_any_element())
    }

    pub fn controls(&self) -> &[RegisteredControl<Msg>] {
        self.controls
    }

    pub fn frame_errors(&self) -> &[FrameError] {
        self.frame_errors
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct OverlayId(pub String);

impl OverlayId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Unified internal overlay message type so Command Palette and app overlays share ONE `LayerStack`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellOrAppMsg<Msg> {
    ShellCommand(String),
    Expired(String),
    App(Msg),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerEntry<Msg> {
    pub key: String,
    pub label: String,
    pub meta: Option<String>,
    pub keys_hint: Option<String>,
    pub search_haystack: String,
    pub yank: YankPayload,
    pub on_pick: Msg,
}

impl<Msg> PickerEntry<Msg> {
    pub fn map_msg<U>(self, mut f: impl FnMut(Msg) -> U) -> PickerEntry<U> {
        PickerEntry {
            key: self.key,
            label: self.label,
            meta: self.meta,
            keys_hint: self.keys_hint,
            search_haystack: self.search_haystack,
            yank: self.yank,
            on_pick: f(self.on_pick),
        }
    }
}

/// Type-erased fuzzy picker backing BOTH Command Palette and Searchable Comboboxes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerSpec<Msg> {
    pub title: String,
    pub placeholder: String,
    pub active_key: Option<String>,
    pub entries: Vec<PickerEntry<Msg>>,
    pub on_dismiss: Msg,
}

impl<Msg> PickerSpec<Msg> {
    pub fn from_items<T: ModalItem>(
        title: impl Into<String>,
        placeholder: impl Into<String>,
        items: &[T],
        on_pick: impl Fn(&T) -> Msg,
        on_dismiss: Msg,
    ) -> Self {
        let entries = items
            .iter()
            .map(|item| PickerEntry {
                key: item.item_key().to_string(),
                label: item.yank_item().status_summary(),
                meta: None,
                keys_hint: None,
                search_haystack: item.search_haystack(),
                yank: item.yank_item(),
                on_pick: on_pick(item),
            })
            .collect();
        Self {
            title: title.into(),
            placeholder: placeholder.into(),
            active_key: None,
            entries,
            on_dismiss,
        }
    }

    pub fn with_active_key(mut self, key: impl Into<String>) -> Self {
        self.active_key = Some(key.into());
        self
    }

    pub fn filter(&self, query: &str) -> Vec<(&PickerEntry<Msg>, Vec<usize>)> {
        self.filter_with_alias(query, |_, _| None)
    }

    pub(crate) fn filter_with_alias(
        &self,
        query: &str,
        alias: impl Fn(&PickerEntry<Msg>, &str) -> Option<Vec<usize>>,
    ) -> Vec<(&PickerEntry<Msg>, Vec<usize>)> {
        let q = query.trim();
        if q.is_empty() {
            return self.entries.iter().map(|e| (e, Vec::new())).collect();
        }
        let mut found: Vec<_> = self
            .entries
            .iter()
            .filter_map(|e| {
                let hit = sable_match(&e.search_haystack, q).or_else(|| alias(e, q))?;
                Some((e, hit))
            })
            .collect();
        // A literal command such as Share should beat a subsequence of
        // Search active pane. Keep declaration order within each group.
        let needle = q.to_lowercase();
        found.sort_by_key(|(entry, _)| {
            let label = entry.label.to_lowercase();
            if label == needle {
                0
            } else if label.starts_with(&needle) {
                1
            } else if label.contains(&needle) {
                2
            } else {
                3
            }
        });
        found
    }

    pub fn map_msg<U>(self, mut f: impl FnMut(Msg) -> U) -> PickerSpec<U> {
        PickerSpec {
            title: self.title,
            placeholder: self.placeholder,
            active_key: self.active_key,
            entries: self
                .entries
                .into_iter()
                .map(|e| e.map_msg(&mut f))
                .collect(),
            on_dismiss: f(self.on_dismiss),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmOption<Msg> {
    Toggle {
        id: String,
        label: String,
        checked: bool,
        on_toggle: Msg,
    },
    /// Each choice is a label and its message. `selected` repeats one of the
    /// labels, or is empty before anything is chosen.
    Choice {
        id: String,
        label: String,
        selected: String,
        choices: Vec<(String, Msg)>,
    },
}

impl<Msg> ConfirmOption<Msg> {
    pub(crate) fn target_ids(&self) -> Vec<String> {
        match self {
            Self::Toggle { id, .. } => vec![id.clone()],
            Self::Choice { id, choices, .. } => choices
                .iter()
                .filter(|(label, _)| !label.trim().is_empty())
                .map(|(label, _)| format!("{id}:{label}"))
                .collect(),
        }
    }

    pub fn map_msg<U>(self, mut f: impl FnMut(Msg) -> U) -> ConfirmOption<U> {
        match self {
            Self::Toggle {
                id,
                label,
                checked,
                on_toggle,
            } => ConfirmOption::Toggle {
                id,
                label,
                checked,
                on_toggle: f(on_toggle),
            },
            Self::Choice {
                id,
                label,
                selected,
                choices,
            } => ConfirmOption::Choice {
                id,
                label,
                selected,
                choices: choices.into_iter().map(|(c, m)| (c, f(m))).collect(),
            },
        }
    }
}

/// Sealed confirm dialog: separates non-destructive Toggle/Choice options (`Space` or `RET`)
/// from `confirm_msg` (`RET`-only) and carries required `on_dismiss` (exactly-once terminal Msg).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmSpec<Msg> {
    pub title: String,
    pub summary: String,
    pub options: Vec<ConfirmOption<Msg>>,
    pub confirm_label: String,
    pub confirm_msg: Msg,
    pub cancel_label: String,
    pub on_dismiss: Msg,
}

impl<Msg> ConfirmSpec<Msg> {
    pub fn new(
        title: impl Into<String>,
        summary: impl Into<String>,
        confirm_label: impl Into<String>,
        confirm_msg: Msg,
        on_dismiss: Msg,
    ) -> Self {
        Self {
            title: title.into(),
            summary: summary.into(),
            options: Vec::new(),
            confirm_label: confirm_label.into(),
            confirm_msg,
            cancel_label: "Cancel (Esc)".into(),
            on_dismiss,
        }
    }

    /// Add a switch or choice above the buttons. After each change call
    /// [ShellCtx::replace_overlay] with the same ID and the spec for the new
    /// value. The dialog otherwise keeps showing and sending the old one.
    pub fn with_option(mut self, opt: ConfirmOption<Msg>) -> Self {
        self.options.push(opt);
        self
    }

    pub fn map_msg<U>(self, mut f: impl FnMut(Msg) -> U) -> ConfirmSpec<U> {
        ConfirmSpec {
            title: self.title,
            summary: self.summary,
            options: self
                .options
                .into_iter()
                .map(|o| o.map_msg(&mut f))
                .collect(),
            confirm_label: self.confirm_label,
            confirm_msg: f(self.confirm_msg),
            cancel_label: self.cancel_label,
            on_dismiss: f(self.on_dismiss),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawerField {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawerSpec<Msg> {
    pub title: String,
    pub active_tab: String,
    pub tabs: Vec<(String, String, Msg)>,
    pub fields: Vec<DrawerField>,
    pub body_text: Option<String>,
    pub primary_action: Option<(String, Msg)>,
    pub yank_payload: YankPayload,
    pub on_dismiss: Msg,
}

impl<Msg> DrawerSpec<Msg> {
    pub fn map_msg<U>(self, mut f: impl FnMut(Msg) -> U) -> DrawerSpec<U> {
        DrawerSpec {
            title: self.title,
            active_tab: self.active_tab,
            tabs: self
                .tabs
                .into_iter()
                .map(|(id, lbl, m)| (id, lbl, f(m)))
                .collect(),
            fields: self.fields,
            body_text: self.body_text,
            primary_action: self.primary_action.map(|(lbl, m)| (lbl, f(m))),
            yank_payload: self.yank_payload,
            on_dismiss: f(self.on_dismiss),
        }
    }
}

/// Application-authored modal rendered inside a `UiFrame` scoped to `PaneId::Overlay`
/// with full `LayerStack` isolation, `f` hints, focus restoration, and bounds checks.
pub type ModalBodyBuilder<Msg> = Rc<dyn Fn(&mut UiFrame<'_, Msg>) -> SableElement>;

#[derive(Clone)]
pub struct CustomModalSpec<Msg: Clone + 'static> {
    pub title: String,
    pub subtitle: Option<String>,
    pub width_px: f32,
    pub scroll_height_px: f32,
    pub(crate) fits_content: bool,
    pub on_dismiss: Msg,
    pub render_body: ModalBodyBuilder<Msg>,
}

impl<Msg: Clone + 'static> CustomModalSpec<Msg> {
    /// Render against the current app every frame. Pass a method such as
    /// `Self::filters` with signature `fn(&self, ui: &mut UiFrame<Msg>) -> SableElement`.
    /// Store staged choices in the app. A toggle or worker reply can then
    /// refresh the preview without replacing the overlay or moving focus.
    /// Use [ShellCtx::open_modal] to name the first control.
    pub fn live<A: ModalApp<Msg = Msg>>(
        title: impl Into<String>,
        on_dismiss: Msg,
        body: impl Fn(&A, &mut UiFrame<'_, Msg>) -> SableElement + 'static,
    ) -> Self {
        Self::new(title, on_dismiss, move |ui| {
            let Some(app) = ui.modal_app.and_then(|app| app.downcast_ref::<A>()) else {
                let error = FrameError::ModalAppMismatch {
                    expected: std::any::type_name::<A>(),
                };
                let hint = error.to_string();
                ui.frame_errors.push(error);
                return SableElement::text(hint);
            };
            body(app, ui)
        })
    }

    /// Build a dialog with a fixed body builder. Captured values are a
    /// snapshot. For a body that reads the current model use [Self::live].
    pub fn new(
        title: impl Into<String>,
        on_dismiss: Msg,
        render_body: impl Fn(&mut UiFrame<'_, Msg>) -> SableElement + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            width_px: 560.0,
            scroll_height_px: 264.0,
            fits_content: false,
            on_dismiss,
            render_body: Rc::new(render_body),
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn width_px(mut self, width_px: f32) -> Self {
        self.width_px = width_px.clamp(360.0, 960.0);
        self
    }

    /// Make the body as tall as its content, up to a dialog of 85% of the
    /// window. Put what can grow in a [UiFrame::fitted_scroll_area] inside a
    /// [SableElement::fill_stack]. It scrolls from there on, and what follows
    /// it stays in view. Replaces [Self::scroll_height_px].
    pub fn fits_content(mut self) -> Self {
        self.fits_content = true;
        self
    }

    /// Height of a body that contains a scroll area, from 120 to 520 and 264 by
    /// default. A short window reduces it. Other bodies take the height of their content.
    pub fn scroll_height_px(mut self, height: f32) -> Self {
        self.scroll_height_px = height.clamp(120.0, 520.0);
        self
    }
}

impl<Msg: Clone + fmt::Debug + 'static> fmt::Debug for CustomModalSpec<Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomModalSpec")
            .field("title", &self.title)
            .field("width_px", &self.width_px)
            .finish()
    }
}

/// Sealed overlay algebra owned exclusively by `ModalShell`'s unified `LayerStack`.
#[derive(Clone, Debug)]
pub enum OverlaySpec<Msg: Clone + 'static> {
    Confirm(ConfirmSpec<Msg>),
    Drawer(DrawerSpec<Msg>),
    Picker(PickerSpec<Msg>),
    CustomModal(CustomModalSpec<Msg>),
    Help { active_tab: String },
}

#[derive(Clone, PartialEq, Eq)]
pub enum KeymapError {
    ReservedUniversalKey(char),
    DuplicateLocalKey(char),
    /// `keys` equals, starts or continues one of Sable's own.
    ReservedLeaderKeys {
        keys: String,
        sable: String,
        label: String,
    },
    DuplicateLeaderKeys {
        keys: String,
        bound: String,
        label: String,
    },
    UntypableLeaderKeys(String),
}

// `unwrap` prints this form, so it has to say what to change.
impl fmt::Debug for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::ReservedUniversalKey(ch) = self
            && let Some(owner) = SharedAction::reserving(*ch)
        {
            return write!(
                f,
                "[KEYMAP-RESERVED] key `,{ch}` belongs to `{}` on every screen — call bind_shared(SharedAction::{owner:?}, msg) for that action, or pick another key",
                owner.label()
            );
        }
        match self {
            Self::ReservedUniversalKey(ch) => write!(
                f,
                "[KEYMAP-RESERVED] key `{ch}` is reserved inside the `,` prefix — bind a non-reserved domain key"
            ),
            Self::DuplicateLocalKey(ch) => write!(
                f,
                "[KEYMAP-DUP] localleader key `, {ch}` is already bound on this screen — pick a distinct key"
            ),
            Self::ReservedLeaderKeys { keys, sable, label } => write!(
                f,
                "[KEYMAP-RESERVED] `SPC {keys}` clashes with Sable's `SPC {sable}` ({label}) — pick other keys"
            ),
            Self::DuplicateLeaderKeys { keys, bound, label } => write!(
                f,
                "[KEYMAP-DUP] `SPC {keys}` clashes with your `SPC {bound}` ({label}) — pick other keys"
            ),
            Self::UntypableLeaderKeys(keys) => write!(
                f,
                "[KEYMAP-KEYS] {keys:?} is not a key sequence — write single keys with spaces between them, such as \"w o\""
            ),
        }
    }
}

/// Keys reserved inside the `,` localleader prefix:
/// `?` opens localleader help, `' '`/`:`/`/` pivot to universal leader/ex/search.
const RESERVED_LOCALLEADER_KEYS: &[char] = &[' ', ':', '/', '?'];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalBinding<Msg> {
    pub key: char,
    pub label: String,
    pub msg: Msg,
    /// Set by [LocalKeymap::bind_shared].
    pub shared: Option<SharedAction>,
}

#[derive(Clone, Debug, Default)]
pub struct LocalKeymap<Msg> {
    bindings: Vec<LocalBinding<Msg>>,
}

impl<Msg: Clone> LocalKeymap<Msg> {
    pub fn new() -> Self {
        Self {
            bindings: Vec::new(),
        }
    }

    /// Name the command as it applies now. A computed label such as
    /// `format!("Save {city}")` follows the action into local help and the
    /// command palette. Capture the same record key in `msg`.
    ///
    /// Space, `:`, `/`, `?`, `w` and `n` are taken. `q` closes the menu on a
    /// screen that binds nothing to it.
    pub fn bind(
        &mut self,
        key: char,
        label: impl Into<String>,
        msg: Msg,
    ) -> Result<&mut Self, KeymapError> {
        if RESERVED_LOCALLEADER_KEYS.contains(&key) || SharedAction::reserving(key).is_some() {
            return Err(KeymapError::ReservedUniversalKey(key));
        }
        self.insert(LocalBinding {
            key,
            label: label.into(),
            msg,
            shared: None,
        })
    }

    /// Bind an action that other screens also offer, such as Save. The
    /// action brings its key and its name.
    pub fn bind_shared(
        &mut self,
        action: SharedAction,
        msg: Msg,
    ) -> Result<&mut Self, KeymapError> {
        self.bind_shared_for(action, "", msg)
    }

    /// [Self::bind_shared] with the thing it acts on. `(Save, "draft")` reads
    /// Save draft in the `,` menu.
    pub fn bind_shared_for(
        &mut self,
        action: SharedAction,
        object: impl AsRef<str>,
        msg: Msg,
    ) -> Result<&mut Self, KeymapError> {
        self.insert(LocalBinding {
            key: action.key(),
            label: format!("{} {}", action.label(), object.as_ref())
                .trim_end()
                .to_owned(),
            msg,
            shared: Some(action),
        })
    }

    fn insert(&mut self, binding: LocalBinding<Msg>) -> Result<&mut Self, KeymapError> {
        if self.bindings.iter().any(|b| b.key == binding.key) {
            return Err(KeymapError::DuplicateLocalKey(binding.key));
        }
        self.bindings.push(binding);
        Ok(self)
    }

    pub fn lookup(&self, key: char) -> Option<&LocalBinding<Msg>> {
        self.bindings.iter().find(|b| b.key == key)
    }

    pub fn entries(&self) -> &[LocalBinding<Msg>] {
        &self.bindings
    }

    pub(crate) fn into_entries(self) -> Vec<LocalBinding<Msg>> {
        self.bindings
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaderBinding<Msg> {
    /// The keys after Space, such as `n` or `w o`.
    pub keys: String,
    pub label: String,
    pub msg: Msg,
}

/// The app's own keys after Space, from [ModalApp::leader_keymap].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaderKeymap<Msg> {
    bindings: Vec<LeaderBinding<Msg>>,
    frees_digits: bool,
}

impl<Msg> Default for LeaderKeymap<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: Clone + 'static> LeaderKeymap<Msg> {
    /// Like [Self::new], and `1` to `9` are free as well while the app's
    /// screen has no tab. See [ModalApp::has_tab].
    pub fn for_app<A: ModalApp<Msg = Msg>>(app: &A) -> Self {
        Self {
            frees_digits: !app.has_tab() && app.screens().len() == 1,
            ..Self::new()
        }
    }
}

impl<Msg> LeaderKeymap<Msg> {
    pub fn new() -> Self {
        Self {
            bindings: Vec::new(),
            frees_digits: false,
        }
    }

    /// Bind a sequence of keys, written with spaces between them. `w o` joins
    /// the window group. Refuses keys that would hide one of Sable's own or
    /// another of yours, and keys that they would hide.
    pub fn bind(
        &mut self,
        keys: &str,
        label: impl Into<String>,
        msg: Msg,
    ) -> Result<&mut Self, KeymapError> {
        let typable = |key: &str| matches!(key, "tab" | "space") || key.chars().nth(1).is_none();
        if keys.trim().is_empty() || !keys.split_whitespace().all(typable) {
            return Err(KeymapError::UntypableLeaderKeys(keys.to_owned()));
        }
        let keys = keys.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some((sable, label)) = reserved_leader_keys()
            .into_iter()
            .filter(|(sable, _)| !self.frees_digits || sable.parse::<u8>().is_err())
            .find(|(sable, _)| leader_keys_clash(&keys, sable))
        {
            return Err(KeymapError::ReservedLeaderKeys { keys, sable, label });
        }
        if let Some(other) = self
            .bindings
            .iter()
            .find(|b| leader_keys_clash(&keys, &b.keys))
        {
            return Err(KeymapError::DuplicateLeaderKeys {
                keys,
                bound: other.keys.clone(),
                label: other.label.clone(),
            });
        }
        self.bindings.push(LeaderBinding {
            keys,
            label: label.into(),
            msg,
        });
        Ok(self)
    }

    pub fn entries(&self) -> &[LeaderBinding<Msg>] {
        &self.bindings
    }

    pub(crate) fn into_entries(self) -> Vec<LeaderBinding<Msg>> {
        self.bindings
    }
}

/// Equal, or one is the start of the other.
fn leader_keys_clash(a: &str, b: &str) -> bool {
    a.split(' ').zip(b.split(' ')).all(|(a, b)| a == b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureKey {
    Char(char),
    Enter,
    Backspace,
}

impl CaptureKey {
    pub fn display_label(self) -> String {
        match self {
            Self::Char(' ') => "SPC".into(),
            Self::Char(ch) => ch.to_string(),
            Self::Enter => "RET".into(),
            Self::Backspace => "BS".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    Reserved,
    Duplicate,
}

impl Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reserved => {
                f.write_str("[CAPTURE-RESERVED] key is reserved by the shell in capture mode")
            }
            Self::Duplicate => {
                f.write_str("[CAPTURE-DUP] key is already bound in this CaptureSpec")
            }
        }
    }
}

impl std::error::Error for CaptureError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureBinding<Msg> {
    pub key: CaptureKey,
    pub label: String,
    pub msg: Msg,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSpec<Msg> {
    id: String,
    bindings: Vec<CaptureBinding<Msg>>,
    scroll_target: Option<String>,
}

impl<Msg: Clone> CaptureSpec<Msg> {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            bindings: Vec::new(),
            scroll_target: None,
        }
    }

    pub fn bind(
        &mut self,
        key: CaptureKey,
        label: impl Into<String>,
        msg: Msg,
    ) -> Result<&mut Self, CaptureError> {
        if matches!(key, CaptureKey::Char('J' | 'K'))
            || matches!(key, CaptureKey::Char(ch) if ch.is_control())
        {
            return Err(CaptureError::Reserved);
        }
        if self.bindings.iter().any(|b| b.key == key) {
            return Err(CaptureError::Duplicate);
        }
        self.bindings.push(CaptureBinding {
            key,
            label: label.into(),
            msg,
        });
        Ok(self)
    }

    pub fn scroll_target(&mut self, clip_id: impl Into<String>) -> &mut Self {
        self.scroll_target = Some(clip_id.into());
        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn bindings(&self) -> &[CaptureBinding<Msg>] {
        &self.bindings
    }

    pub fn scroll_target_id(&self) -> Option<&str> {
        self.scroll_target.as_deref()
    }

    pub fn lookup(&self, key: CaptureKey) -> Option<&CaptureBinding<Msg>> {
        self.bindings.iter().find(|b| b.key == key)
    }

    pub fn legend(&self) -> Vec<(String, String)> {
        self.bindings
            .iter()
            .map(|b| (b.key.display_label(), b.label.clone()))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CaptureObservation {
    pub id: String,
    pub legend: Vec<(String, String)>,
    /// Mounted, overflowing clip advertised by the Capture bar.
    pub scroll_target: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ScreenSpec<S> {
    pub id: S,
    pub slug: &'static str,
    pub title: &'static str,
    pub has_sidebar: bool,
    pub default_bottom_open: bool,
}

#[derive(Clone, Debug)]
pub struct ExCommandSpec<Msg> {
    pub command: &'static str,
    pub description: &'static str,
    pub on_run: fn(&str) -> Option<Msg>,
}

/// Raw image bytes read from the system clipboard via `ShellCtx::read_clipboard_image`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Commands emitted by `ModalApp::update` to instruct `ModalShell` (push/close/update overlay, status, yank).
#[derive(Clone, Debug)]
pub enum ShellEffect<S, Msg: Clone + 'static> {
    SwitchScreen(S),
    PushOverlay(OverlayId, OverlaySpec<Msg>),
    ReplaceOverlay(OverlayId, OverlaySpec<Msg>),
    CloseOverlay(OverlayId),
    ExpireLocalCommands(String),
    ClearSearch,
    RecordChange,
    ClearSelection(&'static str),
    Unmark(&'static str, String),
    SetTableFilter(&'static str, String),
    FocusControl(String),
    FocusInColumn(PaneId, String, String),
    EnterVimField(String),
    TypeInField(String),
    SetBottomVisible(bool),
    ToggleTheme,
    ScrollToTop(String),
    ScrollToEnd(String),
    RevealRegion(String, ScrollAlign),
    AlignRegion(String, ScrollAlign),
    RevealRow(&'static str, String, ScrollAlign),
    Yank(YankPayload),
    OpenUrl(String),
    ActivateWindow,
    ReadClipboardImage(fn(Option<ClipboardImage>) -> Msg),
    Status(String),
}

#[derive(Default)]
pub struct ShellCtx<S, Msg: Clone + 'static> {
    effects: Vec<ShellEffect<S, Msg>>,
    selections: HashMap<&'static str, TableSelection>,
    current_rows: HashMap<&'static str, String>,
    following: HashSet<String>,
    focused_id: String,
    window_active: bool,
}

impl<S, Msg: Clone + 'static> ShellCtx<S, Msg> {
    pub fn new() -> Self {
        Self {
            effects: Vec::new(),
            selections: HashMap::new(),
            current_rows: HashMap::new(),
            following: HashSet::new(),
            focused_id: String::new(),
            window_active: true,
        }
    }

    pub(crate) fn with_snapshot(
        selections: HashMap<&'static str, TableSelection>,
        current_rows: HashMap<&'static str, String>,
        following: HashSet<String>,
        focused_id: String,
        window_active: bool,
    ) -> Self {
        Self {
            effects: Vec::new(),
            selections,
            current_rows,
            following,
            focused_id,
            window_active,
        }
    }

    pub fn focused_id(&self) -> &str {
        &self.focused_id
    }

    /// Whether the host window currently holds OS/compositor focus.
    pub fn is_window_active(&self) -> bool {
        self.window_active
    }

    /// Marks in the mounted, filtered view at dispatch time. A table that
    /// is no longer mounted has no matching keys.
    pub fn selected_keys(&self, table_id: &'static str) -> &[String] {
        self.selections
            .get(table_id)
            .map(|s| s.matching.as_slice())
            .unwrap_or(&[])
    }

    /// Key of the focused row, or the row that last had focus if it is still
    /// listed. A click on a toolbar button moves focus off the row it should
    /// act on. `None` means there is nothing to act on, so never substitute
    /// the first row.
    pub fn current_row(&self, table_id: &str) -> Option<&str> {
        self.current_rows.get(table_id).map(String::as_str)
    }

    /// Whether a mounted [UiFrame::live_log] or [UiFrame::live_list_with]
    /// follows its end.
    pub fn is_following(&self, id: &str) -> bool {
        self.following.contains(id)
    }

    /// Inspect both matching and hidden marks of a mounted table.
    pub fn table_selection(&self, table_id: &str) -> Option<&TableSelection> {
        self.selections.get(table_id)
    }

    pub fn switch_screen(&mut self, screen: S) {
        self.effects.push(ShellEffect::SwitchScreen(screen));
    }

    /// Open a custom dialog and focus a control declared in its body on
    /// the first frame. Use [CustomModalSpec::live] for staged forms.
    /// [Self::push_overlay] on its own starts on the shell's Close button.
    pub fn open_modal(
        &mut self,
        id: OverlayId,
        spec: CustomModalSpec<Msg>,
        first: impl Into<String>,
    ) {
        self.push_overlay(id, OverlaySpec::CustomModal(spec));
        self.focus_control(first);
    }

    /// Review a decision with Cancel focused. Use this when an accidental
    /// second Enter could send, delete or change several records.
    /// Check the original subject and version again in the submit handler.
    pub fn open_confirmation(&mut self, id: OverlayId, spec: ConfirmSpec<Msg>) {
        self.push_overlay(id, OverlaySpec::Confirm(spec));
        self.focus_control("confirm:cancel");
    }

    /// Push a layer with its default focus. For a Confirm this starts on
    /// the primary action. [Self::open_confirmation] starts on Cancel.
    pub fn push_overlay(&mut self, id: OverlayId, spec: OverlaySpec<Msg>) {
        self.effects.push(ShellEffect::PushOverlay(id, spec));
    }

    /// Replace a layer's static spec, pushing it if absent. A late update
    /// can reopen a dismissed layer. For a live preview use [Self::open_modal]
    /// with [CustomModalSpec::live] and update just the app model.
    ///
    /// A pending Enter never runs a decision that has changed. If a new title
    /// or button label replaces the one in focus, focus moves to Close or
    /// Cancel. Call [Self::focus_control] afterwards to choose another control.
    /// A picker that loses its highlighted item waits for a new choice.
    pub fn replace_overlay(&mut self, id: OverlayId, spec: OverlaySpec<Msg>) {
        self.effects.push(ShellEffect::ReplaceOverlay(id, spec));
    }

    /// Close without dispatching `on_dismiss`. An active editor still
    /// commits its draft, including text being composed, before closing.
    /// A validation redirect from that commit belongs to the closing form.
    /// To edit a field underneath, request it after `close_overlay`.
    /// For a user cancellation prefer [UiFrame::dismiss_button], which
    /// follows the Escape path and does dispatch `on_dismiss`.
    pub fn close_overlay(&mut self, id: OverlayId) {
        self.effects.push(ShellEffect::CloseOverlay(id));
    }

    /// When an item vanishes, retire commands whose key or label no longer
    /// matches [ModalApp::local_keymap] or [ModalApp::leader_keymap] in an
    /// open key menu or command palette. A pending key reports the reason. It never runs a replacement.
    /// Still validate the record and revision in [ModalApp::update].
    pub fn expire_local_commands(&mut self, reason: impl Into<String>) {
        self.effects
            .push(ShellEffect::ExpireLocalCommands(reason.into()));
    }

    /// Forget the `/` query and its highlights. Call it when the app starts a
    /// search of its own or opens another document, so `n` and `N` go to
    /// [ModalApp::on_next_match]. Table filters and marks stay, and
    /// [ModalApp::on_clear_search] is not called.
    pub fn clear_search(&mut self) {
        self.effects.push(ShellEffect::ClearSearch);
    }

    /// Focus a control without activating it. In idle Normal mode this works
    /// for a mounted control or one added by the same update. In a long list,
    /// a control whose ID holds the key of its row need not be in view. An
    /// absent ID expires after the next view. Never redirects an active editor, text
    /// selection or feedback session, or crosses to another layer. While a key
    /// such as `,` waits for the next one, the focus moves after that command.
    pub fn focus_control(&mut self, id: impl Into<String>) {
        self.effects.push(ShellEffect::FocusControl(id.into()));
    }

    /// Like [Self::focus_control], also tells [UiFrame::active_column] which
    /// column to mount on a narrow screen. The destination must be a control
    /// inside `ui.focus_column(column, ...)` in that pane. In dialogs use
    /// [Self::open_modal] or [Self::focus_control].
    pub fn focus_in_column(
        &mut self,
        pane: PaneId,
        column: impl Into<String>,
        id: impl Into<String>,
    ) {
        self.effects
            .push(ShellEffect::FocusInColumn(pane, column.into(), id.into()));
    }

    /// Reveal the start of a mounted content area or table after replacing its
    /// contents, such as a list that the app narrows while a filter is typed.
    /// Does nothing where someone has a range open, and waits for the end of a
    /// command that has only its first key. A command can call it from its own
    /// update.
    pub fn scroll_to_top(&mut self, id: impl Into<String>) {
        self.effects.push(ShellEffect::ScrollToTop(id.into()));
    }

    /// Show the bottom of a mounted scroll area or table, including content
    /// added in this update. Resumes automatic following in
    /// [UiFrame::live_log] and [UiFrame::live_list_with]. A focus on a row
    /// moves to the last one, unless [Self::focus_control] chooses a control
    /// afterwards. It treats a range or a key that waits as
    /// [Self::scroll_to_top] does.
    pub fn scroll_to_end(&mut self, id: impl Into<String>) {
        self.effects.push(ShellEffect::ScrollToEnd(id.into()));
    }

    /// Use the smallest scroll that reveals a named block after the next layout.
    /// If it is taller than the viewport, show the requested part. An absent
    /// region or a block outside a content scroll area has no effect.
    /// Recheck the result after reflow while focus and scroll position stay
    /// put. A new key press or click also ends this behavior.
    pub fn reveal_region(&mut self, name: impl Into<String>, align: ScrollAlign) {
        self.effects
            .push(ShellEffect::RevealRegion(name.into(), align));
    }

    /// Position a named block at a specific edge or the center of its
    /// scroll area, even when the block already fits. For a jump into a
    /// live log use `ScrollAlign::Top` so the requested entry becomes
    /// the reading anchor. Like [Self::reveal_region], this yields to input.
    pub fn align_region(&mut self, name: impl Into<String>, align: ScrollAlign) {
        self.effects
            .push(ShellEffect::AlignRegion(name.into(), align));
    }

    /// Bring a row of a table or list to this place in the view and make it
    /// the current row, without moving the focus. A move into the table, such
    /// as `l` or `}`, then starts there. The row can be out of view, or added
    /// by the same update. An absent key expires after the next view. The
    /// place yields to a scroll or a key in the table.
    ///
    /// If the focus is in that table, it moves to the row, also when a dialog
    /// or a change of screen covers the table at the time. To choose a control
    /// in the row, call [Self::focus_control] too, before or after. While
    /// someone edits, selects or reads there, nothing happens.
    /// [UiFrame::live_list_with] stops following, unless the row is the last
    /// one.
    pub fn reveal_row(
        &mut self,
        table_id: &'static str,
        key: impl Into<String>,
        align: ScrollAlign,
    ) {
        self.effects
            .push(ShellEffect::RevealRow(table_id, key.into(), align));
    }

    /// Switch between the user's active light and dark themes.
    pub fn toggle_theme(&mut self) {
        self.effects.push(ShellEffect::ToggleTheme);
    }

    /// Say that this update made a change [`ModalApp::on_undo`] takes back.
    /// The shell notices the first one itself, when `on_undo` starts to
    /// return a message. Call this for each when the app keeps several, so
    /// `u` takes them back in order with the changes to marks.
    pub fn record_change(&mut self) {
        self.effects.push(ShellEffect::RecordChange);
    }

    pub(crate) fn recorded_change(&self) -> bool {
        let mut effects = self.effects.iter();
        effects.any(|effect| matches!(effect, ShellEffect::RecordChange))
    }

    /// Remove every mark. `u` does not bring back marks the app removed.
    pub fn clear_selection(&mut self, table_id: &'static str) {
        self.effects.push(ShellEffect::ClearSelection(table_id));
    }

    /// Remove a successful row by stable key, leaving other marks intact.
    /// `u` does not bring the mark back.
    pub fn unmark(&mut self, table_id: &'static str, key: impl Display) {
        self.effects
            .push(ShellEffect::Unmark(table_id, key.to_string()));
    }

    /// Set the table's literal filter. An empty query removes it.
    /// Unlike typing `:filter`, this respects focus outside the results.
    pub fn set_table_filter(&mut self, table_id: &'static str, query: impl Into<String>) {
        self.effects
            .push(ShellEffect::SetTableFilter(table_id, query.into()));
    }

    /// Open a field ready to type, for a command that asks for text such as
    /// Add note. The field can be mounted by this same update.
    pub fn type_in_field(&mut self, control_id: impl Into<String>) {
        self.effects
            .push(ShellEffect::TypeInField(control_id.into()));
    }

    /// Open a field in Vim Normal using the draft in the next view. An
    /// absent target expires. Repeating the request for the active editor
    /// preserves its buffer and mode. A redirect from the previous field's
    /// commit takes precedence over the requested move.
    pub fn enter_vim_field(&mut self, control_id: impl Into<String>) {
        self.effects
            .push(ShellEffect::EnterVimField(control_id.into()));
    }

    pub fn set_bottom_visible(&mut self, visible: bool) {
        self.effects.push(ShellEffect::SetBottomVisible(visible));
    }

    pub fn yank(&mut self, payload: YankPayload) {
        self.effects.push(ShellEffect::Yank(payload));
    }

    /// Opens an external URL using the platform's native handler.
    pub fn open_url(&mut self, url: impl Into<String>) {
        self.effects.push(ShellEffect::OpenUrl(url.into()));
    }

    /// Asks the desktop to bring the app's own window to the front, for example
    /// because another process asked for it. The desktop decides. On Wayland
    /// it can mark the window as urgent instead, most likely when nobody
    /// pressed a key or a button in this app just before.
    /// [Self::is_window_active] tells later whether the window has the focus.
    pub fn activate_window(&mut self) {
        self.effects.push(ShellEffect::ActivateWindow);
    }

    /// Reads an image entry from the system clipboard and dispatches `on_result`.
    pub fn read_clipboard_image(&mut self, on_result: fn(Option<ClipboardImage>) -> Msg) {
        self.effects
            .push(ShellEffect::ReadClipboardImage(on_result));
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.effects.push(ShellEffect::Status(msg.into()));
    }

    pub fn drain_effects(&mut self) -> Vec<ShellEffect<S, Msg>> {
        std::mem::take(&mut self.effects)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed;

impl Display for Closed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("subscription channel closed")
    }
}

impl std::error::Error for Closed {}

pub struct Emitter<P: Send + 'static> {
    tx: async_channel::Sender<Box<dyn Any + Send>>,
    _marker: PhantomData<fn(P)>,
}

impl<P: Send + 'static> Clone for Emitter<P> {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            _marker: PhantomData,
        }
    }
}

impl<P: Send + 'static> Emitter<P> {
    pub fn emit(&self, payload: P) -> Result<(), Closed> {
        self.tx.send_blocking(Box::new(payload)).map_err(|_| Closed)
    }

    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

pub(crate) struct StartedSubscription<Msg> {
    pub(crate) rx: async_channel::Receiver<Box<dyn Any + Send>>,
    pub(crate) map: Box<dyn Fn(Box<dyn Any + Send>) -> Msg>,
}

pub struct Subscription<Msg> {
    key: String,
    start: Box<dyn FnOnce() -> StartedSubscription<Msg>>,
}

impl<Msg: 'static> Subscription<Msg> {
    pub fn thread<P>(
        key: impl Into<String>,
        run: impl FnOnce(Emitter<P>) + Send + 'static,
        map: impl Fn(P) -> Msg + 'static,
    ) -> Self
    where
        P: Send + 'static,
    {
        let key = key.into();
        let thread_name = format!("sable-sub:{key}");
        let start = Box::new(move || {
            let (tx, rx) = async_channel::unbounded::<Box<dyn Any + Send>>();
            let emitter = Emitter {
                tx,
                _marker: PhantomData,
            };
            let _ = std::thread::Builder::new()
                .name(thread_name)
                .spawn(move || run(emitter));
            let map: Box<dyn Fn(Box<dyn Any + Send>) -> Msg> = Box::new(move |raw| {
                let payload = *raw
                    .downcast::<P>()
                    .expect("subscription emitter payload type mismatch");
                map(payload)
            });
            StartedSubscription { rx, map }
        });
        Self { key, start }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub(crate) fn start(self) -> StartedSubscription<Msg> {
        (self.start)()
    }
}

/// The key pressed for [ModalApp::on_fold_row].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// `za`
    Toggle,
    /// `zo`
    Open,
    /// `zc`
    Close,
}

/// Core application trait hosted by `ModalShell<A>`. Applications never touch `gpui::FocusHandle`
/// or top-level `on_key_down`; all universal modal interactions live in `ModalShell`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be hosted in `ModalShell` until it implements `ModalApp`",
    label = "implement `ModalApp` (Screen, Msg, screens, local_keymap, update, view, observe)"
)]
pub trait ModalApp: Sized + 'static {
    type Screen: Copy + Eq + Hash + Display + 'static;
    type Msg: Clone + 'static;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>>;
    fn local_keymap(&self, screen: Self::Screen) -> LocalKeymap<Self::Msg>;
    /// Commands that work on every screen, on keys after Space. They show in
    /// the Space menu, the command palette and `?`. While a dialog is open,
    /// they wait with the page.
    fn leader_keymap(&self) -> LeaderKeymap<Self::Msg> {
        LeaderKeymap::new()
    }
    fn ex_commands(&self) -> Vec<ExCommandSpec<Self::Msg>> {
        Vec::new()
    }

    /// Return false when the only screen is all there is to the window, as in a
    /// window opened for one document. The top bar then shows no tab and no
    /// [Self::screen_count], Sable offers no commands that change the screen,
    /// and [LeaderKeymap::for_app] lets the app bind `1` to `9`. With more than
    /// one screen this has no effect.
    fn has_tab(&self) -> bool {
        true
    }

    /// A count beside the screen's title in its tab, such as open requests.
    fn screen_count(&self, _screen: Self::Screen) -> Option<usize> {
        None
    }

    /// A short text at the right of the top bar, on every screen. It is cut
    /// where the bar runs out of room.
    fn toolbar_text(&self) -> Option<String> {
        None
    }

    /// The title that the desktop shows for the window. Without one it is the
    /// app ID.
    fn window_title(&self) -> Option<String> {
        None
    }

    fn subscriptions(&self) -> Vec<Subscription<Self::Msg>> {
        Vec::new()
    }

    fn capture(&self, _screen: Self::Screen) -> Option<CaptureSpec<Self::Msg>> {
        None
    }

    fn update(&mut self, msg: Self::Msg, ctx: &mut ShellCtx<Self::Screen, Self::Msg>);
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement;

    /// Optional multi-pane hook: override to populate `Sidebar`, `Bottom`, and `Inspector` splits
    /// using `ModalShell`'s unified H/V `SplitLayout`.
    fn view_pane(
        &self,
        screen: Self::Screen,
        pane: PaneId,
        ui: &mut UiFrame<'_, Self::Msg>,
    ) -> Option<SableElement> {
        if pane == PaneId::Main {
            Some(self.view(screen, ui))
        } else {
            None
        }
    }

    /// Preferred control on a screen when the current focus is missing.
    /// Use [ShellCtx::focus_control] to move from a still-mounted control.
    fn default_focus(&self, _screen: Self::Screen) -> Option<&'static str> {
        None
    }

    /// Choose a replacement when a control disappears, including while a
    /// dialog was open. Return a mounted control on this screen or fall
    /// back to [Self::default_focus]. Called only for a nonempty lost ID.
    /// If a shared button disappears, use the pane’s last [UiFrame::active_column]
    /// to choose a destination on the side the user came from.
    fn replacement_focus(
        &self,
        _screen: Self::Screen,
        _lost_id: &str,
        _column: Option<&str>,
    ) -> Option<String> {
        None
    }

    /// `dd` offers matching marks in view order, or the focused row if nothing
    /// is marked. Returning a message consumes just those marks. Hidden marks
    /// stay selected. With a proposed visual range, `d` offers that range.
    /// To confirm first, see [Self::keeps_marks_on_delete].
    fn on_delete_selected(&self, _table_id: &'static str, _keys: &[String]) -> Option<Self::Msg> {
        None
    }

    /// Return true when `dd` asks for confirmation. The marks then stay until
    /// the app calls [ShellCtx::unmark] or [ShellCtx::clear_selection], so
    /// Cancel leaves them as they were.
    fn keeps_marks_on_delete(&self, _table_id: &'static str) -> bool {
        false
    }

    /// What `o` does on a row when that differs from Enter, with a short name
    /// for the bottom bar. Without it, `o` does what Enter does.
    fn on_open_row(
        &self,
        _table_id: &'static str,
        _key: &str,
    ) -> Option<(&'static str, Self::Msg)> {
        None
    }

    /// What `za`, `zo` and `zc` do on a row when that differs from Enter, such
    /// as folding the section around a line. They ask for the row around a
    /// focused link or field, and in a range for the row with the cursor.
    fn on_fold_row(&self, _table_id: &'static str, _key: &str, _fold: Fold) -> Option<Self::Msg> {
        None
    }

    /// What `n` and `N` do on a page that shows results of the app's own
    /// search. `count` is the number typed before the key, or 1. A `/` search
    /// typed on this screen answers them until Clear search or
    /// [ShellCtx::clear_search]. That first Clear search ends nothing else, so
    /// the reader can go on with the results. In a range or a dialog the app
    /// is not asked.
    fn on_next_match(
        &self,
        _screen: Self::Screen,
        _forward: bool,
        _count: usize,
    ) -> Option<Self::Msg> {
        None
    }

    /// What Esc does on a page that was opened from another one. It is sent
    /// once Esc has nothing left to close or clear. Return None on the page
    /// that the others lead back to.
    fn on_back(&self, _screen: Self::Screen) -> Option<Self::Msg> {
        None
    }

    fn on_delete_control(&self, _control_id: &str) -> Option<Self::Msg> {
        None
    }

    /// Extend the shell's Clear search command (Space s c and the palette)
    /// to filters held by the active screen. The shell clears its own search
    /// and table filters first and keeps the marks. Return None when
    /// nothing needs clearing.
    fn on_clear_search(&self, _screen: Self::Screen) -> Option<Self::Msg> {
        None
    }

    /// The message that takes back the app's newest change. `u` sends it in
    /// turn with the changes to marks, which the shell keeps itself.
    /// See [`ShellCtx::record_change`] when several changes can be undone.
    fn on_undo(&self) -> Option<Self::Msg> {
        None
    }

    /// Whether `u` takes back the app's newest change before the marks set
    /// after it. Return true while that change waits to be sent and a line on
    /// screen says that `u` takes it back.
    fn undoes_first(&self) -> bool {
        false
    }

    /// The message that makes the last undone change again, for `Ctrl+r`.
    fn on_redo(&self) -> Option<Self::Msg> {
        None
    }

    /// Stable, non-sensitive label separating feedback on different views of one screen.
    fn feedback_view(&self) -> &'static str {
        ""
    }

    /// The record that the view shows, such as an open message. Feedback on one record does not
    /// appear on another.
    fn feedback_subject(&self) -> Option<String> {
        None
    }

    /// Floating notifications shown above the bottom-right corner without
    /// changing pane bounds. Return entries in chronological order (oldest
    /// first, newest last); timed holds with a countdown stay visible ahead
    /// of transient cards.
    fn toasts(&self) -> Vec<ToastCard<Self::Msg>> {
        Vec::new()
    }

    /// Public, non-sensitive state exposed under `app` in the harness
    /// and driver. Uncommitted Vim input can differ from this snapshot.
    fn observe(&self) -> serde_json::Value {
        serde_json::json!({})
    }
}

/// Generic, screen-agnostic observation returned by `ModalShell<A>` and `--control-sock`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableScrollInfo {
    pub total_rows: usize,
    pub visible_rows: usize,
    pub remaining_above: usize,
    pub remaining_below: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ContentScrollInfo {
    pub offset_px: f32,
    pub max_offset_px: f32,
}

impl ContentScrollInfo {
    pub(crate) fn measure(handle: &ScrollHandle) -> Self {
        Self {
            offset_px: (-logical(handle.offset().y)).max(0.),
            max_offset_px: logical(handle.max_offset().y).abs(),
        }
    }

    pub(crate) fn is_at_end(&self) -> bool {
        self.max_offset_px - self.offset_px <= SCROLL_EDGE_EPS_PX
    }

    pub(crate) fn overflows(&self) -> bool {
        self.max_offset_px > SCROLL_EDGE_EPS_PX
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ShellObservation {
    /// Logical viewport dimensions and physical pixels per logical pixel.
    pub viewport: [f32; 2],
    pub display_scale: f32,
    /// The size of everything the app draws, from 50 to 200. The viewport and
    /// all bounds are divided by it.
    pub zoom_percent: u16,
    pub screen_id: String,
    pub mode_kind: String,
    pub mode_badge: String,
    pub active_pane: PaneId,
    pub focused_id: String,
    pub editing_cell_row: Option<String>,
    pub focused_bounds: Option<Rect2D>,
    /// Current geometry by [UiFrame::region] name, excluding covered layers.
    pub regions: BTreeMap<String, RegionObservation>,
    pub gpui_shell_focused: bool,
    pub bounds_missing_targets: Vec<String>,
    pub frame_errors: Vec<String>,
    pub overlay_stack: Vec<String>,
    pub visual_range: Vec<String>,
    /// Enter or `x` would unmark the range, because all of it is marked.
    pub range_unmarks: bool,
    pub selection_counts: BTreeMap<String, usize>,
    pub table_scroll_status: BTreeMap<String, TableScrollInfo>,
    pub content_scroll: BTreeMap<String, ContentScrollInfo>,
    pub horizontal_scroll: BTreeMap<String, ContentScrollInfo>,
    pub non_yankable_actions: Vec<String>,
    pub splits: SplitLayout,
    pub sidebar_visible: bool,
    pub aside_visible: bool,
    pub bottom_split_visible: bool,
    pub theme: String,
    /// The advertised app commands while `,` or `SPC m` is open. A worker
    /// can change what the next guide will offer. This is the current one.
    pub local_commands: Option<BTreeMap<char, String>>,
    /// The next keys and their labels while the Space menu is open.
    pub leader_menu: Option<BTreeMap<String, String>>,
    pub active_hints: HashMap<String, String>,
    pub active_hints_count: usize,
    pub visible_targets: Vec<String>,
    /// Measured controls on the active layer, keyed by exact ID. Includes
    /// partial targets so a native driver can reject a clipped click.
    pub target_bounds: BTreeMap<String, RegionObservation>,
    pub visible_target_count: usize,
    pub total_target_count: usize,
    pub subscriptions: Vec<String>,
    pub capture: Option<CaptureObservation>,
    pub capture_suspended: bool,
    pub status_msg: String,
    pub invariants_ok: bool,
    pub invariant_errors: Vec<String>,
    pub app: serde_json::Value,
}

/// Bounded multi-resolution state digest strictly respecting `<= budget` chars
/// even when `budget < suffix.len()`.
pub fn format_bounded_digest(obs: &ShellObservation, budget: usize) -> String {
    if budget == 0 {
        return String::new();
    }
    let mut out = format!(
        "Screen: {} | Mode: {} ({}) | Pane: {:?} | Focus: {} (bounds={})\n\
         Overlays: {:?} | GPUI focused: {} | Invariants: {} (missing_bounds={}, frame_errs={})\n\
         Splits: sidebar={:.0}px({}) aside={:.0}px({}) bottom={:.0}px({})\n\
         Selections: {:?} | NonYankActions: {} | Hints: {} | Targets: {}/{}\n\
         Status: {}",
        obs.screen_id,
        obs.mode_kind,
        obs.mode_badge,
        obs.active_pane,
        obs.focused_id,
        obs.focused_bounds.is_some(),
        obs.overlay_stack,
        obs.gpui_shell_focused,
        obs.invariants_ok,
        obs.bounds_missing_targets.len(),
        obs.frame_errors.len(),
        obs.splits.sidebar.size_px,
        obs.sidebar_visible,
        obs.splits.aside.size_px,
        obs.aside_visible,
        obs.splits.bottom.size_px,
        obs.bottom_split_visible,
        obs.selection_counts,
        obs.non_yankable_actions.len(),
        obs.active_hints_count,
        obs.visible_target_count,
        obs.total_target_count,
        obs.status_msg,
    );
    if let Some(commands) = &obs.local_commands {
        out.push_str(&format!("\nLocal commands: {commands:?}"));
    }
    if !obs.invariant_errors.is_empty() {
        out.push_str(&format!("\nErrors: {:?}", obs.invariant_errors));
    }
    if out.chars().count() <= budget {
        return out;
    }
    let suffix = "... [cmd=state]";
    let suffix_len = suffix.chars().count();
    if budget < suffix_len {
        return out.chars().take(budget).collect();
    }
    let keep = budget - suffix_len;
    let mut clipped: String = out.chars().take(keep).collect();
    clipped.push_str(suffix);
    clipped
}

/// Clean public prelude for `sable` app crates: intentionally omits ALL GPUI interactive,
/// focus, overlay, and window traits/types.
pub mod prelude {
    pub use crate::{
        core::sable_match,
        framework::{
            BarCommand, ButtonLabel, ButtonStyle, CaptureBinding, CaptureError, CaptureKey,
            CaptureObservation, CaptureSpec, ClipboardImage, Closed, CodeBlockOptions,
            ConfirmOption, ConfirmSpec, ContentScrollInfo, ControlId, CustomModalSpec, DrawerField,
            DrawerSpec, EditableRowActions, Emitter, ExCommandSpec, FigureStyle, Fold, FrameError,
            ImageFailure, InlineCellEdit, KeymapError, LeaderBinding, LeaderKeymap, LiveLog,
            LocalBinding, LocalImage, LocalKeymap, MAX_VISIBLE_TOASTS, ModalApp, ModalItem,
            OverlayId, OverlaySpec, ParagraphSpan, PickerEntry, PickerSpec, RegionObservation,
            SableElement, SableTone, ScreenSpec, ShellCtx, ShellEffect, ShellObservation,
            SourceDocument, SourceOptions, SourceSyntax, SourceView, SpanStyle, Subscription,
            SurfaceRole, TableColumn, TableOptions, TableRowState, TableScrollInfo, TableSelection,
            TableSpec, TextFit, TextRole, TextSpan, TextState, ToastAction, ToastCard,
            ToastCountdown, ToastTone, TypeAlign, TypeStyle, TypeWeight, UiFrame, VimEditor,
            VisibleToasts, YankFormat, YankPayload, YankSpec, code_gutter_digits,
            code_gutter_width_px, format_bounded_digest, is_line_marked, select_visible_toasts,
        },
        shell::{PaneId, ScrollAlign, SelectionSet, SortDir, SplitAxis, SplitLayout, SplitSlot},
        theme::{Appearance, COLOR_TOKENS, ColorTokens, Rgba8, Theme},
    };
    pub use sable_core::core::{EmbeddedVimSubmode, SharedAction};
}

#[cfg(test)]
mod tests {
    use super::names_row;

    #[test]
    fn a_row_is_named_by_a_whole_word() {
        for id in ["chat:3", "3", "3:link", "note-3-text", "33:3"] {
            assert!(names_row(id, "3"), "{id}");
        }
        for id in ["chat:31", "chat:13", "a3", "3b", "", "chat"] {
            assert!(!names_row(id, "3"), "{id}");
        }
        assert!(names_row("send:zoë b", "zoë b"));
        assert!(!names_row("send:zoë", "zo"));
        assert!(!names_row("send", ""));
    }
}
