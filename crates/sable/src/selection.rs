//! Read and copy displayed text without adding ordinary focus stops.
//! Vim owns the selection. The shell supplies geometry, jumps, and pointer input.
use super::*;
use gpui::{Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, canvas};
use sable_core::core::Rect2D;
use std::{cell::RefCell, ops::Range};

#[path = "selection/document.rs"]
mod document;
#[path = "selection/engine.rs"]
mod engine;
#[path = "selection/hold.rs"]
mod hold;
#[path = "selection/record.rs"]
mod record;
use crate::row_window::{RowWindow, TextRows};
use document::{Document, distance};
use engine::TextVim;
pub(crate) use hold::ZoomHold;
pub(crate) use record::{
    Horizontal, RowMap, SidewaysBar, TextBook, card, line_boxes, passive, plain, rich, row, scope,
    sideways_bar, sideways_target, styled,
};

pub(super) struct Reading {
    vim: TextVim,
    pane: PaneId,
    saved: FocusSnapshot,
    // Keep the original grapheme so a horizontal scroll moves the preferred
    // column along with the source, even on a short intervening line.
    column: Option<usize>,
    pub(super) edge: Option<Dir2D>,
    // Extending into a live log pauses it, which can relabel the text around
    // it before the reader has seen the selection.
    settling: bool,
    /// Keys to handle once the rows for the first one are laid out.
    waiting: Vec<KeyDownEvent>,
    /// The selection holds rows of a long table that are not laid out.
    leaves_out: bool,
    pending_g: bool,
    pub(super) help_open: bool,
    pub(super) hints: Option<HintSession<String>>,
}

impl Reading {
    fn new(
        doc: &Document,
        pane: PaneId,
        saved: FocusSnapshot,
        caret: usize,
        store: &SharedRegisterStore,
    ) -> Self {
        Self {
            vim: TextVim::new(doc, store, caret),
            pane,
            saved,
            column: None,
            edge: None,
            settling: false,
            waiting: Vec::new(),
            leaves_out: false,
            pending_g: false,
            help_open: false,
            hints: None,
        }
    }

    pub(super) fn mode(&self) -> &'static str {
        if self.hints.is_some() {
            "TextHint"
        } else if self.vim.cursor().anchor.is_some() {
            "TextSelection"
        } else {
            "TextCursor"
        }
    }

    pub(super) fn badge(&self) -> &'static str {
        if self.hints.is_some() {
            "TEXT·FIND"
        } else if self.vim.cursor().anchor.is_some() {
            "SELECT"
        } else {
            "TEXT"
        }
    }

    pub(super) fn status(&self) -> String {
        let pane = self.pane.label();
        match self.vim.cursor().range().map(|r| r.len()) {
            Some(1) => format!("1 char · {pane}"),
            Some(n) if self.leaves_out => format!("{n}+ chars · {pane}"),
            Some(n) => format!("{n} chars · {pane}"),
            None => pane.to_owned(),
        }
    }

    pub(super) fn help(&self) -> &'static str {
        if self.help_open {
            "Esc back to text"
        } else if self.hints.is_some() {
            "Type a tag to jump · Esc cancel"
        } else if self.pending_g {
            "g start of text · Esc cancel"
        } else if let Some(edge) = self.edge {
            match edge {
                Dir2D::Up => "↑ Caret · Enter returns",
                Dir2D::Down => "↓ Caret · Enter returns",
                Dir2D::Left => "← Caret · Enter returns",
                Dir2D::Right => "→ Caret · Enter returns",
            }
        } else if self.vim.cursor().anchor.is_some() {
            "y/Ctrl+c copy · Esc clear · Ctrl+t exit · h/j/k/l extend · w/b word · f jump · ? help"
        } else {
            "v select · f jump · Esc exit · h/j/k/l move · w/b word · y copy block · ? help"
        }
    }

    // Esc dismisses one interaction at a time. The toggle goes straight back to controls.
    fn dismiss_one(&mut self, doc: &Document) -> bool {
        self.hints.take().is_some()
            || std::mem::take(&mut self.help_open)
            || std::mem::take(&mut self.pending_g)
            || self.vim.clear(doc)
    }

    fn copies(&self, ks: &Keystroke, ch: Option<char>) -> bool {
        let command = ks.modifiers.control || ks.modifiers.platform;
        self.hints.is_none() && (ch == Some('y') || command && ks.key == "c")
    }

    /// The ends of the text that a key goes to.
    fn ends(&self, ks: &Keystroke, ch: Option<char>) -> &'static [TextRows] {
        let command = ks.modifiers.control || ks.modifiers.platform;
        match ch {
            _ if self.hints.is_some() => &[],
            _ if command && ks.key == "a" => &[TextRows::First, TextRows::Last],
            _ if command => &[],
            Some('G') => &[TextRows::Last],
            Some('g') if self.pending_g => &[TextRows::First],
            _ => &[],
        }
    }

    fn key(&mut self, doc: &Document, ks: &Keystroke, ch: Option<char>, viewport: Rect2D) {
        let raw = ks.key.as_str();
        if let Some(hints) = &mut self.hints {
            if raw == "backspace" {
                hints.backspace();
            } else if let Some(ch) = ch {
                match hints.step_char(ch.to_ascii_lowercase()) {
                    HintStepOutcome::Resolved { id, .. } => {
                        if let Some(index) = id
                            .strip_prefix("text:")
                            .and_then(|i| i.parse::<usize>().ok())
                            && let Some(block) = doc.blocks.get(index)
                            && let Some(i) = block.cells.clone().find(|&i| doc.visible(i).is_some())
                        {
                            self.vim.move_to(doc, i, false);
                            self.column = None;
                        }
                        self.hints = None;
                    }
                    HintStepOutcome::Cancelled => self.hints = None,
                    _ => {}
                }
            }
            return;
        }

        let gg = std::mem::take(&mut self.pending_g);
        if ch == Some('?') {
            self.help_open = !self.help_open;
            return;
        }
        self.help_open = false;
        let i = self.vim.cursor().caret;
        let last = doc.cells.len() - 1;
        if (ks.modifiers.control || ks.modifiers.platform) && raw == "a" {
            self.column = None;
            self.vim.select(doc, Some(0), last);
            return;
        }
        let next = match (raw, ch) {
            ("up", _) | ("down", _) | (_, Some('j' | 'k')) => {
                let origin = *self.column.get_or_insert(i);
                let x = doc.cells[origin].rect.center().0;
                let next = doc.vertical(i, x, raw == "down" || ch == Some('j'));
                self.vim.move_to(doc, next, ks.modifiers.shift);
                return;
            }
            ("pageup", _) => doc.page(i, -1.),
            ("pagedown", _) => doc.page(i, 1.),
            ("u", _) if ks.modifiers.control => doc.page(i, -0.5),
            ("d", _) if ks.modifiers.control => doc.page(i, 0.5),
            ("left" | "right", _) => {
                self.column = None;
                self.vim.key(
                    doc,
                    if raw == "left" { 'h' } else { 'l' },
                    ks.modifiers.shift,
                );
                return;
            }
            ("home", _) | (_, Some('0')) => doc.edge(i, false),
            ("end", _) | (_, Some('$')) => doc.edge(i, true),
            (_, Some(key @ ('h' | 'l' | 'w' | 'b' | 'e' | 'v'))) => {
                if key != 'v' {
                    self.column = None;
                }
                self.vim.key(doc, key, false);
                return;
            }
            (_, Some('G')) => last,
            (_, Some('g')) if gg => 0,
            (_, Some('g')) => {
                self.pending_g = true;
                return;
            }
            (_, Some('V')) => {
                self.column = None;
                self.vim
                    .select(doc, Some(doc.edge(i, false)), doc.edge(i, true));
                return;
            }
            (_, Some('f')) => {
                self.hints = doc.hints(viewport);
                return;
            }
            _ => return,
        };
        self.column = None;
        self.vim.move_to(
            doc,
            next,
            ks.modifiers.shift && matches!(raw, "home" | "end" | "pageup" | "pagedown"),
        );
    }
}

pub(super) struct Drag {
    pane: PaneId,
    point: Point<Pixels>,
    boundary: usize,
    moved: bool,
    scrolling: Option<Task<()>>,
    pointer: Point<Pixels>,
    after_scroll: bool,
}

impl<A: ModalApp> ModalShell<A> {
    /// The long tables in a text, whose rows away from the view have none.
    fn long_tables(&self, doc: &Document) -> HashMap<Rc<str>, Rc<RefCell<RowWindow>>> {
        let areas: HashSet<_> = (doc.blocks.iter())
            .filter_map(|block| block.area.clone())
            .collect();
        areas
            .into_iter()
            .filter_map(|area| {
                let window = &self.logs.get(&format!("clip:table:{area}"))?.window;
                window.borrow().is_partial().then(|| (area, window.clone()))
            })
            .collect()
    }

    fn leaves_out(&self, doc: &Document, cells: Range<usize>) -> bool {
        self.long_tables(doc).iter().any(|(area, window)| {
            doc.rows_in(area, &cells)
                .is_some_and(|(first, last)| window.borrow().leaves_out(first, last))
        })
    }

    fn reading_pane(&self) -> PaneId {
        if self.active_pane == PaneId::Toolbar {
            PaneId::Main
        } else {
            self.active_pane
        }
    }

    pub(super) fn exit_text(&mut self, cx: &App) {
        self.text_drag = None;
        if let Some(read) = self.reading.take()
            && self
                .controls
                .iter()
                .any(|c| c.id.as_str() == read.saved.target_id)
        {
            self.restore_focus(read.saved);
            self.reveal_focused_in_scroll(cx);
        }
    }

    fn reveal_clipped_caret(doc: &Document, i: usize) {
        let full = doc.cells[i].rect;
        let whole = doc
            .visible(i)
            .is_some_and(|seen| seen.h + 0.5 >= full.h && seen.w + 0.5 >= full.w);
        if !whole {
            Self::reveal_caret(doc, i);
        }
    }

    fn reveal_caret(doc: &Document, i: usize) {
        let cell = doc.cells[i];
        let block = &doc.blocks[cell.block];
        // Scroll the reading cursor independently. Focus stays parked on the
        // original control until exit, even when it is currently offscreen.
        if let Some(handle) = &block.scroll {
            let bounds = handle.bounds();
            let offset = handle.offset();
            let max = logical(handle.max_offset().y).abs();
            let next = if i == 0 {
                Some(0.)
            } else if i + 1 == doc.cells.len() {
                Some(-max)
            } else {
                compute_reveal_offset_y(
                    cell.rect.y,
                    cell.rect.bottom(),
                    logical(bounds.top()),
                    logical(bounds.bottom()),
                    logical(offset.y),
                    max,
                    4.,
                )
            };
            if let Some(y) = next {
                handle.set_offset(point(offset.x, px(y)));
            }
        }
        if let Some(handle) = &block.pan {
            let bounds = handle.bounds();
            let offset = handle.offset();
            if let Some(x) = compute_reveal_offset_y(
                cell.rect.x,
                cell.rect.right(),
                logical(bounds.left()),
                logical(bounds.right()),
                logical(offset.x),
                logical(handle.max_offset().x).abs(),
                4.,
            ) {
                handle.set_offset(point(px(x), offset.y));
            }
        }
    }

    // Only a log containing the caret or part of a selection should pause.
    pub(super) fn track_text_layout(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> HashMap<Rc<str>, Vec<TextRows>> {
        let Some(read) = &self.reading else {
            return HashMap::new();
        };
        let before = self.bounds_book.text.document(read.pane);
        let cursor = read.vim.cursor();
        let mut areas: HashMap<Rc<str>, Vec<TextRows>> = HashMap::new();
        if cursor.matches(&before) {
            let range = cursor.range().unwrap_or(cursor.caret..cursor.caret + 1);
            for area in before
                .blocks_for(range.clone())
                .iter()
                .filter_map(|b| b.area.clone())
            {
                areas.entry(area).or_default();
            }
            let place = |at: usize| {
                let cell = before.cells[at];
                (
                    before.blocks[cell.block].area.clone(),
                    cell.rect.y..cell.rect.bottom(),
                )
            };
            let (caret, y) = place(cursor.caret);
            let mut rows = vec![(caret, TextRows::Around(y))];
            rows.extend(
                cursor
                    .anchor
                    .map(|at| (place(at).0, TextRows::At(place(at).1))),
            );
            if let Some(key) = read.waiting.first() {
                let (ks, ch) = (&key.keystroke, Self::printable_char(&key.keystroke));
                let copies = read.copies(ks, ch);
                for (area, _) in self.long_tables(&before) {
                    let ends = read.ends(ks, ch).iter().cloned();
                    rows.extend(ends.map(|row| (Some(area.clone()), row)));
                    if copies {
                        let (first, last) = (place(range.start), place(range.end - 1));
                        let ours = |of: &Option<Rc<str>>| of.as_ref() == Some(&area);
                        let start = if ours(&first.0) {
                            first.1.start
                        } else {
                            f32::NEG_INFINITY
                        };
                        let end = if ours(&last.0) {
                            last.1.end
                        } else {
                            f32::INFINITY
                        };
                        rows.push((Some(area), TextRows::Between(start..end)));
                    }
                }
            }
            for (area, row) in rows {
                if let Some(area) = area {
                    areas.entry(area).or_default().push(row);
                }
            }
        }
        let viewport = self.bounds_book.viewport();
        let resized = logical(window.viewport_size().width).max(1.) != viewport.w
            || logical(window.viewport_size().height).max(1.) != viewport.h
            || self.display_scale != window.scale_factor();
        // A key can arrive between this frame and the deferred call. It waits
        // for the rows of the next one.
        let waited = !read.waiting.is_empty();
        let weak = cx.entity().downgrade();
        window.defer(cx, move |_, cx| {
            let _ = weak.update(cx, |shell, cx| {
                let Some(pane) = shell.reading.as_ref().map(|read| read.pane) else {
                    return;
                };
                let doc = shell.bounds_book.text.document(pane);
                let tables = shell.long_tables(&doc);
                let long = !tables.is_empty();
                // Drawing other rows of a long table is no change of its text.
                let only_scrolled = long && tables.values().all(|table| table.borrow().steady);
                let Some(read) = shell.reading.as_mut() else {
                    return;
                };
                if !shell.overlays.is_empty() || !shell.mode.is_quiescent() {
                    shell.reading = None;
                    shell.text_drag = None;
                    cx.notify();
                    return;
                }
                let changed = resized || !before.same_source(&doc);
                let settling = read.settling;
                read.settling &= changed;
                if !read.vim.cursor().matches(&before)
                    || (changed
                        && read
                            .vim
                            .remap(&before, &doc, &shell.register_store, long)
                            .or_else(|| {
                                settling.then(|| {
                                    read.vim.reselect(&before, &doc, &shell.register_store)
                                })?
                            })
                            .is_none())
                {
                    shell.exit_text(cx);
                    shell.set_status("Text changed · Ctrl+t to start again".into());
                    cx.notify();
                    return;
                }
                let cursor = read.vim.cursor();
                // A long table draws other rows as it scrolls, so the place
                // where a drag began gets another number.
                if changed
                    && let Some(mut drag) = shell.text_drag.take()
                    && long
                    && !resized
                    && let Some(start) = cursor
                        .anchor
                        .map(|anchor| anchor + usize::from(cursor.caret < anchor))
                        .or_else(|| doc.remap(&before, drag.boundary))
                {
                    drag.boundary = start;
                    shell.text_drag = Some(drag);
                }
                if changed && shell.text_drag.is_none() {
                    read.column = None;
                    if resized || !only_scrolled {
                        Self::reveal_clipped_caret(&doc, read.vim.cursor().caret);
                    }
                    cx.notify();
                }
                let cells = read.vim.cursor().range();
                if waited && !read.waiting.is_empty() {
                    let key = read.waiting.remove(0);
                    let waiting = std::mem::take(&mut read.waiting);
                    shell.press_text_key(&key, &doc, cx);
                    for key in waiting {
                        shell.handle_text_key(&key, cx);
                    }
                    return;
                }
                let leaves_out = cells.is_some_and(|cells| shell.leaves_out(&doc, cells));
                let Some(read) = shell.reading.as_mut() else {
                    return;
                };
                if std::mem::replace(&mut read.leaves_out, leaves_out) != leaves_out {
                    cx.notify();
                }
                let edge = doc
                    .caret_edge(read.vim.cursor().caret)
                    .map(|(direction, _)| direction);
                if edge != read.edge {
                    read.edge = edge;
                    cx.notify();
                }
                if read.hints.is_some() {
                    let next = doc.hints(shell.bounds_book.viewport());
                    let same = read
                        .hints
                        .as_ref()
                        .zip(next.as_ref())
                        .is_some_and(|(old, new)| {
                            old.items.len() == new.items.len()
                                && old.items.iter().zip(&new.items).all(|(a, b)| {
                                    a.id == b.id && a.rect == b.rect && a.label == b.label
                                })
                        });
                    if !same {
                        read.hints = next;
                        cx.notify();
                    }
                }
                if let Some(drag) = &mut shell.text_drag
                    && std::mem::take(&mut drag.after_scroll)
                {
                    let at = drag.pointer;
                    shell.extend_drag(at, cx);
                    shell.drag_scroll(at, cx);
                }
            });
        });
        areas
    }

    pub(super) fn text_caret_bounds(&self) -> Option<Rect2D> {
        let reading = self.reading.as_ref()?;
        let doc = self.bounds_book.text.document(reading.pane);
        if !reading.vim.cursor().matches(&doc) {
            return None;
        }
        let i = reading.vim.cursor().caret;
        doc.visible(i)
            .or_else(|| doc.caret_edge(i).map(|(_, marker)| marker))
    }

    pub(super) fn text_note_bounds(&self) -> Option<Rect2D> {
        let reading = self.reading.as_ref()?;
        let doc = self.bounds_book.text.document(reading.pane);
        let i = reading.vim.cursor().caret;
        doc.visible(i).or_else(|| doc.reading_area(i))
    }

    fn press_text_key(&mut self, event: &KeyDownEvent, doc: &Document, cx: &mut Context<Self>) {
        cx.notify();
        let viewport = self.bounds_book.viewport();
        let Some(read) = self.reading.as_mut() else {
            return;
        };
        let (ks, ch) = (&event.keystroke, Self::printable_char(&event.keystroke));
        if read.copies(ks, ch) {
            read.pending_g = false;
            read.help_open = false;
            read.column = None;
            let status = if let Some(value) = read.vim.yank(doc) {
                cx.write_to_clipboard(ClipboardItem::new_string(value));
                Self::reveal_caret(doc, read.vim.cursor().caret);
                "Copied text · Esc exit · v select"
            } else {
                "Nothing to copy"
            };
            self.set_status(status.into());
            return;
        }
        let previous = read.vim.cursor().caret;
        read.key(doc, ks, ch, viewport);
        if read.vim.cursor().caret != previous {
            read.settling = true;
            Self::reveal_caret(doc, read.vim.cursor().caret);
        }
    }

    /// Whether a key needs the text of rows that are not laid out.
    fn waits_for_rows(&self, event: &KeyDownEvent, doc: &Document) -> bool {
        let Some(read) = &self.reading else {
            return false;
        };
        let (ks, ch) = (&event.keystroke, Self::printable_char(&event.keystroke));
        if read.copies(ks, ch) {
            let cells = read.vim.cursor().range();
            return cells.is_some_and(|cells| self.leaves_out(doc, cells));
        }
        !read.ends(ks, ch).is_empty() && !self.long_tables(doc).is_empty()
    }

    pub(super) fn handle_text_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let ks = &event.keystroke;
        let raw = ks.key.as_str();
        let ch = Self::printable_char(ks);
        let toggle = raw == "t" && ks.modifiers == gpui::Modifiers::control();
        // A held toggle must not switch back when the key starts repeating.
        if toggle && event.is_held && (self.reading.is_some() || self.normal_hints_available()) {
            return true;
        }
        if let Some(read) = self.reading.as_mut() {
            self.text_drag = None;
            let doc = self.bounds_book.text.document(read.pane);
            let mut status = "";
            if !read.vim.cursor().matches(&doc) {
                self.exit_text(cx);
                status = "Text changed · Ctrl+t to start again";
            } else if toggle || raw == "escape" {
                if toggle || !read.dismiss_one(&doc) {
                    self.exit_text(cx);
                }
            } else if read.edge.is_some()
                && read.hints.is_none()
                && !read.help_open
                && matches!(raw, "enter" | "return")
            {
                read.pending_g = false;
                Self::reveal_caret(&doc, read.vim.cursor().caret);
            } else if !read.waiting.is_empty() {
                read.waiting.push(event.clone());
            } else if self.waits_for_rows(event, &doc) {
                if let Some(read) = &mut self.reading {
                    read.waiting = vec![event.clone()];
                }
            } else {
                self.set_status(String::new());
                self.press_text_key(event, &doc, cx);
                return true;
            }
            self.set_status(status.into());
            cx.notify();
            return true;
        }
        if !self.normal_hints_available()
            || !(toggle || (ch == Some('v') && self.focused_row().is_none()))
        {
            return false;
        }
        let pane = self.reading_pane();
        let doc = self.bounds_book.text.document(pane);
        let origin = self
            .bounds_book
            .anchor(&self.focused_id)
            .unwrap_or(self.bounds_book.viewport());
        let (x, y) = origin.badge_anchor();
        if let Some(at) = doc.nearest(x, y) {
            let cursor = self
                .focused_control()
                .and_then(|row| row.cell_index(self.part))
                .and_then(|column| {
                    doc.blocks
                        .iter()
                        .filter_map(|block| {
                            let i = block.cells.start;
                            (doc.same_line(at, i) && doc.visible(i).is_some()).then_some(i)
                        })
                        .nth(column)
                })
                .or_else(|| {
                    self.focused_control()?.paragraph.as_ref()?;
                    doc.nearest(origin.x + 1., origin.y + origin.h / 2.)
                })
                .unwrap_or_else(|| {
                    (doc.edge(at, false)..=at)
                        .find(|&i| doc.visible(i).is_some())
                        .unwrap_or(at)
                });
            if doc.visible(cursor).is_some() {
                Self::reveal_clipped_caret(&doc, cursor);
            }
            self.set_status(String::new());
            self.reading = Some(Reading::new(
                &doc,
                pane,
                self.snapshot_focus(),
                cursor,
                &self.register_store,
            ));
        } else {
            self.set_status("No readable text in this pane".into());
        }
        cx.notify();
        true
    }
}

impl<A: ModalApp> ModalShell<A> {
    fn text_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.text_drag = None;
        if self.click_again {
            self.set_status(String::new());
            cx.notify();
        }
        if !self.normal_hints_available() || self.feedback.as_ref().is_some_and(|f| f.active) {
            return;
        }
        let p = event.position;
        let x = logical(p.x);
        let y = logical(p.y);
        // Entering an editable field is safe on the first click. Leaving
        // the shell in Normal would interpret the first letters as commands.
        // A separate button still requires a new press after leaving text.
        if self.reading.is_some()
            && let Some(field) = self.control_at(x, y)
            && matches!(field.kind, TargetKind::VimField { .. })
        {
            let id = field.id.as_str().to_owned();
            self.reading = None;
            self.click_vim_field(id, p, cx);
            cx.notify();
            return;
        }
        let Some(pane) = self
            .reading
            .as_ref()
            .map(|r| r.pane)
            .or_else(|| self.bounds_book.text.pane_at(x, y))
        else {
            return;
        };
        let doc = self.bounds_book.text.document(pane);
        if self
            .reading
            .as_ref()
            .is_some_and(|r| !r.vim.cursor().matches(&doc))
        {
            self.exit_text(cx);
            self.set_status("Text changed · Ctrl+t to start again".into());
            cx.notify();
            return;
        }
        let hit = doc.nearest(x, y).filter(|&i| {
            let block = &doc.blocks[doc.cells[i].block];
            (self.reading.is_some() || block.draggable) && distance(doc.cells[i].rect, x, y) == 0.
        });
        // The row opens on the second click, whichever word is under it.
        if self.reading.is_none()
            && event.click_count >= 2
            && self
                .control_at(x, y)
                .is_some_and(|c| c.opens_on_double_click)
        {
            return;
        }
        let Some(i) = hit else {
            if let Some(read) = &mut self.reading {
                let inside = |id: &str| {
                    self.bounds_book
                        .get(id)
                        .is_some_and(|r| distance(r, x, y) == 0.)
                        && self.bounds_book.point_in_clip(id, x, y)
                };
                // The gaps between lines and the unused margins of a scroll
                // area belong to the reading surface. A control is an exit.
                let control = self
                    .controls
                    .iter()
                    .find(|c| !c.kind.is_bar() && inside(c.id.as_str()))
                    // A row's label is its stable key, not text on screen.
                    .map(|c| match c.kind {
                        TargetKind::CollectionRow { .. } => "this row".to_owned(),
                        _ => c.label.clone(),
                    });
                let mut again = None;
                if inside(pane.region_target_id()) && control.is_none() {
                    read.dismiss_one(&doc);
                } else {
                    self.exit_text(cx);
                    again = control;
                }
                self.set_status(
                    again
                        .as_ref()
                        .map_or_else(String::new, |label| format!("Click again for {label}")),
                );
                self.click_again = again.is_some();
                cx.notify();
            }
            return;
        };
        if event.modifiers.shift
            && let Some(read) = &mut self.reading
        {
            read.settling = true;
            read.vim.move_to(&doc, i, true);
            read.column = None;
            read.hints = None;
            read.help_open = false;
            read.pending_g = false;
            self.set_status(String::new());
            cx.notify();
            return;
        }
        let at = doc.boundary(i, x);
        self.text_drag = Some(Drag {
            pane,
            point: p,
            boundary: at,
            moved: false,
            scrolling: None,
            pointer: p,
            after_scroll: false,
        });
        if self.reading.is_some() || event.click_count >= 2 {
            self.set_status(String::new());
            let saved = self.snapshot_focus();
            let read = self
                .reading
                .get_or_insert_with(|| Reading::new(&doc, pane, saved, i, &self.register_store));
            if event.click_count > 2 {
                let block = &doc.blocks[doc.cells[i].block];
                read.vim
                    .select(&doc, Some(block.cells.start), block.cells.end - 1);
            } else if event.click_count == 2 {
                read.vim.select_word(&doc, i);
            } else {
                read.vim.select(&doc, None, i);
            }
            read.column = None;
            read.hints = None;
            read.help_open = false;
            read.pending_g = false;
            cx.notify();
        }
    }

    fn extend_drag(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.text_drag else {
            return;
        };
        if !drag.moved && (p.x - drag.point.x).abs() < px(3.) && (p.y - drag.point.y).abs() < px(3.)
        {
            return;
        }
        drag.moved = true;
        let pane = drag.pane;
        let doc = self.bounds_book.text.document(pane);
        let Some(i) = doc.drag_target(logical(p.x), logical(p.y)) else {
            return;
        };
        let a = drag.boundary.min(doc.cells.len());
        let b = doc.boundary(i, logical(p.x));
        if a == b {
            if let Some(read) = &mut self.reading {
                read.vim.select(&doc, None, i);
                cx.notify();
            }
            return;
        }
        let (anchor, caret) = if a < b { (a, b - 1) } else { (a - 1, b) };
        if self.reading.is_none() {
            self.set_status(String::new());
            self.reading = Some(Reading::new(
                &doc,
                pane,
                self.snapshot_focus(),
                caret,
                &self.register_store,
            ));
        }
        if let Some(read) = &mut self.reading {
            read.settling = true;
            read.vim.select(&doc, Some(anchor), caret);
            cx.notify();
        }
    }

    // Keep extending even if the pointer stops at the viewport edge. Each
    // tick uses the layout after the previous scroll. Dropping the drag or
    // moving back into the page cancels the outstanding tick.
    fn drag_scroll(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.text_drag else {
            return;
        };
        drag.pointer = at;
        let Some(read) = &self.reading else { return };
        if !drag.moved {
            return;
        }
        let doc = self.bounds_book.text.document(drag.pane);
        let Some(cell) = doc.cells.get(read.vim.cursor().caret) else {
            return;
        };
        let Some(handle) = doc.blocks[cell.block].scroll.clone() else {
            return;
        };
        let clip = handle.bounds();
        let band = px(16.);
        let rate =
            (at.y - clip.bottom() + band).max(px(0.)) + (at.y - clip.top() - band).min(px(0.));
        let step = rate.clamp(px(-24.), px(24.));
        let offset = handle.offset();
        let next = (offset.y - step).clamp(-handle.max_offset().y.abs(), px(0.));
        if (next - offset.y).abs() < px(0.25) {
            drag.scrolling = None;
            return;
        }
        if drag.scrolling.is_some() {
            return;
        }
        let timer = cx.background_executor().timer(Duration::from_millis(30));
        drag.scrolling = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(drag) = &mut shell.text_drag {
                    drag.scrolling = None;
                    drag.after_scroll = true;
                    handle.set_offset(point(offset.x, next));
                    cx.notify();
                }
            });
        }));
    }

    fn text_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.pressed_button == Some(MouseButton::Left) {
            self.extend_drag(ev.position, cx);
            self.drag_scroll(ev.position, cx);
        } else {
            self.text_drag = None;
        }
    }

    fn text_mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.extend_drag(ev.position, cx);
        self.text_drag = None;
    }

    // Once a drag starts the reading layer covers app controls. GPUI
    // dispatches pointer movement to that layer instead of the covered root.
    pub(super) fn text_pointer_events<T: InteractiveElement>(element: T, cx: &Context<Self>) -> T {
        element
            .on_mouse_down(MouseButton::Left, cx.listener(Self::text_mouse_down))
            .on_mouse_move(cx.listener(Self::text_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::text_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::text_mouse_up))
    }

    pub(super) fn text_overlay(&self, cx: &Context<Self>) -> Option<Div> {
        let reading = self.reading.as_ref()?;
        let cursor = reading.vim.cursor().clone();
        let pane = reading.pane;
        let book = self.bounds_book.text.clone();
        let mut layer = div()
            .absolute()
            .inset_0()
            .id("sable-reading")
            .block_mouse_except_scroll()
            // This layer also occludes the root capture listener. A second
            // press after dismissing text help still belongs to that panel.
            .capture_any_mouse_down(cx.listener(Self::capture_press))
            .cursor_text();
        if let Some(hints) = reading.hints.clone() {
            layer = layer.child(HintOverlay::for_text(hints));
        }
        let help = reading.help_open;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(Self::text_pointer_events(layer, cx))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, cx| {
                            book.document(pane).paint(&cursor, window, cx);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .when(help, |layer| {
                    let entries = [
                        ("h j k l", "Move / arrows"),
                        ("w b e", "By word"),
                        ("0 $", "Line start / end"),
                        ("gg G", "First / last"),
                        ("f", "Jump to text"),
                        ("Enter", "Return to caret"),
                        ("v", "Extend / clear"),
                        ("V", "Select line"),
                        ("Ctrl+a", "Select all"),
                        ("y", "Copy · or Ctrl+c"),
                        ("Esc", "Back one step"),
                        ("Ctrl+t", "Exit text"),
                    ]
                    .map(|(key, label)| WhichKeyEntry {
                        key: key.into(),
                        label: label.into(),
                        group: false,
                    });
                    layer.child(
                        Self::key_panel(cx)
                            .absolute()
                            .bottom(px(26.))
                            .left_0()
                            .right_0()
                            .child(SableWhichKey::new(
                                "Text · y copies a selection or block",
                                entries.into(),
                            )),
                    )
                }),
        )
    }
}

#[cfg(test)]
#[path = "selection/tests.rs"]
mod tests;
