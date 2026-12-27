//! Read a bounded log by stable item key. The child layout that is about to
//! paint supplies the new offset, so there is no intervening displaced frame.
use std::cell::{Cell, RefCell};

use gpui::{
    Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, canvas,
    point,
};

use super::*;

/// The body fills the space left by sibling controls in [SableElement::fill_stack].
#[must_use = "Mount the log's body in a bounded column"]
pub struct LiveLog {
    pub body: SableElement,
    /// At the end and following new entries.
    pub following: bool,
    /// Appended entries since leaving the end. Edits and prepended history
    /// do not increase this number. Returning to the bottom clears it.
    pub unseen: usize,
}

#[derive(Default)]
pub(crate) struct LogState {
    keys: Vec<String>,
    pending: HashSet<String>,
    held: Option<(usize, usize)>,
    pub(super) headings: HeadingHeights,
}

/// The height of the heading above a table row that starts a group.
pub(super) type HeadingHeights = Rc<RefCell<HashMap<String, Pixels>>>;

impl LogState {
    fn update(&mut self, next: Vec<String>, following: bool) -> usize {
        if following || next.is_empty() {
            self.pending.clear();
        } else if self.keys != next {
            let old: HashSet<_> = self.keys.iter().collect();
            // Count only arrivals after the last surviving old entry.
            let first = next
                .iter()
                .rposition(|k| old.contains(k))
                .map_or(0, |i| i + 1);
            self.pending.extend(next[first..].iter().cloned());
            let current: HashSet<_> = next.iter().collect();
            self.pending.retain(|k| current.contains(k));
        }
        self.keys = next;
        self.pending.len()
    }
}

impl<Msg: Clone + 'static> UiFrame<'_, Msg> {
    /// A read-only, oldest-first log. Use a different area ID for each
    /// independent history. Entry keys must be stable and unique. Each
    /// entry is a named region `{id}:{key}` for feedback and reveal_region.
    ///
    /// Follows the end until scrolled away. While reading history, preserve
    /// the first visible entry and its inset when earlier entries change.
    /// For bounded histories. All entries are laid out on each update.
    pub fn live_log<K: Display>(
        &mut self,
        id: impl Into<String>,
        entries: impl IntoIterator<Item = (K, SableElement)>,
    ) -> LiveLog {
        let id = id.into();
        let target = self.scroll_target(&id);
        let clip = self.active_clip.replace(content_clip_id(&id));
        let mut keys = Vec::new();
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        for (key, content) in entries {
            let key = key.to_string();
            if key.trim().is_empty() || !seen.insert(key.clone()) {
                self.frame_errors.push(FrameError::InvalidLogKey {
                    log: id.clone(),
                    key,
                });
                continue;
            }
            let row = self.region(&format!("{id}:{key}"), content);
            let gap = if rows.is_empty() { 0. } else { 12. };
            // Anchor the content itself. The gap belongs outside its bounds
            // since prepending or trimming history can change the first row.
            rows.push(div().w_full().mt(px(gap)).child(row.0).into_any_element());
            keys.push(key);
        }
        self.active_clip = clip;

        let (mut following, mut unseen, mut anchor) = (true, 0, None);
        if let (Some(env), Some(logs)) = (&mut self.env, &mut self.logs) {
            let state = logs.entry(id.clone()).or_default();
            let handle = env.content_scrolls.entry(id.clone()).or_default();
            let scroll = ContentScrollInfo::measure(handle);
            following = state.keys.is_empty()
                || (!self.reading_areas.contains(id.as_str())
                    && scroll.max_offset_px - scroll.offset_px <= SCROLL_EDGE_EPS_PX);
            if following {
                handle.scroll_to_bottom();
            } else {
                let (top, inset) = handle.logical_scroll_top();
                if let Some(old) = state.keys.get(top)
                    && let Some(position) = keys.iter().position(|key| key == old)
                {
                    anchor = Some(Anchor::on(&mut rows[position], inset));
                }
            }
            unseen = state.update(keys, following);
        }
        LiveLog {
            body: self.render_scroll_content(id, rows, target, anchor, ScrollFit::Fill),
            following,
            unseen,
        }
    }

    /// A scroll gesture presented as a button. A pointer click keeps the
    /// active editor, its caret and its Vim mode. For [Self::live_log], show
    /// this outside the scroll area when [LiveLog::following] is false.
    pub fn scroll_end_button(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        area: impl Into<String>,
    ) -> SableElement {
        self.shell_button(
            ControlId::new(id),
            label.into(),
            TargetKind::ScrollEnd {
                scroll_id: area.into(),
            },
            YankSpec::navigation_only(),
        )
    }
}

/// Rows that arrive or leave above the view would slide the table under the
/// pointer. So would a row up there that changes height. Finds the row to hold
/// still, as its old and new index. A new order has no such row.
fn row_to_hold(old: &[String], new: &[String], top: usize) -> Option<(usize, usize)> {
    let place: HashMap<&String, usize> = new.iter().enumerate().map(|(i, k)| (k, i)).collect();
    let kept: Vec<(usize, usize)> = old
        .iter()
        .enumerate()
        .filter_map(|(i, key)| Some((i, *place.get(key)?)))
        .collect();
    if !kept.is_sorted_by_key(|(_, now)| *now) {
        return None;
    }
    kept.into_iter().find(|(was, _)| *was >= top)
}

impl LogState {
    /// Whether a row that went from one index to the other stayed where it was
    /// on the screen, because the held row shifted by the same amount.
    pub(crate) fn held_still(&self, before: usize, after: usize) -> bool {
        self.held
            .is_some_and(|(was, now)| before + now == after + was)
    }

    pub(crate) fn heading_above(&self, key: &str) -> Option<f32> {
        self.headings
            .borrow()
            .get(key)
            .map(|height| logical(*height))
    }

    pub(super) fn hold_table(
        &mut self,
        keys: Vec<String>,
        rows: &mut [AnyElement],
        handle: &ScrollHandle,
    ) -> Option<Anchor> {
        let old = std::mem::replace(&mut self.keys, keys);
        let headings = std::mem::take(&mut self.headings);
        self.held = None;
        if handle.offset().y >= px(0.) {
            return None;
        }
        let (was, now) = row_to_hold(&old, &self.keys, handle.top_item())?;
        self.held = Some((was, now));
        // A row can become or stop being the first of its group.
        let heading = headings.borrow().get(&old[was]).copied();
        let top = handle.bounds_for_item(was)?.top() + heading.unwrap_or_default();
        let inset = top + handle.offset().y - handle.bounds().top();
        Some(Anchor::on(rows.get_mut(now)?, inset))
    }
}

// GPUI measures all the new children before prepaint. Read just the anchored
// child's layout ID before the scroller prepaints, then let it clamp normally.
pub(super) struct Anchor {
    layout: Rc<Cell<Option<LayoutId>>>,
    inset: Pixels,
}

impl Anchor {
    fn on(row: &mut AnyElement, inset: Pixels) -> Self {
        let layout = Rc::new(Cell::new(None));
        let child = std::mem::replace(row, div().into_any_element());
        *row = AnchorRow {
            child,
            layout: layout.clone(),
        }
        .into_any();
        Self { layout, inset }
    }

    pub(super) fn probe(self, handle: ScrollHandle) -> impl IntoElement {
        canvas(
            move |viewport, window, _| {
                if let Some(layout) = self.layout.get() {
                    let row = window.layout_bounds(layout);
                    let offset = viewport.top() - row.top() + self.inset;
                    handle.set_offset(point(handle.offset().x, offset));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

struct AnchorRow {
    child: AnyElement,
    layout: Rc<Cell<Option<LayoutId>>>,
}

impl Element for AnchorRow {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = self.child.request_layout(window, cx);
        self.layout.set(Some(layout));
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
