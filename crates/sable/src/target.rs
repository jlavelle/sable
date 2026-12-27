use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use crate::scale::{logical, px};
use crate::theme::{FontSize, ThemeExt as _};
use gpui::{
    App, Bounds, Div, FontWeight, IntoElement, ParentElement, Pixels, RenderOnce, ScrollHandle,
    SharedString, Size, Styled, Window, canvas, deferred, div,
};

use sable_core::{
    core::{HintAction, HintSession, Rect2D},
    shell::is_rect_visible_in_clip,
};

pub use sable_core::shell::PaneId;

/// Current logical bounds of a named block and the area its ancestors allow
/// it to paint into. The block may be taller than that area.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct RegionObservation {
    pub bounds: Rect2D,
    /// Intersection of the viewport, inherited paint mask and scroll clip.
    /// Missing or disjoint clips leave no drawable area.
    pub clip: Option<Rect2D>,
    /// The whole nonempty block fits, allowing half a logical pixel for rounding.
    /// This says nothing about the glyphs or truncation inside it.
    pub fully_visible: bool,
}

struct RecordedBounds {
    rect: Rect2D,
    // A link that wraps covers several lines. Its tag belongs at the first.
    anchor: Rect2D,
    lines: Vec<Rect2D>,
    epoch: u64,
    mask: Option<Rect2D>,
    clip_id: Option<String>,
}

#[derive(Default)]
struct BoundsInner {
    render_epoch: u64,
    painted_epoch: u64,
    rects: HashMap<String, RecordedBounds>,
    // Control IDs are app-defined. Even a control named `feedback:live`
    // must coexist with a region named `live`, in either paint order.
    regions: HashMap<String, RecordedBounds>,
    clips: HashMap<String, (Rect2D, u64)>,
    scrolls: HashMap<String, f32>,
    clip_parents: HashMap<String, Rc<str>>,
    viewport: Rect2D,
}

#[derive(Clone, Default)]
pub struct BoundsBook {
    pub(crate) text: crate::modal_shell::selection::TextBook,
    inner: Rc<RefCell<BoundsInner>>,
}

impl BoundsInner {
    // The original public bounds API also accepts feedback IDs.
    fn lookup(&self, id: &str, epoch: u64) -> Option<&RecordedBounds> {
        self.rects
            .get(id)
            .filter(|r| r.epoch == epoch)
            .or_else(|| self.regions.get(id).filter(|r| r.epoch == epoch))
    }

    fn clip_chain<'a>(&'a self, first: Option<&'a str>) -> impl Iterator<Item = &'a str> {
        std::iter::successors(first, |id| Some(self.clip_parents.get(*id)?.as_ref()))
    }

    fn measure(&self, record: &RecordedBounds, epoch: u64) -> Option<RegionObservation> {
        if record.epoch != epoch {
            return None;
        }
        let bounds = record.rect;
        let mut clip = Some(self.viewport);
        if let Some(mask) = record.mask {
            clip = clip.and_then(|c| c.intersection(mask));
        }
        for id in self.clip_chain(record.clip_id.as_deref()) {
            clip = clip.and_then(|c| {
                let &(area, clip_epoch) = self.clips.get(id)?;
                (clip_epoch == epoch).then_some(())?;
                c.intersection(area)
            });
        }
        let fully_visible = clip.is_some_and(|c| {
            bounds.intersection(c).is_some()
                && bounds.x >= c.x - 0.5
                && bounds.y >= c.y - 0.5
                && bounds.right() <= c.right() + 0.5
                && bounds.bottom() <= c.bottom() + 0.5
        });
        Some(RegionObservation {
            bounds,
            clip,
            fully_visible,
        })
    }
}

impl BoundsBook {
    pub fn new() -> Self {
        Self {
            text: Default::default(),
            inner: Rc::new(RefCell::new(BoundsInner {
                render_epoch: 0,
                painted_epoch: 0,
                rects: HashMap::new(),
                regions: HashMap::new(),
                clips: HashMap::new(),
                scrolls: HashMap::new(),
                clip_parents: HashMap::new(),
                viewport: Rect2D::new(0.0, 0.0, 1240.0, 800.0),
            })),
        }
    }

    /// Starts a new render frame epoch and evicts stale bounds older than the previous frame.
    pub fn begin_frame(&self) -> u64 {
        self.text.clear();
        let mut guard = self.inner.borrow_mut();
        guard.render_epoch = guard.render_epoch.saturating_add(1);
        let min_keep = guard.render_epoch.saturating_sub(1);
        guard.rects.retain(|_, record| record.epoch >= min_keep);
        guard.regions.retain(|_, record| record.epoch >= min_keep);
        guard.clips.retain(|_, (_, ep)| *ep >= min_keep);
        guard.render_epoch
    }

    pub fn render_epoch(&self) -> u64 {
        self.inner.borrow().render_epoch
    }

    pub fn record_viewport(&self, size: Size<Pixels>) {
        let w = logical(size.width).max(1.);
        let h = logical(size.height).max(1.);
        self.inner.borrow_mut().viewport = Rect2D::new(0.0, 0.0, w, h);
    }

    pub fn viewport(&self) -> Rect2D {
        self.inner.borrow().viewport
    }

    pub fn record_clip(&self, clip_id: &str, bounds: Bounds<Pixels>) {
        let rect = Rect2D::new(
            logical(bounds.origin.x),
            logical(bounds.origin.y),
            logical(bounds.size.width),
            logical(bounds.size.height),
        );
        let mut guard = self.inner.borrow_mut();
        let ep = guard.render_epoch;
        guard.painted_epoch = ep;
        guard.clips.insert(clip_id.to_owned(), (rect, ep));
    }

    pub(crate) fn nest_clip(&self, clip_id: &str, parent: Option<&str>) {
        let mut guard = self.inner.borrow_mut();
        match parent.filter(|parent| *parent != clip_id) {
            Some(parent) => guard.clip_parents.insert(clip_id.to_owned(), parent.into()),
            None => guard.clip_parents.remove(clip_id),
        };
    }

    /// The innermost clip that hides a target, or its own when none does.
    pub(crate) fn hiding_clip(&self, id: &str) -> Option<String> {
        let guard = self.inner.borrow();
        let record = guard.lookup(id, guard.painted_epoch)?;
        guard
            .clip_chain(record.clip_id.as_deref())
            .find(|clip| {
                guard.clips.get(*clip).is_some_and(|&(area, epoch)| {
                    epoch == guard.painted_epoch && !is_rect_visible_in_clip(record.rect, area)
                })
            })
            .or(record.clip_id.as_deref())
            .map(str::to_owned)
    }

    pub(crate) fn is_clipped_by(&self, inner: Option<&str>, outer: &str) -> bool {
        self.inner
            .borrow()
            .clip_chain(inner)
            .any(|clip| clip == outer)
    }

    /// How far the areas around a clip had scrolled when it was painted.
    pub(crate) fn scrolled_around(&self, clip_id: &str) -> f32 {
        let guard = self.inner.borrow();
        guard
            .clip_chain(guard.clip_parents.get(clip_id).map(Rc::as_ref))
            .filter_map(|clip| guard.scrolls.get(clip))
            .sum()
    }

    pub(crate) fn clip_parent(&self, clip_id: &str) -> Option<Rc<str>> {
        self.inner.borrow().clip_parents.get(clip_id).cloned()
    }

    /// How far a clip has scrolled since its contents were measured.
    pub(crate) fn scrolled_since_paint(&self, clip_id: &str, handle: &ScrollHandle) -> f32 {
        let y = logical(handle.offset().y);
        let painted = self.inner.borrow().scrolls.get(clip_id).copied();
        y - painted.unwrap_or(y)
    }

    pub fn get_clip(&self, clip_id: &str) -> Option<Rect2D> {
        let guard = self.inner.borrow();
        let active = guard.painted_epoch;
        guard
            .clips
            .get(clip_id)
            .and_then(|&(r, ep)| (ep == active).then_some(r))
    }

    pub fn target_clip_id(&self, target_id: &str) -> Option<String> {
        let guard = self.inner.borrow();
        guard
            .lookup(target_id, guard.painted_epoch)?
            .clip_id
            .clone()
    }

    pub(crate) fn region_clip_id(&self, id: &str) -> Option<String> {
        let guard = self.inner.borrow();
        let entry = guard.regions.get(id)?;
        (entry.epoch == guard.painted_epoch).then_some(())?;
        entry.clip_id.clone()
    }

    pub fn record(&self, id: &str, bounds: Bounds<Pixels>) {
        self.record_clipped(id, bounds, None);
    }

    pub fn record_clipped(&self, id: &str, bounds: Bounds<Pixels>, clip_id: Option<&str>) {
        self.record_probe(id, bounds, None, clip_id, None, false);
    }

    pub fn record_spanning_row(
        &self,
        id: &str,
        cell_bounds: Bounds<Pixels>,
        container_id: &str,
        clip_id: Option<&str>,
    ) {
        self.record_probe(id, cell_bounds, Some(container_id), clip_id, None, false);
    }

    fn record_probe(
        &self,
        id: &str,
        bounds: Bounds<Pixels>,
        container: Option<&str>,
        clip_id: Option<&str>,
        mask: Option<Bounds<Pixels>>,
        named_region: bool,
    ) {
        let mut guard = self.inner.borrow_mut();
        let epoch = guard.render_epoch;
        guard.painted_epoch = epoch;
        let rect_of = |b: Bounds<Pixels>| {
            Rect2D::new(
                logical(b.origin.x),
                logical(b.origin.y),
                logical(b.size.width),
                logical(b.size.height),
            )
        };
        let mut rect = rect_of(bounds);
        if let Some(parent) = container.and_then(|key| guard.rects.get(key))
            && parent.epoch == epoch
        {
            rect.w = (parent.rect.right() - rect.x - 8.).max(rect.w);
        }
        let book = if named_region {
            &mut guard.regions
        } else {
            &mut guard.rects
        };
        book.insert(
            id.to_owned(),
            RecordedBounds {
                rect,
                anchor: rect,
                lines: Vec::new(),
                epoch,
                mask: mask.map(rect_of),
                clip_id: clip_id.map(str::to_owned),
            },
        );
    }

    pub(crate) fn record_masked(
        &self,
        id: &str,
        bounds: Bounds<Pixels>,
        clip_id: Option<&str>,
        mask: Bounds<Pixels>,
    ) {
        self.record_probe(id, bounds, None, clip_id, Some(mask), false);
    }

    pub(crate) fn record_lines(
        &self,
        id: &str,
        lines: &[Rect2D],
        clip_id: Option<&str>,
        mask: Bounds<Pixels>,
    ) {
        let Some(&anchor) = lines.first() else { return };
        let rect = lines.iter().fold(anchor, |all, line| {
            let (x, y) = (all.x.min(line.x), all.y.min(line.y));
            let right = all.right().max(line.right());
            Rect2D::new(x, y, right - x, all.bottom().max(line.bottom()) - y)
        });
        let native = Bounds::new(
            gpui::point(px(rect.x), px(rect.y)),
            gpui::size(px(rect.w), px(rect.h)),
        );
        self.record_probe(id, native, None, clip_id, Some(mask), false);
        if let Some(record) = self.inner.borrow_mut().rects.get_mut(id) {
            record.anchor = anchor;
            record.lines = lines.to_vec();
        }
    }

    /// Where a tag for a control goes: the first line of a wrapped link.
    pub(crate) fn anchor(&self, id: &str) -> Option<Rect2D> {
        let guard = self.inner.borrow();
        guard.lookup(id, guard.painted_epoch).map(|r| r.anchor)
    }

    pub(crate) fn measurement(&self, id: &str) -> Option<RegionObservation> {
        let guard = self.inner.borrow();
        guard.measure(guard.rects.get(id)?, guard.render_epoch)
    }

    pub(crate) fn named_region(&self, key: &str) -> Option<RegionObservation> {
        let guard = self.inner.borrow();
        guard.measure(guard.regions.get(key)?, guard.render_epoch)
    }

    pub(crate) fn painted_region(&self, key: &str) -> Option<RegionObservation> {
        let guard = self.inner.borrow();
        guard.measure(guard.regions.get(key)?, guard.painted_epoch)
    }

    pub(crate) fn painted_target(&self, key: &str) -> Option<RegionObservation> {
        let guard = self.inner.borrow();
        guard.measure(guard.lookup(key, guard.painted_epoch)?, guard.painted_epoch)
    }

    pub(crate) fn regions(&self) -> BTreeMap<String, RegionObservation> {
        let guard = self.inner.borrow();
        guard
            .regions
            .iter()
            .filter_map(|(id, record)| {
                let name = id.strip_prefix("feedback:")?;
                Some((name.to_owned(), guard.measure(record, guard.render_epoch)?))
            })
            .collect()
    }

    /// Every card and named region painted in a pane.
    pub(crate) fn sections(&self, pane: PaneId) -> Vec<Rect2D> {
        let guard = self.inner.borrow();
        let named = guard
            .regions
            .iter()
            .filter(|(id, r)| id.starts_with("feedback:") && r.epoch == guard.painted_epoch)
            .map(|(_, r)| r.rect);
        named.chain(self.text.cards(pane)).collect()
    }

    pub(crate) fn point_in_clip(&self, id: &str, x: f32, y: f32) -> bool {
        self.target_clip_id(id).is_none_or(|clip| {
            self.get_clip(&clip)
                .is_some_and(|r| x >= r.x && y >= r.y && x < r.right() && y < r.bottom())
        })
    }

    /// Whether a painted target takes a press here. The text between the
    /// lines of a wrapped link does not belong to it.
    pub(crate) fn covers(&self, id: &str, x: f32, y: f32) -> bool {
        let guard = self.inner.borrow();
        let contains = |r: &Rect2D| x >= r.x && y >= r.y && x < r.right() && y < r.bottom();
        let Some(record) = guard.lookup(id, guard.painted_epoch) else {
            return false;
        };
        contains(&record.rect)
            && (record.lines.is_empty() || record.lines.iter().any(contains))
            && guard
                .clip_chain(record.clip_id.as_deref())
                .filter_map(|clip| guard.clips.get(clip))
                .filter(|(_, epoch)| *epoch == guard.painted_epoch)
                .all(|(area, _)| contains(area))
    }

    pub(crate) fn feedback_target(&self, x: f32, y: f32) -> Option<String> {
        let guard = self.inner.borrow();
        let contains = |r: Rect2D| x >= r.x && y >= r.y && x < r.right() && y < r.bottom();
        guard
            .regions
            .iter()
            .filter(|(_, record)| {
                contains(record.rect)
                    && guard
                        .measure(record, guard.painted_epoch)
                        .and_then(|r| r.clip)
                        .is_some_and(contains)
            })
            .min_by(|a, b| (a.1.rect.w * a.1.rect.h).total_cmp(&(b.1.rect.w * b.1.rect.h)))
            .map(|(key, _)| key.clone())
    }

    /// Strict current-epoch lookup: returns Some only if recorded in the active render_epoch.
    pub fn get_current_epoch(&self, id: &str) -> Option<Rect2D> {
        let guard = self.inner.borrow();
        let ep = guard.render_epoch;
        guard.lookup(id, ep).map(|r| r.rect)
    }

    /// Latest completed paint-epoch lookup (matches render_epoch once prepaint completes).
    pub fn get(&self, id: &str) -> Option<Rect2D> {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        guard.lookup(id, ep).map(|r| r.rect)
    }

    pub fn is_visible(&self, id: &str) -> bool {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        let Some(rect) = guard.lookup(id, ep).map(|r| r.rect) else {
            return false;
        };
        if !is_rect_visible_in_clip(rect, guard.viewport) {
            return false;
        }
        guard
            .clip_chain(guard.lookup(id, ep).and_then(|r| r.clip_id.as_deref()))
            .filter_map(|clip| guard.clips.get(clip))
            .filter(|(_, clip_epoch)| *clip_epoch == ep)
            .all(|&(clip, _)| is_rect_visible_in_clip(rect, clip))
    }

    pub fn pairs(&self, ids: &[String]) -> Vec<(String, Rect2D)> {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        ids.iter()
            .filter_map(|id| guard.lookup(id, ep).map(|r| (id.clone(), r.rect)))
            .collect()
    }

    pub fn visible_pairs(&self, ids: &[String]) -> Vec<(String, Rect2D)> {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        ids.iter()
            .filter_map(|id| {
                let rect = guard.lookup(id, ep)?.rect;
                if !is_rect_visible_in_clip(rect, guard.viewport) {
                    return None;
                }
                if let Some(clip_id) = guard.lookup(id, ep).and_then(|r| r.clip_id.as_deref())
                    && let Some(clip) = guard
                        .clips
                        .get(clip_id)
                        .and_then(|&(c, cep)| (cep == ep).then_some(c))
                    && !is_rect_visible_in_clip(rect, clip)
                {
                    return None;
                }
                Some((id.clone(), rect))
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Action,
    KeepEditing,
    TableAction {
        table: &'static str,
    },
    TableFilterReset {
        table: &'static str,
    },
    ModalDismiss,
    Toggle,
    Choice,
    ColumnHeader {
        column: String,
    },
    TreeItem {
        has_children: bool,
        expanded: bool,
        branch_id: String,
    },
    CollectionRow {
        index: usize,
    },
    EnvItem {
        index: usize,
    },
    VimField {
        multiline: bool,
    },
    RegionCard {
        region: String,
    },
    ScrollRegion {
        scroll_id: String,
    },
    /// The bar that scrolls a wide source sideways.
    SidewaysBar {
        source: String,
    },
    ScrollEnd {
        scroll_id: String,
    },
}

impl TargetKind {
    pub(crate) fn is_action(&self) -> bool {
        matches!(
            self,
            Self::Action
                | Self::KeepEditing
                | Self::TableAction { .. }
                | Self::TableFilterReset { .. }
        )
    }

    /// A stop that only scrolls.
    pub(crate) fn is_bar(&self) -> bool {
        matches!(self, Self::ScrollRegion { .. } | Self::SidewaysBar { .. })
    }

    pub(crate) fn resets_table(&self) -> Option<&'static str> {
        match self {
            Self::TableFilterReset { table } => Some(*table),
            _ => None,
        }
    }
}

pub fn probe_only(book: &BoundsBook, id: impl Into<String>, child: impl IntoElement) -> Div {
    probe_region(book, id.into(), None, child)
}

pub(crate) fn probe_region(
    book: &BoundsBook,
    key: String,
    clip: Option<String>,
    child: impl IntoElement,
) -> Div {
    probe_on(div(), book, key, clip, false, child)
}

pub(crate) fn probe_named_region(
    book: &BoundsBook,
    name: &str,
    clip: Option<String>,
    child: impl IntoElement,
) -> Div {
    let container = book.text.track_region(div(), name);
    probe_on(
        container,
        book,
        format!("feedback:{name}"),
        clip,
        true,
        child,
    )
}

pub(crate) fn probe_view_pane(book: &BoundsBook, pane: PaneId, child: impl IntoElement) -> Div {
    let container = crate::modal_shell::selection::scope(div(), book, pane, None);
    probe_on(
        container,
        book,
        pane.region_target_id().to_owned(),
        None,
        false,
        child,
    )
    .size_full()
    .min_h_0()
    .flex()
    .flex_col()
}

fn probe_on(
    container: Div,
    book: &BoundsBook,
    key: String,
    clip: Option<String>,
    named_region: bool,
    child: impl IntoElement,
) -> Div {
    let store = book.clone();
    let probe = canvas(
        move |bounds, window, _cx| {
            store.record_probe(
                &key,
                bounds,
                None,
                clip.as_deref(),
                Some(window.content_mask().bounds),
                named_region,
            );
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();

    container.relative().child(probe).child(child)
}

pub fn probe_pane(book: &BoundsBook, id: impl Into<String>, child: impl IntoElement) -> Div {
    probe_only(book, id, child)
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
}

pub fn probe_clip_only(
    book: &BoundsBook,
    clip_id: impl Into<String>,
    child: impl IntoElement,
) -> Div {
    probe_scroll_bounds(book, clip_id, child).size_full()
}

pub(crate) fn probe_scroll(
    book: &BoundsBook,
    clip_id: &str,
    handle: &ScrollHandle,
    child: impl IntoElement,
) -> Div {
    let (store, key, handle) = (book.clone(), clip_id.to_owned(), handle.clone());
    // GPUI clamps the offset during prepaint, so read it afterwards.
    let probe = canvas(
        |_, _, _| {},
        move |_, _, _, _| {
            let y = logical(handle.offset().y);
            store.inner.borrow_mut().scrolls.insert(key.clone(), y);
        },
    )
    .absolute()
    .inset_0();
    // A percentage height would ignore the limit inside a dialog, whose own
    // height comes from its contents.
    probe_clip_only(book, clip_id, child)
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(probe)
}

pub(crate) fn probe_scroll_bounds(
    book: &BoundsBook,
    clip_id: impl Into<String>,
    child: impl IntoElement,
) -> Div {
    let key = clip_id.into();
    let store = book.clone();
    let probe = canvas(
        move |bounds, _window, _cx| {
            store.record_clip(&key, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();

    div().relative().child(probe).child(child)
}

pub fn probe_target(
    book: &BoundsBook,
    id: impl Into<String>,
    focused: bool,
    search_hit: bool,
    cx: &App,
    child: impl IntoElement,
) -> Div {
    probe_target_inner(book, id.into(), None, None, focused, search_hit, cx, child)
}

pub fn probe_target_fill(
    book: &BoundsBook,
    id: impl Into<String>,
    focused: bool,
    search_hit: bool,
    cx: &App,
    child: impl IntoElement,
) -> Div {
    probe_target_inner(book, id.into(), None, None, focused, search_hit, cx, child)
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
}

pub fn probe_clipped_target(
    book: &BoundsBook,
    id: impl Into<String>,
    clip_id: impl Into<String>,
    focused: bool,
    search_hit: bool,
    cx: &App,
    child: impl IntoElement,
) -> Div {
    probe_target_inner(
        book,
        id.into(),
        None,
        Some(clip_id.into()),
        focused,
        search_hit,
        cx,
        child,
    )
}

#[derive(Clone)]
pub struct RowProbeOpts {
    pub container_id: &'static str,
    pub clip_id: Option<String>,
    pub focused: bool,
    pub search_hit: bool,
}

pub fn probe_row_target(
    book: &BoundsBook,
    id: impl Into<String>,
    opts: RowProbeOpts,
    cx: &App,
    child: impl IntoElement,
) -> Div {
    probe_target_inner(
        book,
        id.into(),
        Some(opts.container_id),
        opts.clip_id,
        opts.focused,
        opts.search_hit,
        cx,
        child,
    )
}

pub(crate) fn focus_fill(colors: &crate::theme::ThemeColors) -> gpui::Hsla {
    colors.accent.alpha(0.08)
}

#[allow(clippy::too_many_arguments)]
fn probe_target_inner(
    book: &BoundsBook,
    key: String,
    spanning_container: Option<&'static str>,
    clip_id: Option<String>,
    focused: bool,
    search_hit: bool,
    cx: &App,
    child: impl IntoElement,
) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    let store = book.clone();
    let probe = canvas(
        move |bounds, window, _cx| {
            store.record_probe(
                &key,
                bounds,
                spanning_container,
                clip_id.as_deref(),
                Some(window.content_mask().bounds),
                false,
            );
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();

    let mut wrap = div()
        .relative()
        .rounded(px(theme.metrics.radius))
        .border(px(1.))
        .child(probe)
        .child(child);

    if focused {
        wrap = wrap.border_color(colors.focus).bg(focus_fill(colors));
    } else if search_hit {
        wrap = wrap
            .border_color(gpui::transparent_black())
            .bg(colors.warning.alpha(0.10))
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .bottom(px(2.))
                    .right(px(1.))
                    .w(px(3.))
                    .rounded(px(2.))
                    .bg(colors.warning),
            );
    } else {
        wrap = wrap.border_color(gpui::transparent_black());
    }
    wrap
}

#[derive(IntoElement)]
pub struct HintOverlay {
    session: HintSession<String>,
    book: Option<BoundsBook>,
}

impl HintOverlay {
    pub fn new(session: HintSession<String>, book: BoundsBook) -> Self {
        Self {
            session,
            book: Some(book),
        }
    }

    pub(crate) fn for_text(session: HintSession<String>) -> Self {
        Self {
            session,
            book: None,
        }
    }
}

impl RenderOnce for HintOverlay {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        anchored_layer(80, move |cx| self.badges(cx).into_any_element())
    }
}

// A reply can reorder rows and scroll them in one frame. Hint badges and
// review pins both need this frame’s bounds, after the targets prepaint.
pub(crate) fn anchored_layer(
    priority: usize,
    build: impl FnOnce(&mut App) -> gpui::AnyElement + 'static,
) -> impl IntoElement {
    deferred(
        canvas(
            move |bounds, window, cx| {
                let mut layer = build(cx);
                layer.layout_as_root(bounds.size.map(gpui::AvailableSpace::Definite), window, cx);
                layer.prepaint_at(bounds.origin, window, cx);
                layer
            },
            |_, mut layer, window, cx| layer.paint(window, cx),
        )
        .absolute()
        .inset_0(),
    )
    .with_priority(priority)
}

impl HintOverlay {
    fn badges(&self, cx: &App) -> Div {
        let theme = cx.theme().clone();
        let colors = &theme.colors;
        let prefix = self.session.prefix.clone();
        let badge_bg = match self.session.action {
            HintAction::Activate => colors.accent,
            HintAction::Focus => colors.info,
            HintAction::Yank => colors.success,
            HintAction::ToggleMark => colors.warning,
            HintAction::Delete => colors.danger,
            HintAction::Inspect => colors.secondary,
            HintAction::RapidActivate => colors.accent_strong,
        };

        let mut layer = div().absolute().inset_0();
        for item in self.session.matching() {
            let rect = if let Some(book) = &self.book {
                if !book.is_visible(&item.id) {
                    continue;
                }
                if book.get_current_epoch(&item.id).is_none() {
                    continue;
                }
                let Some(rect) = book.anchor(&item.id) else {
                    continue;
                };
                rect
            } else {
                item.rect
            };
            let typed_part: SharedString = prefix.clone().into();
            let rest_part: SharedString = item.label[prefix.len()..].to_uppercase().into();
            let (left, top) = if let Some(book) = &self.book {
                // Anchor a partially visible row inside its scroll area. Its
                // full bounds may start over an unrelated field or caption.
                let clip = book
                    .target_clip_id(&item.id)
                    .and_then(|key| book.get_clip(&key))
                    .unwrap_or_else(|| book.viewport());
                (
                    px((rect.x - 3.).max(clip.x).max(1.)),
                    px((rect.y - 7.).max(clip.y).max(1.)),
                )
            } else {
                (px(rect.x), px(rect.y))
            };

            let mut pill = div()
                .absolute()
                .left(left)
                .top(top)
                .flex()
                .flex_row()
                .items_center()
                .px(px(3.5))
                .py(px(0.5))
                .rounded(px(2.5))
                .bg(badge_bg)
                .border(px(1.))
                .border_color(colors.bg_deep)
                .font_family(theme.metrics.font_mono.clone())
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(FontWeight::BOLD);

            if !typed_part.is_empty() {
                pill = pill.child(
                    div()
                        .text_color(colors.bg_deep.alpha(0.55))
                        .child(typed_part.to_uppercase()),
                );
            }
            pill = pill.child(div().text_color(colors.fg_on_accent).child(rest_part));
            layer = layer.child(pill);
        }

        layer
    }
}

pub fn section_caption(
    title: impl Into<SharedString>,
    right: impl Into<SharedString>,
    active: bool,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(2.0))
        .py(px(2.0))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(FontSize::Sm.px())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active {
                    colors.accent
                } else {
                    colors.fg_muted
                })
                .child(title.into()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(theme.metrics.font_mono.clone())
                .text_size(FontSize::Xs.px())
                .text_color(colors.fg_muted)
                .child(right.into()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, w: f32) -> Bounds<Pixels> {
        Bounds::new(gpui::point(px(x), px(4.)), gpui::size(px(w), px(20.)))
    }

    #[test]
    fn named_regions_and_controls_have_independent_positions_and_clips() {
        let id = "feedback:live";
        for reversed in [true, false] {
            let book = BoundsBook::new();
            book.begin_frame();
            book.record_clip("control", bounds(10., 20.));
            book.record_clip("content", bounds(100., 80.));
            let button = || book.record_clipped(id, bounds(10., 20.), Some("control"));
            let live =
                || book.record_probe(id, bounds(100., 80.), None, Some("content"), None, true);
            if reversed {
                live();
                button();
            } else {
                button();
                live();
            }
            assert_eq!(book.regions()["live"].bounds.x, 100.);
            assert_eq!(book.measurement(id).unwrap().bounds.x, 10.);
            assert_eq!(book.get(id).unwrap().x, 10.);
            assert_eq!(book.feedback_target(130., 10.).as_deref(), Some(id));
            assert!(book.feedback_target(20., 10.).is_none());
        }
    }

    #[test]
    fn a_region_must_fit_the_viewport_the_inherited_mask_and_its_scroll_area() {
        let book = BoundsBook::new();
        book.begin_frame();
        book.record_viewport(gpui::size(px(100.), px(80.)));
        let record = |x, w| {
            book.record_probe(
                "feedback:line",
                bounds(x, w),
                None,
                Some("inner"),
                Some(bounds(20., 120.)),
                true,
            )
        };
        book.record("feedback:line", bounds(20., 20.));
        assert!(book.regions().is_empty());
        assert!(book.named_region("feedback:line").is_none());
        assert!(book.feedback_target(30., 10.).is_none());
        record(20., 20.);
        assert_eq!(book.regions()["line"].clip, None);
        book.record_clip("inner", bounds(10., 60.));
        for (x, w, visible) in [
            (20., 50., true),
            (19.5, 51., true),
            (19., 50., false),
            (20., 51., false),
            (20., 0., false),
        ] {
            record(x, w);
            let region = book.regions()["line"];
            assert_eq!(region.clip, Some(Rect2D::new(20., 4., 50., 20.)));
            assert_eq!(region.fully_visible, visible);
        }
        record(20., 50.);
        book.begin_frame();
        assert!(book.regions().is_empty());
        record(20., 50.);
        assert_eq!(book.regions()["line"].clip, None);
        book.record_clip("inner", bounds(0., 150.));
        record(90., 12.);
        assert!(!book.regions()["line"].fully_visible);
    }
}
