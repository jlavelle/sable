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

use gpui::{
    AnyElement, App, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use serde::Serialize;

pub use sable_core::yank::{ControlId, ModalItem, SableTone, YankFormat, YankPayload};
use sable_core::{
    core::{ModalMode, Rect2D, sable_match},
    shell::{PaneId, SelectionSet, SortDir, SplitLayout, TableSort},
};

pub use crate::primitives::ButtonStyle;
use crate::{
    primitives::{
        SableBadge, SableButton, SableCluster, SableCode, SableField, SableGrid, SableMeter,
        SableSparkline, SableStatus, SableSwitch,
    },
    target::{
        BoundsBook, RowProbeOpts, TargetKind, probe_clip_only, probe_clipped_target, probe_pane,
        probe_row_target, probe_target, probe_target_fill, section_caption,
    },
    theme::ThemeExt as _,
    vim_input::{VimInput, VimInputState},
};

/// Type-erased table multi-row yank hook invoking `ModalItem::yank_selection` in view order.
pub type YankSelectionHook = Rc<dyn Fn(&[String]) -> Option<YankPayload>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum YankPolicy {
    Payload(YankPayload),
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

    pub(crate) fn navigation_only() -> Self {
        Self(YankPolicy::NavigationOnly)
    }

    pub(crate) fn action_no_yank() -> Self {
        Self(YankPolicy::ActionNoYank)
    }

    pub fn as_payload(&self) -> Option<&YankPayload> {
        match &self.0 {
            YankPolicy::Payload(p) => Some(p),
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

/// Pure-MVU declarative table specification built strictly from `T: ModalItem` + `TableColumn<T, Msg>`.
pub struct TableSpec<T: ModalItem, Msg> {
    pub id: &'static str,
    pub columns: Vec<TableColumn<T, Msg>>,
}

impl<T: ModalItem, Msg> TableSpec<T, Msg> {
    pub fn new(id: &'static str, columns: Vec<TableColumn<T, Msg>>) -> Self {
        Self { id, columns }
    }

    pub fn yank_row(&self, item: &T) -> YankPayload {
        item.yank_item()
    }

    pub fn yank_cell(&self, item: &T, col_idx: usize) -> Option<YankPayload> {
        self.columns
            .get(col_idx)
            .map(|c| YankPayload::inline((c.cell_yank)(item)))
    }

    /// Computes view-only filtered & sorted index permutation using unified `sable_match`
    /// without mutating the app's model slice.
    pub fn view_indices(
        &self,
        rows: &[T],
        filter_query: &str,
        sort: Option<(&str, SortDir)>,
    ) -> Vec<usize> {
        let q = filter_query.trim();
        let mut indices: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| q.is_empty() || sable_match(&r.search_haystack(), q).is_some())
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
    EmptyYankPayload(String),
}

impl Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateControlId(id) => write!(
                f,
                "[FRAME-DUP-ID] duplicate control id `{id}` in UiFrame — assign a unique id per control"
            ),
            Self::EmptyYankPayload(id) => write!(
                f,
                "[FRAME-EMPTY-YANK] control `{id}` declared empty YankPayload — return non-empty text or use action_button(..., None, ...)"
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

pub(crate) fn content_clip_id(id: &str) -> String {
    format!("clip:content:{id}")
}

pub(crate) fn content_scroll_id_from_clip(clip_id: &str) -> Option<&str> {
    clip_id.strip_prefix("clip:content:")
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
        let mut el = div().w_full().flex().flex_col().gap(px(8.0));
        for child in children {
            el = el.child(child.0);
        }
        Self(el.into_any_element())
    }

    pub fn row(children: Vec<SableElement>) -> Self {
        let mut el = div().w_full().flex().flex_row().items_center().gap(px(8.0));
        for child in children {
            el = el.child(child.0);
        }
        Self(el.into_any_element())
    }

    pub fn spread(left: SableElement, right: SableElement) -> Self {
        Self(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(left.0)
                .child(right.0)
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
                let mut el = div()
                    .w_full()
                    .rounded(px(6.0))
                    .bg(colors.surface)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0));
                if !self.title.is_empty() {
                    el = el.child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg_strong)
                            .child(self.title),
                    );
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

    pub fn text(content: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedText(String);
        impl RenderOnce for ThemedText {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                div()
                    .min_w_0()
                    .text_size(px(12.5))
                    .text_color(cx.theme().colors.fg)
                    .child(self.0)
            }
        }
        Self(ThemedText(content.into()).into_any_element())
    }

    pub fn muted_text(content: impl Into<String>) -> Self {
        #[derive(IntoElement)]
        struct ThemedMutedText(String);
        impl RenderOnce for ThemedMutedText {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                div()
                    .min_w_0()
                    .text_size(px(11.0))
                    .text_color(cx.theme().colors.fg_muted)
                    .child(self.0)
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

    pub fn diff(patch: &str) -> Self {
        #[derive(IntoElement)]
        struct ThemedDiff(String);
        impl RenderOnce for ThemedDiff {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                let mono = cx.theme().metrics.font_mono.clone();
                let mut root = div()
                    .w_full()
                    .rounded(px(6.0))
                    .bg(colors.bg_deep)
                    .px(px(8.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0));
                for line in self.0.lines() {
                    let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
                        (Some(colors.success.alpha(0.14)), colors.success)
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        (Some(colors.danger.alpha(0.14)), colors.danger)
                    } else if line.starts_with("@@") {
                        (None, colors.accent)
                    } else {
                        (None, colors.fg_muted)
                    };
                    let mut row = div()
                        .w_full()
                        .min_w_0()
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(2.0))
                        .font_family(mono.clone())
                        .text_size(px(11.0))
                        .text_color(fg)
                        .child(line.to_owned());
                    if let Some(bg_c) = bg {
                        row = row.bg(bg_c);
                    }
                    root = root.child(row);
                }
                root
            }
        }
        Self(ThemedDiff(patch.to_owned()).into_any_element())
    }

    pub fn code_block(_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::code_block_inner(CodeBlockOptions::default(), content.into())
    }

    pub fn code_block_titled(title: impl Into<String>, content: impl Into<String>) -> Self {
        Self::code_block_inner(CodeBlockOptions::new().title(title), content.into())
    }

    pub fn code_block_with_options(
        _id: impl Into<String>,
        content: impl Into<String>,
        options: CodeBlockOptions,
    ) -> Self {
        Self::code_block_inner(options, content.into())
    }

    fn code_block_inner(options: CodeBlockOptions, content: String) -> Self {
        #[derive(IntoElement)]
        struct ThemedCodeBlock {
            options: CodeBlockOptions,
            content: String,
        }
        impl RenderOnce for ThemedCodeBlock {
            fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
                let colors = &cx.theme().colors;
                let mono = cx.theme().metrics.font_mono.clone();
                let first_line = self.options.first_line.max(1);
                let lines: Vec<&str> = self.content.lines().collect();
                let digits = code_gutter_digits(first_line, lines.len());
                let gutter_w = code_gutter_width_px(first_line, lines.len());
                let mut root = div()
                    .w_full()
                    .rounded(px(6.0))
                    .bg(colors.bg_deep)
                    .px(px(10.0))
                    .py(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0));
                if let Some(t) = self.options.title {
                    root = root.child(
                        div()
                            .pb(px(4.0))
                            .font_family(mono.clone())
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg_muted)
                            .child(t),
                    );
                }
                for (idx, line) in lines.into_iter().enumerate() {
                    let line_no = first_line.saturating_add(idx);
                    let marked = is_line_marked(line_no, &self.options.marked_lines);
                    let mut row = div()
                        .w_full()
                        .px(px(4.0))
                        .py(px(0.5))
                        .rounded(px(2.0))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(gutter_w))
                                .flex_shrink_0()
                                .font_family(mono.clone())
                                .text_size(px(10.5))
                                .text_color(if marked {
                                    colors.accent
                                } else {
                                    colors.fg_muted
                                })
                                .child(format!("{line_no:>digits$}")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(mono.clone())
                                .text_size(px(11.0))
                                .text_color(if marked { colors.fg_strong } else { colors.fg })
                                .child(line.to_owned()),
                        );
                    if marked {
                        row = row.bg(colors.accent.alpha(0.14));
                    }
                    root = root.child(row);
                }
                root
            }
        }
        Self(ThemedCodeBlock { options, content }.into_any_element())
    }

    pub fn field(label: impl Into<String>, hint: Option<&str>, child: SableElement) -> Self {
        let mut f = SableField::new(label.into()).child(child.0);
        if let Some(h) = hint {
            f = f.hint(h.to_owned());
        }
        Self(f.into_any_element())
    }

    /// Full-height flex column that propagates remaining vertical height to children (e.g. tables).
    pub fn fill_stack(children: Vec<SableElement>) -> Self {
        let mut el = div().size_full().min_h_0().flex().flex_col().gap(px(8.0));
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
                let mut el = div()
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
                    right = right.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(colors.fg_muted)
                            .child(h),
                    );
                }
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(136.0))
                            .flex_shrink_0()
                            .pt(px(6.0))
                            .text_size(px(12.0))
                            .text_color(colors.fg_muted)
                            .child(self.label),
                    )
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
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .text_color(colors.fg_strong)
                            .child(self.title),
                    )
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(10.5))
                            .text_color(colors.fg_muted)
                            .child(self.sub),
                    )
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
    pub region: String,
    pub scroll_clip: Option<String>,
    pub label: String,
    pub search_haystack: String,
    pub yank: YankSpec,
    pub kind: TargetKind,
    pub on_activate: Option<Msg>,
    pub on_vim_commit: Option<Rc<dyn Fn(String) -> Msg>>,
    pub on_row_move: Option<(Msg, Msg)>,
    pub on_row_delete: Option<Msg>,
    pub table_id: Option<&'static str>,
    pub table_row_key: Option<String>,
    pub table_cell_yanks: Vec<String>,
    pub table_col_key: Option<&'static str>,
    pub table_inline_edit: Option<InlineEditHook<Msg>>,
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

pub type InlineEditHook<Msg> = (String, Rc<dyn Fn(String) -> Msg>);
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
    pub search_query: String,
    pub cell_col: Option<usize>,
    pub editing_cell: Option<(&'static str, String)>,
    pub mode: ModalMode,
    pub dispatcher: MsgDispatcher<Msg>,
    pub set_focus: FocusSetter,
    pub cycle_sort: SortCycler,
    pub on_vim_click: VimClickHandler,
    pub table_selections: &'a HashMap<&'static str, SelectionSet>,
    pub table_sorts: &'a HashMap<&'static str, TableSort>,
    pub table_filters: &'a HashMap<&'static str, String>,
    pub table_scrolls: &'a HashMap<&'static str, ScrollHandle>,
    pub content_scrolls: &'a mut HashMap<String, ScrollHandle>,
    pub vim_fields: &'a HashMap<String, Entity<VimInputState>>,
    pub cell_editor: Entity<VimInputState>,
    pub visual_ids: HashSet<String>,
    pub unnamed_register: String,
    pub app_cx: &'a App,
}

/// Infallible render-coupled frame builder: records any `FrameError` into the frame sink
/// (failing `check_invariants`) and returns a `#[must_use]` `SableElement` wrapped in a live
/// `BoundsBook` prepaint probe.
pub struct UiFrame<'a, Msg: Clone + 'static> {
    active_pane: PaneId,
    active_region: String,
    active_clip: Option<String>,
    seen_ids: HashSet<String>,
    controls: &'a mut Vec<RegisteredControl<Msg>>,
    frame_errors: &'a mut Vec<FrameError>,
    env: Option<ShellRenderEnv<'a, Msg>>,
    pub(crate) requested_vim_fields: &'a mut Vec<(String, String, bool)>,
    pub(crate) requested_tables: &'a mut Vec<&'static str>,
    pub(crate) requested_content_scrolls: Option<&'a mut Vec<String>>,
    requested_content_scroll_entries: Option<&'a mut Vec<(String, PaneId)>>,
    pub(crate) table_row_order: &'a mut HashMap<&'static str, Vec<(String, YankPayload)>>,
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
        table_row_order: &'a mut HashMap<&'static str, Vec<(String, YankPayload)>>,
        table_yank_hooks: &'a mut HashMap<&'static str, YankSelectionHook>,
    ) -> Self {
        Self {
            active_pane: pane,
            active_region: pane.region_target_id().to_owned(),
            active_clip: None,
            seen_ids: HashSet::new(),
            controls,
            frame_errors,
            env: None,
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
        requested_content_scroll_entries: &'a mut Vec<(String, PaneId)>,
        table_row_order: &'a mut HashMap<&'static str, Vec<(String, YankPayload)>>,
        table_yank_hooks: &'a mut HashMap<&'static str, YankSelectionHook>,
        env: ShellRenderEnv<'a, Msg>,
    ) -> Self {
        Self {
            active_pane: pane,
            active_region: pane.region_target_id().to_owned(),
            active_clip: None,
            seen_ids: HashSet::new(),
            controls,
            frame_errors,
            env: Some(env),
            requested_vim_fields,
            requested_tables,
            requested_content_scrolls: None,
            requested_content_scroll_entries: Some(requested_content_scroll_entries),
            table_row_order,
            table_yank_hooks,
        }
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
        self.active_region = pane.region_target_id().to_owned();
        self.active_clip = None;
        let el = f(self);
        self.active_pane = prev_pane;
        self.active_region = prev_region;
        self.active_clip = prev_clip;
        el.map(|inner| {
            if let Some(env) = &self.env {
                SableElement::from_any(
                    probe_pane(&env.bounds_book, pane.region_target_id(), inner.into_any())
                        .into_any_element(),
                )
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

    pub fn scroll_area(
        &mut self,
        id: impl Into<String>,
        f: impl FnOnce(&mut Self) -> SableElement,
    ) -> SableElement {
        let id = id.into();
        let clip_id = content_clip_id(&id);
        let prev_clip = self.active_clip.replace(clip_id);
        let before_controls = self.controls.len();
        let child = f(self);
        self.active_clip = prev_clip;
        let has_inner_controls = self.controls.len() > before_controls;
        let scrolled = self.scroll_content(id.clone(), child);
        if has_inner_controls {
            return scrolled;
        }
        let ctrl_id = ControlId::new(format!("scroll:{id}"));
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            format!("Scroll {id}"),
            format!("scroll {id}").to_lowercase(),
            YankSpec::navigation_only(),
            TargetKind::ScrollRegion {
                scroll_id: id.clone(),
            },
            None,
        );
        let registered = self.emit_control(ctrl).is_some();
        if registered && let Some(env) = &self.env {
            let focused = env.focused_id == ctrl_id.as_str();
            SableElement::from_any(
                probe_target_fill(
                    &env.bounds_book,
                    ctrl_id.as_str(),
                    focused,
                    false,
                    env.app_cx,
                    scrolled.into_any(),
                )
                .into_any_element(),
            )
        } else {
            scrolled
        }
    }

    pub fn scroll_content(&mut self, id: impl Into<String>, child: SableElement) -> SableElement {
        let id = id.into();
        if let Some(scrolls) = self.requested_content_scrolls.as_deref_mut()
            && !scrolls.contains(&id)
        {
            scrolls.push(id.clone());
        }
        if let Some(entries) = self.requested_content_scroll_entries.as_deref_mut() {
            if let Some((_, pane)) = entries.iter_mut().find(|(existing, _)| existing == &id) {
                *pane = self.active_pane;
            } else {
                entries.push((id.clone(), self.active_pane));
            }
        }
        let Some(env) = self.env.as_mut() else {
            return child;
        };
        let clip_id = content_clip_id(&id);
        let sh = env.content_scrolls.entry(id.clone()).or_default().clone();
        let scroller = div()
            .id(SharedString::from(format!("sable-content-scroll-{id}")))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&sh)
            .child(child.into_any());
        let colors = env.app_cx.theme().colors.clone();
        let (cur_off, max_off) = (
            (-f32::from(sh.offset().y)).max(0.0),
            f32::from(sh.max_offset().y).abs(),
        );
        let clip_h = env
            .bounds_book
            .get_clip(&clip_id)
            .map(|r| r.h)
            .unwrap_or(320.0)
            .max(60.0);
        let mut row = div()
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
                    .h_full()
                    .overflow_hidden()
                    .child(probe_clip_only(&env.bounds_book, clip_id, scroller)),
            );
        if max_off > 1.0 {
            let content_h = (clip_h + max_off).max(clip_h);
            let thumb_h = ((clip_h / content_h) * clip_h).clamp(24.0, clip_h);
            let track_travel = (clip_h - thumb_h).max(0.0);
            let thumb_top = (cur_off / max_off).clamp(0.0, 1.0) * track_travel;
            row = row.child(
                div()
                    .w(px(6.0))
                    .h_full()
                    .flex_shrink_0()
                    .bg(colors.bg_sunken)
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .left(px(1.0))
                            .right(px(1.0))
                            .top(px(thumb_top))
                            .h(px(thumb_h))
                            .rounded(px(3.0))
                            .bg(colors.accent),
                    ),
            );
        }
        SableElement::from_any(row.into_any_element())
    }

    pub fn focused_id(&self) -> &str {
        self.env
            .as_ref()
            .map(|e| e.focused_id.as_str())
            .unwrap_or("")
    }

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
        let q = env.search_query.trim();
        !q.is_empty() && sable_match(haystack, q).is_some()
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

    fn emit_control(&mut self, ctrl: RegisteredControl<Msg>) -> Option<ControlId> {
        if let Some(payload) = ctrl.yank.as_payload()
            && !payload.is_non_empty()
        {
            self.frame_errors
                .push(FrameError::EmptyYankPayload(ctrl.id.to_string()));
            return None;
        }
        if !self.seen_ids.insert(ctrl.id.as_str().to_owned()) {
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
        RegisteredControl {
            id,
            pane: self.active_pane,
            region: self.active_region.clone(),
            scroll_clip: self.active_clip.clone(),
            label,
            search_haystack: haystack,
            yank,
            kind,
            on_activate,
            on_vim_commit: None,
            on_row_move: None,
            on_row_delete: None,
            table_id: None,
            table_row_key: None,
            table_cell_yanks: Vec::new(),
            table_col_key: None,
            table_inline_edit: None,
        }
    }

    fn render_button_el(&self, id: &str, label: &str, style: ButtonStyle, msg: Msg) -> AnyElement {
        let mut btn =
            SableButton::new(SharedString::from(id.to_owned()), label.to_owned()).style(style);
        if let Some(env) = &self.env {
            let disp = env.dispatcher.clone();
            let set_f = env.set_focus.clone();
            let id_s = id.to_owned();
            btn = btn.on_click(move |_, win, cx| {
                set_f(id_s.clone(), cx);
                disp(msg.clone(), win, cx);
            });
        }
        btn.into_any_element()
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
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = label.to_lowercase();
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            label.clone(),
            hay.clone(),
            YankSpec::payload(yank),
            TargetKind::Action,
            Some(on_activate.clone()),
        );
        match self.emit_control(ctrl) {
            Some(_) => {
                let el = self.render_button_el(ctrl_id.as_str(), &label, style, on_activate);
                self.wrap_probed(ctrl_id.as_str(), &hay, el)
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

    /// Pure side-effect trigger with explicit `Option<YankPayload>` (`None` tracked in `non_yankable_actions`).
    pub fn action_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        yank: Option<YankPayload>,
        on_activate: Msg,
    ) -> SableElement {
        self.styled_action_button(id, label, ButtonStyle::Secondary, yank, on_activate)
    }

    pub fn styled_action_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        style: ButtonStyle,
        yank: Option<YankPayload>,
        on_activate: Msg,
    ) -> SableElement {
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = label.to_lowercase();
        let spec = match yank {
            Some(p) => YankSpec::payload(p),
            None => YankSpec::action_no_yank(),
        };
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            label.clone(),
            hay.clone(),
            spec,
            TargetKind::Action,
            Some(on_activate.clone()),
        );
        match self.emit_control(ctrl) {
            Some(_) => {
                let el = self.render_button_el(ctrl_id.as_str(), &label, style, on_activate);
                self.wrap_probed(ctrl_id.as_str(), &hay, el)
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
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
                self.wrap_probed(ctrl_id.as_str(), &hay, sw.into_any_element())
            }
            None => SableElement::text(format!("[FRAME-ERR: {ctrl_id}]")),
        }
    }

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

        for &(opt_key, opt_label) in options {
            let full_id = format!("{group_id}:{opt_key}");
            let ctrl_id = ControlId::new(full_id);
            let hay = format!("{group_label} {opt_label} {opt_key}").to_lowercase();
            let msg = (on_sel_rc)(opt_key.to_owned());
            let ctrl = self.blank_control(
                ctrl_id.clone(),
                opt_label.to_owned(),
                hay.clone(),
                YankSpec::payload(YankPayload::inline(opt_key)),
                TargetKind::Choice,
                Some(msg.clone()),
            );
            let is_sel = opt_key == selected;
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
                        if is_sel {
                            pill = pill
                                .bg(colors.accent.alpha(0.22))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg_strong);
                        } else {
                            pill = pill.text_color(colors.fg_muted);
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
                .bg(colors.bg_deep)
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

        for &(opt_key, opt_label) in options {
            let full_id = format!("{group_id}:{opt_key}");
            let ctrl_id = ControlId::new(full_id);
            let hay = format!("{group_label} {opt_label} {opt_key}").to_lowercase();
            let msg = (on_sel_rc)(opt_key.to_owned());
            let ctrl = self.blank_control(
                ctrl_id.clone(),
                opt_label.to_owned(),
                hay.clone(),
                YankSpec::payload(YankPayload::inline(opt_key)),
                TargetKind::Choice,
                Some(msg.clone()),
            );
            let is_sel = opt_key == selected;
            let item_el = match self.emit_control(ctrl) {
                Some(_) => {
                    let el = if let Some(env) = &self.env {
                        let colors = env.app_cx.theme().colors.clone();
                        let disp = env.dispatcher.clone();
                        let set_f = env.set_focus.clone();
                        let id_s = ctrl_id.as_str().to_owned();
                        let mut dot = div()
                            .w(px(13.0))
                            .h(px(13.0))
                            .rounded_full()
                            .flex_shrink_0()
                            .border_1()
                            .border_color(if is_sel {
                                colors.accent
                            } else {
                                colors.fg_muted
                            })
                            .flex()
                            .items_center()
                            .justify_center();
                        if is_sel {
                            dot = dot.child(
                                div().w(px(7.0)).h(px(7.0)).rounded_full().bg(colors.accent),
                            );
                        }
                        let mut opt = div()
                            .id(SharedString::from(format!("sable-rad-{id_s}")))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(if is_sel {
                                colors.accent.alpha(0.14)
                            } else {
                                colors.bg_deep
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
                                    .text_size(px(12.0))
                                    .whitespace_nowrap()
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
            row = row.child(item);
        }
        SableElement(row.into_any_element())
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
        let ctrl = self.blank_control(
            ctrl_id.clone(),
            display.clone(),
            hay.clone(),
            YankSpec::payload(yank),
            TargetKind::Action,
            Some(on_open.clone()),
        );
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
                        .bg(colors.bg_deep)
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

    /// Embedded `vim-engine-rs` field owned by `ModalShell` with sole paint-phase IME routing.
    pub fn vim_field(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: &str,
        multiline: bool,
        on_commit: impl Fn(String) -> Msg + 'static,
    ) -> SableElement {
        let label = label.into();
        let ctrl_id = ControlId::new(id);
        let hay = format!("{label} {value}").to_lowercase();
        self.requested_vim_fields
            .push((ctrl_id.as_str().to_owned(), value.to_owned(), multiline));
        let yank_text = if value.trim().is_empty() {
            label.clone()
        } else {
            value.to_owned()
        };
        let mut ctrl = self.blank_control(
            ctrl_id.clone(),
            label,
            hay.clone(),
            YankSpec::payload(YankPayload::inline(yank_text)),
            TargetKind::VimField { multiline },
            None,
        );
        ctrl.on_vim_commit = Some(Rc::new(on_commit));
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
                    .ui_focused(focused)
                    .show_entry_hint(env.mode.is_quiescent())
                    .ime_focus(env.focus_handle.clone())
                    .on_mouse_down(move |ev, _, cx| {
                        click_cb(id_s.clone(), ev.position, cx);
                    });
                    let wrapped = div()
                        .flex_1()
                        .min_w(px(160.0))
                        .child(vim)
                        .into_any_element();
                    self.wrap_probed(ctrl_id.as_str(), &hay, wrapped)
                } else if self.env.is_some() {
                    let placeholder = div()
                        .flex_1()
                        .min_w(px(160.0))
                        .min_h(px(28.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .child(value.to_owned())
                        .into_any_element();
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
                                .bg(colors.bg_deep)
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

    /// Reorderable & deletable row item (e.g. Env Var list: `J`/`K` move, `dd` delete, `RET` load).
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
                        .bg(colors.bg_deep)
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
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
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(colors.fg_muted)
                                .child("RET load · J/K move · dd delete"),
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
                        &row.yank_item().status_summary(),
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
    /// `c` cell mode, inline `VimInput` cell editing, `/` search, `:filter`, `:sort`, and view-order `yy`!
    /// Native flex-fill sticky-header modal table: single aligned sortable header row,
    /// full-row focus + visual range highlighting, proportional vertical scrollbar thumb,
    /// and live scroll position footer (showing exact remaining rows above/below).
    pub fn table<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> SableElement {
        let table_id = spec.id;
        self.requested_tables.push(table_id);
        let clip_id = format!("clip:table:{table_id}");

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
        let visible_rows: Vec<T> = view_indices.iter().map(|&i| rows[i].clone()).collect();

        // Record exact sorted + filtered view order for shell-side view-order SelectionSet yanks!
        let ordered_yanks: Vec<(String, YankPayload)> = visible_rows
            .iter()
            .map(|r| (r.item_key().to_string(), r.yank_item()))
            .collect();
        self.table_row_order.insert(table_id, ordered_yanks);
        let rows_for_yank = visible_rows.clone();
        self.table_yank_hooks.insert(
            table_id,
            Rc::new(move |keys: &[String]| {
                let selected: Vec<&T> = rows_for_yank
                    .iter()
                    .filter(|r| keys.iter().any(|k| k == &r.item_key().to_string()))
                    .collect();
                (!selected.is_empty()).then(|| T::yank_selection(&selected))
            }),
        );

        struct HeaderCell {
            tid: Option<String>,
            label: String,
            width_px: Option<f32>,
            col_key: Option<&'static str>,
        }
        // Register sortable column headers (aligned 1-to-1 with data columns below!)
        let mut header_cells: Vec<HeaderCell> = Vec::with_capacity(spec.columns.len());
        for col in &spec.columns {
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

        // Register ALL filter-visible rows logically (preserving off-screen /, n/N, V, G!)
        let on_act_rc: Rc<dyn Fn(&T) -> Msg> = Rc::new(on_row_activate);
        for (idx, row) in visible_rows.iter().enumerate() {
            let key = row.item_key().to_string();
            let row_tid = format!("{table_id}:row:{key}");
            let hay = row.search_haystack();
            let cell_yanks: Vec<String> = spec.columns.iter().map(|c| (c.cell_yank)(row)).collect();
            let inline_edit = spec.columns.iter().find_map(|c| {
                let ed = c.inline_edit.as_ref()?;
                let row_clone = row.clone();
                let on_c = ed.on_commit;
                Some((
                    (ed.read)(row),
                    Rc::new(move |next: String| (on_c)(&row_clone, next))
                        as Rc<dyn Fn(String) -> Msg>,
                ))
            });
            let mut ctrl = self.blank_control(
                ControlId::new(row_tid),
                key.clone(),
                hay,
                YankSpec::payload(row.yank_item()),
                TargetKind::CollectionRow { index: idx },
                Some((on_act_rc)(row)),
            );
            ctrl.scroll_clip = Some(clip_id.clone());
            ctrl.table_id = Some(table_id);
            ctrl.table_row_key = Some(key);
            ctrl.table_cell_yanks = cell_yanks;
            ctrl.table_inline_edit = inline_edit;
            let _ = self.emit_control(ctrl);
        }

        let Some(env) = &self.env else {
            return SableElement::text(format!("Table {table_id} ({} rows)", visible_rows.len()));
        };

        let colors = env.app_cx.theme().colors.clone();
        let mono = env.app_cx.theme().metrics.font_mono.clone();
        let visible_keys: Vec<String> = visible_rows
            .iter()
            .map(|r| r.item_key().to_string())
            .collect();
        let persisted_set: HashSet<String> = env
            .table_selections
            .get(table_id)
            .map(|s| s.visible_marked(&visible_keys))
            .unwrap_or_default()
            .into_iter()
            .collect();
        let sel_count = persisted_set.len();
        let vis_count = env.visual_ids.len();

        // 1. Sticky aligned column header row (outside scroll clip, exact column widths!)
        let mut header_row = div()
            .w_full()
            .px(px(10.0))
            .py(px(6.0))
            .rounded_t(px(5.0))
            .bg(colors.bg_sunken)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(20.0))
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(colors.fg_muted)
                    .child("☐"),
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
                    .child(lbl.clone());
                probe_target(&env.bounds_book, tid, focused, false, env.app_cx, btn)
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.fg_muted)
                    .whitespace_nowrap()
                    .child(lbl)
                    .into_any_element()
            };
            let cell = match width_opt {
                Some(w) => div().w(px(w)).flex_shrink_0().child(base),
                None => div().flex_1().min_w_0().child(base),
            };
            header_row = header_row.child(cell);
        }
        // Reserve space matching the right-edge scrollbar track
        header_row = header_row.child(div().w(px(8.0)).flex_shrink_0());

        // 2. Build data rows with full-row focus ring, distinct UiVisual band & pixel-aligned columns
        let mut rows_col = div().w_full().flex().flex_col();
        let container_static: &'static str = match self.active_region.as_str() {
            "region:bottom" => "region:bottom",
            "region:inspector" => "region:inspector",
            "region:sidebar" => "region:sidebar",
            _ => "region:main",
        };
        let editing_row = env
            .editing_cell
            .as_ref()
            .filter(|(tid, _)| *tid == table_id)
            .map(|(_, rk)| rk.clone());

        let mut first_vis_idx: Option<usize> = None;
        let mut last_vis_idx: Option<usize> = None;
        let mut focused_row_idx: Option<usize> = None;

        for (row_idx, item) in visible_rows.iter().enumerate() {
            let key = item.item_key().to_string();
            let row_tid = format!("{table_id}:row:{key}");
            let is_focused = env.focused_id == row_tid;
            if is_focused {
                focused_row_idx = Some(row_idx);
            }
            if env.bounds_book.is_visible(&row_tid) {
                if first_vis_idx.is_none() {
                    first_vis_idx = Some(row_idx);
                }
                last_vis_idx = Some(row_idx);
            }
            let is_visual = env.visual_ids.contains(&key);
            let is_marked = persisted_set.contains(&key);
            let is_hit = !env.search_query.trim().is_empty()
                && sable_match(&item.search_haystack(), env.search_query.trim()).is_some();

            let set_f = env.set_focus.clone();
            let click_tid = row_tid.clone();
            let mut row_div = div()
                .id(SharedString::from(format!("sable-r-{table_id}-{key}")))
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .on_click(move |_, _, cx| set_f(click_tid.clone(), cx));

            if is_visual {
                row_div = row_div
                    .bg(colors.accent.alpha(0.24))
                    .border_l_2()
                    .border_color(colors.accent);
            } else if is_marked {
                row_div = row_div
                    .bg(colors.accent.alpha(0.14))
                    .border_l_2()
                    .border_color(colors.accent);
            } else if is_focused {
                row_div = row_div.bg(colors.surface);
            } else if row_idx % 2 == 1 {
                row_div = row_div.bg(colors.surface.alpha(0.35));
            }

            // Checkbox indicator
            row_div = row_div.child(
                div()
                    .w(px(20.0))
                    .flex_shrink_0()
                    .font_family(mono.clone())
                    .text_size(px(12.0))
                    .text_color(if is_visual || is_marked {
                        colors.accent
                    } else {
                        colors.fg_muted
                    })
                    .child(if is_visual || is_marked { "☑" } else { "☐" }),
            );

            for (col_idx, col) in spec.columns.iter().enumerate() {
                let has_inline_edit = col.inline_edit.is_some();
                let cell_inner = if has_inline_edit && editing_row.as_deref() == Some(key.as_str())
                {
                    div()
                        .w_full()
                        .child(
                            VimInput::new("sable-inline-cell-vim", env.cell_editor.clone())
                                .ui_focused(true)
                                .ime_focus(env.focus_handle.clone()),
                        )
                        .into_any_element()
                } else {
                    let base_el = match col.cell_render {
                        Some(rf) => (rf)(item).into_any(),
                        None => div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.0))
                            .text_color(if col_idx == 0 {
                                colors.fg_strong
                            } else {
                                colors.fg
                            })
                            .child((col.cell_yank)(item))
                            .into_any_element(),
                    };
                    if env.cell_col == Some(col_idx) && is_focused {
                        div()
                            .w_full()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(colors.accent)
                            .bg(colors.accent.alpha(0.22))
                            .child(base_el)
                            .into_any_element()
                    } else {
                        base_el
                    }
                };
                let cell_wrap = match col.width_px {
                    Some(w) => div()
                        .w(px(w))
                        .flex_shrink_0()
                        .overflow_hidden()
                        .child(cell_inner),
                    None => div().flex_1().min_w_0().overflow_hidden().child(cell_inner),
                };
                row_div = row_div.child(cell_wrap);
            }

            let probed_row = probe_row_target(
                &env.bounds_book,
                row_tid,
                RowProbeOpts {
                    container_id: container_static,
                    clip_id: Some(clip_id.clone()),
                    focused: is_focused && env.cell_col.is_none(),
                    search_hit: is_hit,
                },
                env.app_cx,
                row_div,
            );
            rows_col = rows_col.child(probed_row);
        }

        // 3. Scroll viewport + proportional vertical scrollbar thumb
        let scroll_handle = env.table_scrolls.get(table_id);
        let mut scroll_div = div()
            .id(SharedString::from(format!("{table_id}-scroll")))
            .flex_1()
            .min_h_0()
            .h_full()
            .overflow_y_scroll()
            .child(rows_col);
        if let Some(sh) = scroll_handle {
            scroll_div = scroll_div.track_scroll(sh);
        }

        let total = visible_rows.len();
        let (first_v, last_v) = match (first_vis_idx, last_vis_idx) {
            (Some(a), Some(b)) => (a, b),
            _ => (0, total.saturating_sub(1)),
        };
        let above = first_v;
        let below = total.saturating_sub(last_v + 1);
        let (cur_off, max_off) = scroll_handle
            .map(|sh| {
                (
                    (-f32::from(sh.offset().y)).max(0.0),
                    f32::from(sh.max_offset().y).abs(),
                )
            })
            .unwrap_or((0.0, 0.0));
        let clip_h = env
            .bounds_book
            .get_clip(&clip_id)
            .map(|r| r.h)
            .unwrap_or(320.0)
            .max(60.0);
        let scrollable = max_off > 1.0 || above > 0 || below > 0;
        let content_h = (clip_h + max_off).max(clip_h);
        let thumb_h = ((clip_h / content_h) * clip_h).clamp(24.0, clip_h);
        let track_travel = (clip_h - thumb_h).max(0.0);
        let thumb_top = if max_off > 0.5 {
            (cur_off / max_off).clamp(0.0, 1.0) * track_travel
        } else {
            0.0
        };

        let scrollbar = if scrollable {
            div()
                .w(px(6.0))
                .h_full()
                .flex_shrink_0()
                .bg(colors.bg_sunken)
                .relative()
                .child(
                    div()
                        .absolute()
                        .left(px(1.0))
                        .right(px(1.0))
                        .top(px(thumb_top))
                        .h(px(thumb_h))
                        .rounded(px(3.0))
                        .bg(colors.accent),
                )
        } else {
            div().w(px(6.0)).h_full().flex_shrink_0()
        };

        let viewport_row = div()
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
                    .h_full()
                    .overflow_hidden()
                    .child(probe_clip_only(&env.bounds_book, clip_id, scroll_div)),
            )
            .child(scrollbar);

        // 4. Selection / Visual banner + Live Scroll Position Footer
        let mut body = div().flex_1().min_h_0().w_full().flex().flex_col();
        if vis_count > 0 {
            body = body.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(colors.accent.alpha(0.24))
                    .border_b_1()
                    .border_color(colors.accent)
                    .font_family(mono.clone())
                    .text_size(px(11.0))
                    .text_color(colors.fg_strong)
                    .child(format!(
                        "VISUAL: {vis_count} row(s) — j/k/G extend · RET keep selection · y yank · d archive · Esc cancel"
                    )),
            );
        } else if sel_count > 0 {
            body = body.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(colors.accent.alpha(0.14))
                    .border_b_1()
                    .border_color(colors.accent)
                    .font_family(mono.clone())
                    .text_size(px(11.0))
                    .text_color(colors.fg_strong)
                    .child(format!(
                        "SELECTED: {sel_count} row(s) — actions & yy apply to selection · Esc clear"
                    )),
            );
        }

        let scroll_footer = {
            let row_pos = focused_row_idx.map(|i| i + 1).unwrap_or(0);
            let range_str = if total == 0 {
                "0 rows".to_owned()
            } else {
                format!(
                    "Row {row_pos}/{total} · Showing {}–{} of {total}",
                    first_v + 1,
                    (last_v + 1).min(total)
                )
            };
            let mut left = div().flex().flex_row().items_center().gap(px(8.0)).child(
                div()
                    .font_family(mono.clone())
                    .text_size(px(10.5))
                    .text_color(colors.fg_muted)
                    .child(range_str),
            );
            if above > 0 {
                left = left.child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(colors.surface)
                        .font_family(mono.clone())
                        .text_size(px(10.0))
                        .text_color(colors.fg_muted)
                        .child(format!("↑ {above} above")),
                );
            }
            if below > 0 {
                left = left.child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(colors.accent.alpha(0.20))
                        .border_1()
                        .border_color(colors.accent)
                        .font_family(mono.clone())
                        .text_size(px(10.0))
                        .text_color(colors.fg_strong)
                        .child(format!("↓ {below} more · j / C-d / G")),
                );
            }
            div()
                .w_full()
                .px(px(10.0))
                .py(px(5.0))
                .rounded_b(px(5.0))
                .bg(colors.bg_sunken)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(left)
                .child(
                    div()
                        .font_family(mono)
                        .text_size(px(10.0))
                        .text_color(colors.fg_muted)
                        .child("V+RET select · c+e inline edit · yy yank · / search"),
                )
        };

        body = body
            .child(header_row)
            .child(viewport_row)
            .child(scroll_footer);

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
        let q = query.trim();
        if q.is_empty() {
            return self.entries.iter().map(|e| (e, Vec::new())).collect();
        }
        self.entries
            .iter()
            .filter_map(|e| Some((e, sable_match(&e.search_haystack, q)?)))
            .collect()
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
    Choice {
        id: String,
        label: String,
        selected: String,
        choices: Vec<(String, Msg)>,
    },
}

impl<Msg> ConfirmOption<Msg> {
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
    pub on_dismiss: Msg,
    pub render_body: ModalBodyBuilder<Msg>,
}

impl<Msg: Clone + 'static> CustomModalSpec<Msg> {
    pub fn new(
        title: impl Into<String>,
        on_dismiss: Msg,
        render_body: impl Fn(&mut UiFrame<'_, Msg>) -> SableElement + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            width_px: 560.0,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapError {
    ReservedUniversalKey(char),
    DuplicateLocalKey(char),
}

impl Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReservedUniversalKey(ch) => write!(
                f,
                "[KEYMAP-RESERVED] key `{ch}` is reserved inside the `,` prefix — bind a non-reserved domain key"
            ),
            Self::DuplicateLocalKey(ch) => write!(
                f,
                "[KEYMAP-DUP] localleader key `, {ch}` is already bound on this screen — pick a distinct key"
            ),
        }
    }
}

/// Keys reserved inside the `,` localleader prefix:
/// `?` opens localleader help, `q` cancels prefix, `' '`/`:`/`/` pivot to universal leader/ex/search.
const RESERVED_LOCALLEADER_KEYS: &[char] = &[' ', ':', '/', '?', 'q'];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalBinding<Msg> {
    pub key: char,
    pub label: &'static str,
    pub msg: Msg,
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

    pub fn bind(
        &mut self,
        key: char,
        label: &'static str,
        msg: Msg,
    ) -> Result<&mut Self, KeymapError> {
        if RESERVED_LOCALLEADER_KEYS.contains(&key) {
            return Err(KeymapError::ReservedUniversalKey(key));
        }
        if self.bindings.iter().any(|b| b.key == key) {
            return Err(KeymapError::DuplicateLocalKey(key));
        }
        self.bindings.push(LocalBinding { key, label, msg });
        Ok(self)
    }

    pub fn lookup(&self, key: char) -> Option<&LocalBinding<Msg>> {
        self.bindings.iter().find(|b| b.key == key)
    }

    pub fn entries(&self) -> &[LocalBinding<Msg>] {
        &self.bindings
    }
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
    ClearSelection(&'static str),
    SetTableFilter(&'static str, String),
    EnterVimField(String),
    SetBottomVisible(bool),
    Yank(YankPayload),
    OpenUrl(String),
    ReadClipboardImage(fn(Option<ClipboardImage>) -> Msg),
    Status(String),
}

#[derive(Default)]
pub struct ShellCtx<S, Msg: Clone + 'static> {
    effects: Vec<ShellEffect<S, Msg>>,
    selections: HashMap<&'static str, Vec<String>>,
    focused_id: String,
    window_active: bool,
}

impl<S, Msg: Clone + 'static> ShellCtx<S, Msg> {
    pub fn new() -> Self {
        Self {
            effects: Vec::new(),
            selections: HashMap::new(),
            focused_id: String::new(),
            window_active: true,
        }
    }

    pub(crate) fn with_snapshot(
        selections: HashMap<&'static str, Vec<String>>,
        focused_id: String,
        window_active: bool,
    ) -> Self {
        Self {
            effects: Vec::new(),
            selections,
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

    pub fn selected_keys(&self, table_id: &'static str) -> &[String] {
        self.selections
            .get(table_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn switch_screen(&mut self, screen: S) {
        self.effects.push(ShellEffect::SwitchScreen(screen));
    }

    pub fn push_overlay(&mut self, id: OverlayId, spec: OverlaySpec<Msg>) {
        self.effects.push(ShellEffect::PushOverlay(id, spec));
    }

    pub fn replace_overlay(&mut self, id: OverlayId, spec: OverlaySpec<Msg>) {
        self.effects.push(ShellEffect::ReplaceOverlay(id, spec));
    }

    pub fn close_overlay(&mut self, id: OverlayId) {
        self.effects.push(ShellEffect::CloseOverlay(id));
    }

    pub fn clear_selection(&mut self, table_id: &'static str) {
        self.effects.push(ShellEffect::ClearSelection(table_id));
    }

    pub fn set_table_filter(&mut self, table_id: &'static str, query: impl Into<String>) {
        self.effects
            .push(ShellEffect::SetTableFilter(table_id, query.into()));
    }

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
    fn ex_commands(&self) -> Vec<ExCommandSpec<Self::Msg>> {
        Vec::new()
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

    fn default_focus(&self, _screen: Self::Screen) -> Option<&'static str> {
        None
    }

    fn on_delete_selected(&self, _table_id: &'static str, _keys: &[String]) -> Option<Self::Msg> {
        None
    }

    fn on_delete_control(&self, _control_id: &str) -> Option<Self::Msg> {
        None
    }

    fn on_undo(&self) -> Option<Self::Msg> {
        None
    }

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

#[derive(Clone, Debug, Serialize)]
pub struct ShellObservation {
    pub screen_id: String,
    pub mode_kind: String,
    pub mode_badge: String,
    pub active_pane: PaneId,
    pub focused_id: String,
    pub editing_cell_row: Option<String>,
    pub focused_bounds: Option<Rect2D>,
    pub gpui_shell_focused: bool,
    pub bounds_missing_targets: Vec<String>,
    pub frame_errors: Vec<String>,
    pub overlay_stack: Vec<String>,
    pub visual_range: Vec<String>,
    pub selection_counts: BTreeMap<String, usize>,
    pub table_scroll_status: BTreeMap<String, TableScrollInfo>,
    pub content_scroll: BTreeMap<String, ContentScrollInfo>,
    pub non_yankable_actions: Vec<String>,
    pub splits: SplitLayout,
    pub sidebar_visible: bool,
    pub aside_visible: bool,
    pub bottom_split_visible: bool,
    pub theme: String,
    pub active_hints: HashMap<String, String>,
    pub active_hints_count: usize,
    pub visible_targets: Vec<String>,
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
            ButtonStyle, CaptureBinding, CaptureError, CaptureKey, CaptureObservation, CaptureSpec,
            ClipboardImage, Closed, CodeBlockOptions, ConfirmOption, ConfirmSpec,
            ContentScrollInfo, ControlId, CustomModalSpec, DrawerField, DrawerSpec,
            EditableRowActions, Emitter, ExCommandSpec, FrameError, InlineCellEdit, KeymapError,
            LocalBinding, LocalKeymap, ModalApp, ModalItem, OverlayId, OverlaySpec, PickerEntry,
            PickerSpec, SableElement, SableTone, ScreenSpec, ShellCtx, ShellEffect,
            ShellObservation, Subscription, TableColumn, TableScrollInfo, TableSpec, UiFrame,
            YankFormat, YankPayload, YankSpec, code_gutter_digits, code_gutter_width_px,
            format_bounded_digest, is_line_marked,
        },
        shell::{PaneId, SelectionSet, SortDir, SplitAxis, SplitLayout, SplitSlot},
    };
}
