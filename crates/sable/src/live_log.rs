//! Read a bounded log by stable item key. The child layout that is about to
//! paint supplies the new offset, so there is no intervening displaced frame.
use std::cell::{Cell, RefCell};

use gpui::{
    Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, canvas,
    point,
};

use super::*;
use crate::{
    row_window::{Plan, RowWindow, View, aligned_top},
    tail::{Asks, Reader, Tail},
};

/// From [UiFrame::live_log] or [UiFrame::live_list_with]. The body fills the
/// space left by sibling controls in [SableElement::fill_stack].
#[must_use = "Mount the log's body in a bounded column"]
pub struct LiveLog {
    pub body: SableElement,
    /// At the end and following new entries. In `update`, ask
    /// [ShellCtx::is_following].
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
    pub(crate) window: Rc<RefCell<RowWindow>>,
    /// The row that each control inside a drawn row belongs to.
    pub(crate) inside: HashMap<String, String>,
    /// Set for a list that follows its end.
    pub(crate) tail: Option<Tail>,
    /// The next frame shows the end.
    pub(crate) asks_for_end: bool,
    /// The next frame shows the top.
    pub(crate) asks_for_top: bool,
    /// The app said where the focus goes after it asked for a place here.
    pub(crate) yields: bool,
    /// The row that the app asked for, for the focus to go along.
    pub(crate) brings: Option<String>,
    pub(crate) hides_position: bool,
    /// This frame shows the end, so the focus must not scroll it elsewhere.
    pub(crate) shows_end: bool,
    /// Where the focus goes to stay on the last row.
    pub(crate) lead: Option<String>,
    pub(crate) is_read: bool,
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
            state.is_read = self.reading_areas.contains_key(id.as_str());
            following = state.keys.is_empty() || !state.is_read && scroll.is_at_end();
            if following {
                handle.scroll_to_bottom();
            } else {
                let (top, inset) = handle.logical_scroll_top();
                if let Some(old) = state.keys.get(top)
                    && let Some(position) = keys.iter().position(|key| key == old)
                {
                    anchor = Some(Anchor::on(&mut rows[position], Inset::At(inset)));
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

    /// [Self::list_with] for a log or transcript, oldest row first. It starts
    /// at the end and follows new rows while the reader is there: with the
    /// focus on the last row, which then moves to the new last one, or with
    /// the focus outside the list and the end in view. A text selection, a
    /// range or a control in a row pauses it. Otherwise the reader's row stays
    /// where it is on the screen.
    ///
    /// When the last row unfolds into more rows, call
    /// [ShellCtx::focus_control] on it in the same update. The list then stops
    /// there instead of going on to the new last row.
    pub fn live_list_with<T: ModalItem>(
        &mut self,
        spec: &TableSpec<T, Msg>,
        rows: &[T],
        options: TableOptions,
        row_view: impl FnMut(&T, &mut UiFrame<'_, Msg>) -> SableElement,
        on_row_activate: impl Fn(&T) -> Msg + 'static,
    ) -> LiveLog {
        let clip = format!("clip:table:{}", spec.id);
        if let Some(logs) = &mut self.logs {
            let state = logs.entry(clip.clone()).or_default();
            state.tail.get_or_insert_default();
        }
        let body = self.draw_list(spec, rows, options, row_view, on_row_activate);
        let tail = self.logs.as_ref().and_then(|logs| logs.get(&clip));
        let tail = tail.and_then(|state| state.tail.as_ref());
        LiveLog {
            body,
            following: tail.is_none_or(|tail| tail.following),
            unseen: tail.map_or(0, |tail| tail.unseen),
        }
    }

    /// Decide whether this frame shows the end of a list, and move the focus
    /// along with it.
    pub(super) fn go_to_end(&mut self, table: &'static str, keys: &Rc<[String]>) {
        let (Some(env), Some(logs)) = (&mut self.env, &mut self.logs) else {
            return;
        };
        let state = logs.entry(format!("clip:table:{table}")).or_default();
        let mut asks_for_end = std::mem::take(&mut state.asks_for_end);
        state.is_read = self.reading_areas.contains_key(table);
        let is_covered = !self.feedback_active_layer;
        let stop = if is_covered {
            self.next_focus
        } else {
            self.parked_focus.or(Some(&env.focused_id))
        };
        let row = stop.and_then(|stop| state.row_key(table, stop));
        let row = row.map(str::to_owned);
        let mut wanted = env.wanted.iter().filter(|_| !is_covered);
        let home = wanted.clone().find_map(|id| {
            let home = state.row_key(table, id)?;
            keys.iter().find(|key| *key == home)
        });
        let focused = row.as_ref().filter(|_| env.wanted.is_empty());
        let chosen = home.or(focused).filter(|_| state.yields && !is_covered);
        asks_for_end &= chosen.is_none_or(|row| keys.last() == Some(row));
        let edits = matches!(env.mode, ModalMode::VimEdit { .. });
        let in_control =
            (edits || !asks_for_end) && stop.is_some_and(|stop| state.inside.contains_key(stop));
        let selects = self.parked_focus.is_some() || !is_covered && !env.visual_ids.is_empty();
        let busy = state.is_read || row.is_some() && (in_control || selects);
        if state.is_read {
            state.window.borrow_mut().end_reveal();
        }
        if asks_for_end {
            state.brings = keys.last().cloned();
        }
        let handle = env.table_scrolls.entry(table).or_default();
        let mut reader = state.reader(row.as_deref(), busy, handle);
        let searches = matches!(env.mode, ModalMode::Search { .. });
        reader.searches = searches && !is_covered && row.is_some();
        reader.waits = env.mode.in_command() && !is_covered && row.is_some();
        let pauses = reader.pauses() || reader.waits;
        let revealed = {
            let mut window = state.window.borrow_mut();
            if state.yields && home.is_some_and(|home| window.revealed_row() != Some(home)) {
                window.end_reveal();
            }
            window.row_to_reveal(keys, handle)
        };
        let asks = if asks_for_end {
            Asks::End
        } else if let Some(row) = revealed {
            Asks::Row(&keys[row])
        } else if let Some(row) = home {
            Asks::Row(row)
        } else if wanted.any(|id| keys.iter().any(|key| names_row(id, key))) {
            Asks::Unplaced
        } else {
            Asks::Nothing
        };
        state.shows_end = match &mut state.tail {
            Some(tail) => tail.update(keys, reader, asks),
            None => asks_for_end,
        };
        let last = keys
            .last()
            .filter(|_| state.shows_end && !pauses && !is_covered);
        if let Some(last) = last
            && row.is_some_and(|row| row != *last)
        {
            env.focused_id = format!("{table}:row:{last}");
            env.focus_stop = env.part.id_in(&env.focused_id);
            state.lead = Some(env.focus_stop.clone());
        }
    }

    /// A scroll gesture presented as a button. A pointer click keeps the
    /// active editor, its caret and its Vim mode. For [Self::live_log] and
    /// [Self::live_list_with], show this outside the scroll area when
    /// [LiveLog::following] is false.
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

impl LogState {
    pub(crate) fn row_key<'a>(&'a self, table: &str, stop: &'a str) -> Option<&'a str> {
        let own = || {
            let part = stop.strip_prefix(table)?;
            part.strip_prefix(":row:")
                .or_else(|| part.strip_prefix(":check:"))
        };
        self.inside.get(stop).map(String::as_str).or_else(own)
    }

    pub(crate) fn reader<'a>(
        &self,
        row: Option<&'a str>,
        busy: bool,
        handle: &ScrollHandle,
    ) -> Reader<'a> {
        let scrolled = self.window.borrow().is_scrolled(handle);
        let owes_end = self.tail.as_ref().is_some_and(|tail| tail.owes_end);
        Reader {
            row,
            busy,
            searches: false,
            waits: false,
            scrolled,
            at_bottom: owes_end && !scrolled || ContentScrollInfo::measure(handle).is_at_end(),
        }
    }

    /// Whether the reader is at the end now, which can be after the last frame.
    pub(crate) fn follows(&self, row: Option<&str>, selects: bool, handle: &ScrollHandle) -> bool {
        let busy = self.is_read || row.is_some() && selects;
        let reader = self.reader(row, busy, handle);
        !busy
            && self
                .tail
                .as_ref()
                .map_or(reader.at_bottom, |tail| tail.is_at_end(reader))
    }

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

    /// Choose the rows to lay out, and where the held one goes. A row can
    /// become or stop being the first of its group, so its own top counts.
    pub(super) fn plan_table(
        &mut self,
        keys: Rc<[String]>,
        lengths: Vec<usize>,
        view: &View<'_>,
    ) -> (Plan, Option<(usize, Inset)>) {
        let headings = std::mem::take(&mut self.headings);
        let mut window = self.window.borrow_mut();
        let plan = window.plan(keys, lengths, view);
        let still = plan.steady.then_some((0, 0));
        self.held = plan.held.map(|held| (held.was, held.now)).or(still);
        let place = plan.held.map(|held| {
            let heading = headings.borrow().get(window.key(held.now)).copied();
            let top = px(held.top) + heading.unwrap_or_default();
            (held.now, Inset::At(top))
        });
        let reveals = plan.reveals.map(|(row, align)| (row, Inset::Align(align)));
        let place = reveals.or(place);
        (plan, place)
    }
}

// GPUI measures all the new children before prepaint. Read just the anchored
// child's layout ID before the scroller prepaints, then let it clamp normally.
pub(super) struct Anchor {
    layout: Rc<Cell<Option<LayoutId>>>,
    inset: Inset,
}

#[derive(Clone, Copy)]
pub(super) enum Inset {
    At(Pixels),
    Align(ScrollAlign),
}

impl Anchor {
    pub(super) fn on(row: &mut AnyElement, inset: Inset) -> Self {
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
                    let inset = match self.inset {
                        // A row that got lower than the part above the view
                        // would leave the view with all that is above it.
                        Inset::At(inset) => inset.max(px(1.) - row.size.height),
                        Inset::Align(align) => px(aligned_top(
                            align,
                            logical(viewport.size.height),
                            logical(row.size.height),
                        )),
                    };
                    let offset = viewport.top() - row.top() + inset;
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
