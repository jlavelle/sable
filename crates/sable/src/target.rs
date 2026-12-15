use std::{cell::RefCell, collections::HashMap, rc::Rc};

use crate::theme::{FontSize, ThemeExt as _};
use gpui::{
    App, Bounds, Div, FontWeight, IntoElement, ParentElement, Pixels, RenderOnce, SharedString,
    Size, Styled, Window, canvas, deferred, div, px,
};

use sable_core::{
    core::{HintAction, HintSession, Rect2D},
    shell::is_rect_visible_in_clip,
};

pub use sable_core::shell::PaneId;

#[derive(Default)]
struct BoundsInner {
    render_epoch: u64,
    painted_epoch: u64,
    rects: HashMap<String, (Rect2D, u64)>,
    clips: HashMap<String, (Rect2D, u64)>,
    target_clips: HashMap<String, String>,
    viewport: Rect2D,
}

#[derive(Clone, Default)]
pub struct BoundsBook {
    inner: Rc<RefCell<BoundsInner>>,
}

impl BoundsBook {
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(BoundsInner {
                render_epoch: 0,
                painted_epoch: 0,
                rects: HashMap::new(),
                clips: HashMap::new(),
                target_clips: HashMap::new(),
                viewport: Rect2D::new(0.0, 0.0, 1240.0, 800.0),
            })),
        }
    }

    /// Starts a new render frame epoch and evicts stale bounds older than the previous frame.
    pub fn begin_frame(&self) -> u64 {
        let mut guard = self.inner.borrow_mut();
        guard.render_epoch = guard.render_epoch.saturating_add(1);
        let min_keep = guard.render_epoch.saturating_sub(1);
        guard.rects.retain(|_, (_, ep)| *ep >= min_keep);
        guard.clips.retain(|_, (_, ep)| *ep >= min_keep);
        let live_keys: std::collections::HashSet<String> = guard.rects.keys().cloned().collect();
        guard.target_clips.retain(|k, _| live_keys.contains(k));
        guard.render_epoch
    }

    pub fn render_epoch(&self) -> u64 {
        self.inner.borrow().render_epoch
    }

    pub fn record_viewport(&self, size: Size<Pixels>) {
        let w = f32::from(size.width).max(320.0);
        let h = f32::from(size.height).max(240.0);
        self.inner.borrow_mut().viewport = Rect2D::new(0.0, 0.0, w, h);
    }

    pub fn viewport(&self) -> Rect2D {
        self.inner.borrow().viewport
    }

    pub fn record_clip(&self, clip_id: &str, bounds: Bounds<Pixels>) {
        let rect = Rect2D::new(
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        let mut guard = self.inner.borrow_mut();
        let ep = guard.render_epoch;
        guard.painted_epoch = ep;
        guard.clips.insert(clip_id.to_owned(), (rect, ep));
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
        self.inner.borrow().target_clips.get(target_id).cloned()
    }

    pub fn record(&self, id: &str, bounds: Bounds<Pixels>) {
        self.record_clipped(id, bounds, None);
    }

    pub fn record_clipped(&self, id: &str, bounds: Bounds<Pixels>, clip_id: Option<&str>) {
        let rect = Rect2D::new(
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        let mut guard = self.inner.borrow_mut();
        let ep = guard.render_epoch;
        guard.painted_epoch = ep;
        guard.rects.insert(id.to_owned(), (rect, ep));
        if let Some(cid) = clip_id {
            guard.target_clips.insert(id.to_owned(), cid.to_owned());
        } else {
            guard.target_clips.remove(id);
        }
    }

    pub fn record_spanning_row(
        &self,
        id: &str,
        cell_bounds: Bounds<Pixels>,
        container_id: &str,
        clip_id: Option<&str>,
    ) {
        let mut guard = self.inner.borrow_mut();
        let ep = guard.render_epoch;
        guard.painted_epoch = ep;
        let x = f32::from(cell_bounds.origin.x);
        let y = f32::from(cell_bounds.origin.y);
        let cell_w = f32::from(cell_bounds.size.width);
        let h = f32::from(cell_bounds.size.height);
        let w = guard
            .rects
            .get(container_id)
            .and_then(|&(c, cep)| (cep == ep).then_some(c))
            .map(|c| (c.right() - x - 8.0).max(cell_w))
            .unwrap_or(cell_w);
        guard
            .rects
            .insert(id.to_owned(), (Rect2D::new(x, y, w, h), ep));
        if let Some(cid) = clip_id {
            guard.target_clips.insert(id.to_owned(), cid.to_owned());
        } else {
            guard.target_clips.remove(id);
        }
    }

    /// Strict current-epoch lookup: returns Some only if recorded in the active render_epoch.
    pub fn get_current_epoch(&self, id: &str) -> Option<Rect2D> {
        let guard = self.inner.borrow();
        let ep = guard.render_epoch;
        guard
            .rects
            .get(id)
            .and_then(|&(r, rec_ep)| (rec_ep == ep).then_some(r))
    }

    /// Latest completed paint-epoch lookup (matches render_epoch once prepaint completes).
    pub fn get(&self, id: &str) -> Option<Rect2D> {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        guard
            .rects
            .get(id)
            .and_then(|&(r, rec_ep)| (rec_ep == ep).then_some(r))
    }

    pub fn is_visible(&self, id: &str) -> bool {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        let Some(rect) = guard
            .rects
            .get(id)
            .and_then(|&(r, rec_ep)| (rec_ep == ep).then_some(r))
        else {
            return false;
        };
        if !is_rect_visible_in_clip(rect, guard.viewport) {
            return false;
        }
        if let Some(clip_id) = guard.target_clips.get(id)
            && let Some(clip) = guard
                .clips
                .get(clip_id)
                .and_then(|&(c, cep)| (cep == ep).then_some(c))
        {
            return is_rect_visible_in_clip(rect, clip);
        }
        true
    }

    pub fn pairs(&self, ids: &[String]) -> Vec<(String, Rect2D)> {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        ids.iter()
            .filter_map(|id| {
                guard
                    .rects
                    .get(id)
                    .and_then(|&(r, rec_ep)| (rec_ep == ep).then_some((id.clone(), r)))
            })
            .collect()
    }

    pub fn visible_pairs(&self, ids: &[String]) -> Vec<(String, Rect2D)> {
        let guard = self.inner.borrow();
        let ep = guard.painted_epoch;
        ids.iter()
            .filter_map(|id| {
                let rect = guard
                    .rects
                    .get(id)
                    .and_then(|&(r, rec_ep)| (rec_ep == ep).then_some(r))?;
                if !is_rect_visible_in_clip(rect, guard.viewport) {
                    return None;
                }
                if let Some(clip_id) = guard.target_clips.get(id)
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
}

impl TargetKind {
    pub fn context_hints(&self) -> &'static str {
        match self {
            Self::Action => "RET activate · f/; hints · SPC leader · ? help",
            Self::Toggle => "x/RET toggle · ;x remote toggle · f hints",
            Self::Choice => "h/l move · x/RET select · yy yank · f hints",
            Self::ColumnHeader { .. } => "RET sort asc/desc · f hints",
            Self::TreeItem { .. } => "za/RET fold or filter · yy yank · / search",
            Self::CollectionRow { .. } => {
                "V+RET select · x mark · c cell · e edit · yy yank · dd archive · K/RET drawer · zz/zt/zb"
            }
            Self::EnvItem { .. } => "J/K reorder · dd delete · RET load · yy yank",
            Self::VimField { .. } => "i/a/A insert · e/RET vim-normal · yy yank · Esc exit",
            Self::RegionCard { .. } => "hjkl move · RET activate · yy yank · f hints",
            Self::ScrollRegion { .. } => "j/k/C-d/u/C-f/b/gg/G scroll · C-h/j/k/l pane · f hints",
        }
    }
}

pub fn probe_only(book: &BoundsBook, id: impl Into<String>, child: impl IntoElement) -> Div {
    let key = id.into();
    let store = book.clone();
    let probe = canvas(
        move |bounds, _window, _cx| {
            store.record(&key, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();

    div().relative().child(probe).child(child)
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

    div().relative().size_full().child(probe).child(child)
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
        move |bounds, _window, _cx| {
            if let Some(cid) = spanning_container {
                store.record_spanning_row(&key, bounds, cid, clip_id.as_deref());
            } else {
                store.record_clipped(&key, bounds, clip_id.as_deref());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();

    let mut wrap = div()
        .relative()
        .rounded(theme.metrics.radius)
        .border_1()
        .child(probe)
        .child(child);

    if focused {
        wrap = wrap
            .border_color(colors.focus)
            .bg(colors.accent.alpha(0.08));
    } else if search_hit {
        wrap = wrap
            .border_color(colors.warning)
            .bg(colors.warning.alpha(0.10));
    } else {
        wrap = wrap.border_color(gpui::transparent_black());
    }
    wrap
}

#[derive(IntoElement)]
pub struct HintOverlay {
    session: HintSession<String>,
    book: BoundsBook,
}

impl HintOverlay {
    pub fn new(session: HintSession<String>, book: BoundsBook) -> Self {
        Self { session, book }
    }
}

impl RenderOnce for HintOverlay {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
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
            if !self.book.is_visible(&item.id) {
                continue;
            }
            let rect = self.book.get(&item.id).unwrap_or(item.rect);
            let typed_part: SharedString = prefix.clone().into();
            let rest_part: SharedString = item.label[prefix.len()..].to_uppercase().into();
            let left = px((rect.x - 3.0).max(1.0));
            let top = px((rect.y - 7.0).max(1.0));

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
                .border_1()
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

        deferred(layer).with_priority(80).into_any_element()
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
        .px(px(2.0))
        .py(px(2.0))
        .child(
            div()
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
                .font_family(theme.metrics.font_mono.clone())
                .text_size(FontSize::Xs.px())
                .text_color(colors.fg_muted)
                .child(right.into()),
        )
}
