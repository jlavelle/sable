use std::{cell::Cell, ops::Range, rc::Rc};

use unicode_segmentation::UnicodeSegmentation;

use crate::scale::{logical, px, stroke};
use crate::theme::{FontSize, Space, ThemeExt as _};
use gpui::{
    App, AppContext as _, Bounds, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, GlobalElementId, Hsla, InteractiveElement, IntoElement,
    Keystroke, LayoutId, MouseButton, MouseDownEvent, PaintQuad, ParentElement, Pixels, Point,
    RenderOnce, ShapedLine, SharedString, Style, Styled, TextAlign, TextRun, UTF16Selection,
    Window, canvas, div, fill, point, relative, size,
};
use vim_engine_rs::{
    engine::{EngineConfig, Mode, Region, VimEngine},
    pos::Pos,
    registers::{
        MemoryClipboard, RegisterKind, RegisterValue, Registers, SharedRegisterStore,
        memory_register_store,
    },
    utf8::{byte_to_char, char_len, char_to_byte},
};

use sable_core::core::{Dir2D, EmbeddedVimSubmode, FieldCoupling, Rect2D};

// Sable publishes to the system clipboard through GPUI. The engine owns
// register zero and the meaning of the unnamed register, including UI yanks.
fn shared_registers(store: &SharedRegisterStore) -> Registers {
    Registers::with_store(Box::new(MemoryClipboard::new()), store.clone())
}

pub fn yank_into_shared_store(store: &SharedRegisterStore, text: &str, linewise: bool) {
    let kind = if linewise {
        RegisterKind::Line
    } else {
        RegisterKind::Char
    };
    shared_registers(store).yank(None, RegisterValue::new(text, kind), false);
}

pub fn read_unnamed_register(store: &SharedRegisterStore) -> Option<String> {
    shared_registers(store)
        .get('"', false)
        .map(|value| value.text)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VimKeyOutcome {
    Handled,
    PropagateForIme,
    ExitToUiNormal,
    SubmitAndExit(String),
    SpillVertical(Dir2D),
}

/// Each painted row remembers its origin in the unmodified Vim buffer.
struct ShapedRow {
    line: usize,
    start_col: usize,
    shaped: ShapedLine,
}

impl ShapedRow {
    fn at_x(&self, x: Pixels, continues: bool, insertion: bool) -> Pos {
        let text = self.shaped.text.as_ref();
        // A block targets the character under the pointer. The thin caret
        // belongs to the nearer edge, including the end of the line.
        let byte = if insertion {
            self.shaped.closest_index_for_x(x)
        } else {
            self.shaped.index_for_x(x).unwrap_or(text.len())
        };
        // The end of a soft row is the start of the next. Clicking the
        // trailing margin should stay on the clicked row.
        let start = if byte >= text.len() && !continues {
            text.len()
        } else {
            text.grapheme_indices(true)
                .take_while(|(i, _)| *i <= byte)
                .last()
                .map_or(0, |(i, _)| i)
        };
        Pos::new(self.line, self.start_col + byte_to_char(text, start))
    }

    fn x_for_col(&self, col: usize) -> Pixels {
        self.shaped.x_for_index(char_to_byte(
            &self.shaped.text,
            col.saturating_sub(self.start_col),
        ))
    }
}

fn visual_row(rows: &[ShapedRow], pos: Pos) -> Option<usize> {
    rows.iter()
        .rposition(|row| row.line == pos.row && row.start_col <= pos.col)
}

#[test]
fn the_scroll_thumb_covers_the_visible_part() {
    let track = Bounds::new(point(px(5.), px(10.)), size(px(3.), px(100.)));
    let thumb = scroll_thumb(track, 6, 4, 10).unwrap();
    assert_eq!(thumb.origin, point(px(5.), px(70.)));
    assert_eq!(thumb.bottom(), track.bottom());
    assert!(scroll_thumb(track, 0, 4, 4).is_none());
}

#[test]
fn click_the_character_under_a_block_cursor_or_the_nearest_insertion_boundary() {
    use vim_engine_rs::registers::memory_register_store;
    gpui::TestAppContext::single()
        .add_empty_window()
        .update(|win, _| {
            let text = "07:16.";
            for (coupling, entry, col) in [
                (FieldCoupling::TwoTier, None, 4),
                (FieldCoupling::Seamless, None, 5),
                (FieldCoupling::Seamless, Some(None), 4),
                (FieldCoupling::TwoTier, Some(Some("i")), 5),
                (FieldCoupling::DirectInsert, None, 5),
            ] {
                let shaped = win.text_system().shape_line(
                    text.into(),
                    px(14.),
                    &[win.text_style().to_run(text.len())],
                    None,
                );
                let left = shaped.x_for_index(4);
                let right = shaped.x_for_index(5);
                assert!(left < right);
                let mut st = VimInputState::single_line(text, memory_register_store());
                st.last_rows.push(ShapedRow {
                    line: 0,
                    start_col: 0,
                    shaped,
                });
                st.last_bounds = Some(Bounds::new(point(px(0.), px(0.)), size(px(180.), px(22.))));
                st.last_line_height = px(22.);
                if let Some(cmd) = entry {
                    st.enter_edit(cmd);
                }
                st.click_at(point(left + (right - left) * 0.8, px(10.)), coupling);
                assert_eq!(st.cursor(), Pos::new(0, col));
            }
        });
}

#[test]
fn delete_to_start_reaches_the_whole_value_after_returning() {
    use vim_engine_rs::registers::memory_register_store;
    gpui::TestAppContext::single()
        .add_empty_window()
        .update(|win, _| {
            for (way, keys) in [
                ("keyboard", "<C-u>"),
                ("keyboard after Esc", "<C-u>"),
                ("keyboard after Esc", "<C-w>"),
                ("untouched", "<C-u>"),
                ("click", "<C-u>"),
                ("same session", "<C-u>"),
                ("click after Esc", "<C-u>"),
                ("click after Esc", "<C-w>"),
            ] {
                let mut st = VimInputState::single_line("10", memory_register_store());
                st.last_rows.push(ShapedRow {
                    line: 0,
                    start_col: 0,
                    shaped: win.text_system().shape_line(
                        "10".into(),
                        px(14.),
                        &[win.text_style().to_run(2)],
                        None,
                    ),
                });
                st.last_bounds = Some(Bounds::new(point(px(0.), px(0.)), size(px(180.), px(22.))));
                st.last_line_height = px(22.);
                if way == "same session" {
                    st.enter_edit(Some("i"));
                    st.handle_notation("<Home>", FieldCoupling::Seamless);
                } else if way != "untouched" {
                    st.enter_edit(Some("A"));
                    if way.ends_with("after Esc") {
                        st.handle_notation("<Esc>", FieldCoupling::Seamless);
                    }
                    st.exit_edit();
                }
                if way.starts_with("keyboard") || way == "untouched" {
                    st.enter_edit(Some("i"));
                } else {
                    st.click_at(point(px(170.), px(10.)), FieldCoupling::Seamless);
                }
                assert_eq!(st.cursor(), Pos::new(0, 2), "{way}");
                st.handle_notation(keys, FieldCoupling::Seamless);
                st.handle_notation("5", FieldCoupling::Seamless);
                assert_eq!(st.lines().join("\n"), "5", "{way} {keys}");
            }
        });
}

/// Where Esc left the block. The insertion point is one to its right until
/// the block moves or x and u change the text under it.
struct LeftInsert {
    block: Pos,
    insertion: Pos,
    lines: Vec<String>,
}

impl LeftInsert {
    fn still_holds(&self, engine: &VimEngine) -> bool {
        self.block == engine.core.cursor() && self.lines == engine.core.lines()
    }
}

pub struct VimInputState {
    engine: VimEngine,
    marked: Option<ime::Marked>,
    store: SharedRegisterStore,
    multiline: bool,
    rows: usize,
    placeholder: SharedString,
    monospace: bool,
    active_edit: bool,
    // Esc leaves the Vim block on the preceding character. Returning to
    // the field should continue at the actual insertion point.
    insertion: Option<Pos>,
    left_insert: Option<LeftInsert>,
    entered_with: String,
    superseded: bool,
    /// Whether the user typed since the field opened.
    pub(crate) typed: bool,
    /// Set while the shell drops what the operator types.
    held: Rc<Cell<bool>>,
    // Hold the physical prefix until its second key. Otherwise the Esc
    // used on blur becomes a literal escape character in the draft.
    quote_next: bool,
    soft_wrap: bool,
    first_row: usize,
    visible_rows: usize,
    // Manual scrolling parks the viewport until the next edit or motion.
    // Accumulate fractional rows from precise trackpad deltas.
    wheel_remainder: Option<f32>,
    scroll_x: Pixels,
    preferred_x: Option<f32>,
    last_rows: Vec<ShapedRow>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
}

impl VimInputState {
    pub fn single_line(initial: impl Into<String>, store: SharedRegisterStore) -> Self {
        Self::new_inner(initial.into(), false, 1, store)
    }

    pub fn multiline(initial: impl Into<String>, rows: usize, store: SharedRegisterStore) -> Self {
        Self::new_inner(initial.into(), true, rows, store)
    }

    fn new_inner(
        initial: String,
        multiline: bool,
        rows: usize,
        store: SharedRegisterStore,
    ) -> Self {
        let clean = if multiline {
            initial
        } else {
            initial.replace('\n', " ")
        };
        let engine = Self::engine(clean, rows.max(1), store.clone());
        let insertion = (!multiline).then(|| Self::line_end(&engine));
        Self {
            engine,
            marked: None,
            store,
            multiline,
            rows: rows.max(1),
            placeholder: SharedString::default(),
            monospace: false,
            active_edit: false,
            insertion,
            left_insert: None,
            entered_with: String::new(),
            superseded: false,
            typed: false,
            held: Rc::default(),
            quote_next: false,
            soft_wrap: false,
            first_row: 0,
            visible_rows: 0,
            wheel_remainder: None,
            scroll_x: px(0.),
            preferred_x: None,
            last_rows: Vec::new(),
            last_bounds: None,
            last_line_height: px(18.0),
        }
    }

    pub(crate) fn held_by(mut self, held: &Rc<Cell<bool>>) -> Self {
        self.held = held.clone();
        self
    }

    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub(crate) fn shown_placeholder(&self) -> Option<SharedString> {
        let is_empty = matches!(self.lines(), [line] if line.is_empty());
        (is_empty && !self.active_edit && !self.placeholder.is_empty())
            .then(|| self.placeholder.replace(['\n', '\r'], " ").into())
    }

    pub fn monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    /// Wrap at the painted width and keep the insertion point in view.
    pub fn soft_wrap(mut self, enabled: bool) -> Self {
        self.soft_wrap = enabled && self.multiline;
        self
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    pub fn is_active_edit(&self) -> bool {
        self.active_edit
    }

    pub(crate) fn takes_tab(&self) -> bool {
        self.quote_next
            || !self.engine.core.is_idle()
            || self.engine.core.cmdline.is_some()
            || self.engine.core.completion.is_some()
    }

    pub(crate) fn literal_pending(&self) -> bool {
        self.quote_next
    }

    pub(crate) fn cancel_literal(&mut self) {
        self.quote_next = false;
    }

    pub fn value(&mut self) -> String {
        if self.marked.is_some() {
            self.display_value()
        } else {
            self.engine.core.text()
        }
    }

    pub fn lines(&self) -> &[String] {
        self.marked
            .as_ref()
            .map_or_else(|| self.engine.core.lines(), |m| m.lines.as_slice())
    }

    pub fn display_value(&self) -> String {
        self.lines().join("\n")
    }

    /// One line shows a line break as a space.
    pub(crate) fn shows(&self, value: &str) -> bool {
        let shown = self.display_value();
        shown == value || !self.multiline && shown == value.replace('\n', " ")
    }

    pub fn set_value(&mut self, next: &str) {
        let clean = if self.multiline {
            next.to_owned()
        } else {
            next.replace('\n', " ")
        };
        let engine = Self::engine(clean, self.rows.max(1), self.store.clone());
        // A short value is usually replaced or extended, so start after it.
        // A long message still opens at its beginning.
        self.insertion = (!self.multiline).then(|| Self::line_end(&engine));
        self.left_insert = None;
        self.engine = engine;
        self.cancel_literal();
        self.marked = None;
        self.first_row = 0;
        self.wheel_remainder = None;
        self.scroll_x = px(0.);
        self.preferred_x = None;
        self.last_rows.clear();
    }

    /// Go on as a field of the other kind with the same text, caret and mode.
    /// False when one line cannot hold the text.
    pub(crate) fn change_kind(&mut self, multiline: bool, app_value: &str) -> bool {
        let next = if self.active_edit { "" } else { app_value };
        if !multiline && (self.lines().len() > 1 || next.contains('\n')) {
            return false;
        }
        self.multiline = multiline;
        self.soft_wrap = multiline;
        if !multiline {
            self.rows = 1;
        }
        self.first_row = 0;
        self.scroll_x = px(0.);
        self.last_rows.clear();
        if multiline && app_value.contains('\n') {
            self.restore_breaks(app_value);
        }
        true
    }

    fn line_end(engine: &VimEngine) -> Pos {
        Pos::new(0, engine.core.lines().first().map_or(0, |s| char_len(s)))
    }

    // The app may store a newer value while the field is open. Leaving
    // without typing must not write the old one back over it.
    pub(crate) fn note_app_value(&mut self, value: &str) {
        self.superseded = self.active_edit && value != self.entered_with;
    }

    pub(crate) fn superseded(&self) -> bool {
        self.superseded && self.display_value() == self.entered_with
    }

    /// Scroll an idle field to text found by a search. Returns the previous
    /// first row.
    pub(crate) fn reveal_text(&mut self, needle: &str) -> usize {
        let before = self.first_row;
        let needle = needle.to_lowercase();
        let Some(row) = self.last_rows.iter().position(|row| {
            let line = &self.lines()[row.line];
            let lower = line.to_lowercase();
            // Case mapping can change lengths. The column only picks a row.
            lower.find(&needle).is_some_and(|at| {
                visual_row(
                    &self.last_rows,
                    Pos::new(row.line, lower[..at].chars().count()),
                )
                .is_some_and(|i| std::ptr::eq(&self.last_rows[i], row))
            })
        }) else {
            return before;
        };
        self.scroll_idle_to(before.clamp((row + 1).saturating_sub(self.rows), row));
        before
    }

    pub(crate) fn scroll_idle_to(&mut self, first: usize) {
        self.first_row = first;
        self.wheel_remainder = Some(0.);
    }

    pub fn cursor(&self) -> Pos {
        self.marked
            .as_ref()
            .map_or_else(|| self.engine.core.cursor(), |m| m.cursor)
    }

    pub fn submode(&self) -> EmbeddedVimSubmode {
        if matches!(self.engine.core.mode, Mode::Insert | Mode::Replace) {
            EmbeddedVimSubmode::Insert
        } else if self.engine.core.visual.is_some() {
            EmbeddedVimSubmode::Visual
        } else if !self.engine.core.is_idle() || self.engine.core.cmdline.is_some() {
            EmbeddedVimSubmode::NormalPending
        } else {
            EmbeddedVimSubmode::Normal
        }
    }

    pub fn enter_edit(&mut self, entry_notation: Option<&str>) {
        self.wheel_remainder = None;
        if !self.active_edit {
            if self.submode() != EmbeddedVimSubmode::Normal {
                self.engine.feed_notation("<Esc>");
            }
            self.active_edit = true;
            self.entered_with = self.display_value();
            self.superseded = false;
            self.typed = false;
            let left = self.left_insert.take();
            if let Some(left) = left.filter(|left| left.still_holds(&self.engine)) {
                self.insertion = Some(left.insertion);
            }
        }
        if let Some(keys) = entry_notation {
            match self.insertion {
                Some(pos) if keys == "i" => self.insert_at(pos),
                _ => {
                    self.engine.feed_notation(keys);
                }
            }
            self.enforce_single_line();
            self.insertion = None;
        }
        self.left_insert = None;
    }

    // At column zero Esc has nowhere to go, so the block and the insertion
    // point are the same.
    fn escape_insert(&mut self) {
        let typed_past_start = self.engine.core.cursor().col > 0;
        self.engine.feed_notation("<Esc>");
        self.left_insert =
            (typed_past_start && self.submode() == EmbeddedVimSubmode::Normal).then(|| {
                let core = &self.engine.core;
                let block = core.cursor();
                LeftInsert {
                    block,
                    insertion: Pos::new(block.row, block.col + 1),
                    lines: core.lines().to_vec(),
                }
            });
    }

    pub(crate) fn replacing(&self) -> bool {
        self.engine.core.mode == Mode::Replace
    }

    // The engine's soft tab stops would let one Backspace take two spaces.
    fn engine(text: String, rows: usize, store: SharedRegisterStore) -> VimEngine {
        let mut cfg = EngineConfig::with_text(text);
        cfg.register_store = Some(store);
        let mut engine = VimEngine::new(cfg);
        engine.core.options.set("softtabstop", 0_i64);
        engine.set_size(120, rows);
        engine
    }

    // Ctrl+u and Ctrl+w stop where Insert began. Moving the caret after
    // entering would leave a character behind, turning 10 into 15 not 5.
    fn insert_at(&mut self, pos: Pos) {
        if self.submode() == EmbeddedVimSubmode::Insert {
            self.engine.feed_notation("<Esc>");
        }
        let len = char_len(&self.engine.core.lines()[pos.row]);
        if len > 0 && pos.col >= len {
            self.engine.core.set_cursor(Pos::new(pos.row, len - 1));
            self.engine.feed_notation("a");
        } else {
            self.engine.core.set_cursor(pos);
            self.engine.feed_notation("i");
        }
    }

    pub fn exit_edit(&mut self) {
        self.cancel_literal();
        self.finish_preedit();
        if self.active_edit && self.submode() == EmbeddedVimSubmode::Insert && !self.takes_tab() {
            self.insertion = Some(self.cursor());
        }
        if self.submode() != EmbeddedVimSubmode::Normal {
            self.engine.feed_notation("<Esc>");
        }
        if self.submode() != EmbeddedVimSubmode::Normal {
            self.engine.feed_notation("<Esc>");
        }
        self.active_edit = false;
    }

    // Where Vim Normal's block would stand if typing had just stopped at
    // the insertion point.
    fn settle_block(&mut self) {
        if let Some(pos) = self.insertion.take() {
            let col = pos.col.saturating_sub(1);
            self.engine.core.set_cursor(Pos::new(pos.row, col));
        }
        self.left_insert = None;
    }

    // Typing continues after what a command just changed.
    fn insert_after_block(&mut self) {
        let pos = self.engine.core.cursor();
        let len = char_len(&self.engine.core.lines()[pos.row]);
        self.insertion = Some(Pos::new(pos.row, (pos.col + 1).min(len)));
    }

    /// Step the number at the cursor of an idle field.
    pub(crate) fn step_number(&mut self, by: isize) -> String {
        let parked = self.insertion;
        self.settle_block();
        let before = self.display_value();
        let key = if by < 0 { "<C-x>" } else { "<C-a>" };
        self.engine
            .feed_notation(&format!("{}{key}", by.unsigned_abs()));
        let after = self.display_value();
        if after == before {
            self.insertion = parked;
        } else {
            self.insert_after_block();
        }
        after
    }

    /// Put the shared register into an idle field, after its cursor.
    pub(crate) fn paste(&mut self, text: &str, times: usize) -> String {
        let at_start = self.insertion.is_some_and(|pos| pos.col == 0);
        if self.multiline {
            self.settle_block();
            let linewise = shared_registers(&self.store)
                .get('"', false)
                .is_some_and(|value| value.kind == RegisterKind::Line);
            let key = if at_start && !linewise { "P" } else { "p" };
            self.engine.feed_notation(&format!("{times}{key}"));
            if !linewise {
                self.insert_after_block();
            }
            return self.display_value();
        }
        let line = self.display_value();
        let cursor = self.engine.core.cursor().col;
        let at = self.insertion.map_or(cursor + 1, |pos| pos.col);
        let at = at.min(char_len(&line));
        let text = text.trim_end_matches('\n').replace('\n', " ").repeat(times);
        let (head, tail) = line.split_at(char_to_byte(&line, at));
        let next = format!("{head}{text}{tail}");
        self.set_value(&next);
        self.insertion = Some(Pos::new(0, at + char_len(&text)));
        next
    }

    /// Show another value in an idle field and keep the cursor's place.
    pub(crate) fn replace_value(&mut self, next: &str) {
        let (insertion, cursor) = (self.insertion, self.engine.core.cursor());
        self.set_value(next);
        let within = |pos: Pos, lines: &[String]| {
            let row = pos.row.min(lines.len() - 1);
            Pos::new(row, pos.col.min(char_len(&lines[row])))
        };
        let lines = self.engine.core.lines().to_vec();
        self.insertion = insertion.map(|pos| within(pos, &lines));
        self.engine.core.set_cursor(within(cursor, &lines));
    }

    pub(crate) fn clear_and_type(&mut self) {
        self.set_value("");
        self.insert_at(Pos::new(0, 0));
        self.insertion = None;
    }

    fn enforce_single_line(&mut self) {
        if self.multiline || self.engine.core.lines().len() <= 1 {
            return;
        }
        let joined = self.engine.core.lines().join(" ");
        let col = self.engine.core.cursor().col;
        self.set_value(&joined);
        self.insertion = None;
        let max_col = char_len(&joined).saturating_sub(1);
        self.engine.core.set_cursor(Pos::new(0, col.min(max_col)));
    }

    fn scroll_rows(&mut self, delta: gpui::ScrollDelta, cx: &mut Context<Self>) {
        let limit = self.last_rows.len().saturating_sub(self.rows);
        let height = self.last_line_height.max(px(1.));
        let rows = -delta.pixel_delta(height).y / height;
        if rows == 0.
            || (rows < 0. && self.first_row == 0)
            || (rows > 0. && self.first_row >= limit)
        {
            // The surrounding page can keep scrolling at the field's edges.
            return;
        }
        let total = self.wheel_remainder.unwrap_or_default() + rows;
        self.first_row = self
            .first_row
            .saturating_add_signed(total as isize)
            .min(limit);
        self.wheel_remainder = Some(total.fract());
        cx.stop_propagation();
        cx.notify();
    }

    fn position_on_row(&self, index: usize, x: Pixels) -> Pos {
        let row = &self.last_rows[index];
        let continues = self
            .last_rows
            .get(index + 1)
            .is_some_and(|next| next.line == row.line);
        row.at_x(x, continues, self.submode() == EmbeddedVimSubmode::Insert)
    }

    pub(crate) fn note_typing(&mut self, before: &str) {
        if self.submode() == EmbeddedVimSubmode::Insert && self.display_value() != before {
            self.typed = true;
        }
    }

    /// The line with the caret, where it was painted.
    pub(crate) fn caret_line(&self) -> Option<Rect2D> {
        let bounds = self.last_bounds?;
        let row = visual_row(&self.last_rows, self.cursor())?;
        let height = logical(self.last_line_height);
        let y = logical(bounds.top()) + height * row.saturating_sub(self.first_row) as f32;
        let (x, width) = (logical(bounds.left()), logical(bounds.size.width));
        Some(Rect2D::new(x, y, width, height))
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn caret_in_view(&self) -> bool {
        visual_row(&self.last_rows, self.cursor())
            .is_some_and(|row| (self.first_row..self.first_row + self.visible_rows).contains(&row))
    }

    fn move_on_wrapped_rows(&mut self, notation: &str) -> bool {
        let pos = self.cursor();
        let Some(i) = visual_row(&self.last_rows, pos) else {
            return false;
        };
        let row = &self.last_rows[i];
        let next = match notation {
            "<Up>" | "<Down>" => {
                let x = *self
                    .preferred_x
                    .get_or_insert_with(|| logical(row.x_for_col(pos.col)));
                let target = if notation == "<Up>" {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(self.last_rows.len() - 1)
                };
                self.position_on_row(target, px(x))
            }
            "<Home>" => Pos::new(row.line, row.start_col),
            "<End>" => self.position_on_row(i, row.shaped.width() + px(1.)),
            _ => return false,
        };
        self.engine.core.set_cursor(next);
        true
    }

    pub fn handle_notation(&mut self, notation: &str, coupling: FieldCoupling) -> VimKeyOutcome {
        self.finish_preedit();
        self.wheel_remainder = None;
        if std::mem::take(&mut self.quote_next) {
            if notation != "<Esc>" {
                self.engine.feed_notation("<C-q>");
                self.engine.feed_notation(notation);
                self.enforce_single_line();
            }
            return VimKeyOutcome::Handled;
        }
        // Looking at a value in Vim Normal and leaving keeps the caret.
        if !matches!(notation, "<Esc>" | "<CR>") {
            self.insertion = None;
        }
        let before = self.submode();
        if !matches!(notation, "<Up>" | "<Down>") {
            self.preferred_x = None;
        }
        if self.soft_wrap
            && before == EmbeddedVimSubmode::Insert
            && self.move_on_wrapped_rows(notation)
        {
            return VimKeyOutcome::Handled;
        }

        if notation == "<Esc>" {
            match (coupling, before) {
                (FieldCoupling::DirectInsert, EmbeddedVimSubmode::Insert) => {
                    self.exit_edit();
                    return VimKeyOutcome::ExitToUiNormal;
                }
                (_, EmbeddedVimSubmode::Normal) => {
                    self.active_edit = false;
                    return VimKeyOutcome::ExitToUiNormal;
                }
                (_, EmbeddedVimSubmode::Insert) => {
                    self.escape_insert();
                    return VimKeyOutcome::Handled;
                }
                _ => {
                    self.engine.feed_notation("<Esc>");
                    return VimKeyOutcome::Handled;
                }
            }
        }

        if notation == "<CR>" && !self.multiline {
            if before == EmbeddedVimSubmode::Insert {
                self.exit_edit();
                return VimKeyOutcome::SubmitAndExit(self.display_value());
            } else if before == EmbeddedVimSubmode::Normal {
                self.active_edit = false;
                return VimKeyOutcome::SubmitAndExit(self.display_value());
            }
        }

        if coupling == FieldCoupling::Seamless && before == EmbeddedVimSubmode::Normal {
            let row = self.engine.core.cursor().row;
            let line_count = self.engine.core.lines().len();
            if (notation == "j" || notation == "<Down>")
                && (!self.multiline || row + 1 >= line_count)
            {
                self.active_edit = false;
                return VimKeyOutcome::SpillVertical(Dir2D::Down);
            }
            if (notation == "k" || notation == "<Up>") && (!self.multiline || row == 0) {
                self.active_edit = false;
                return VimKeyOutcome::SpillVertical(Dir2D::Up);
            }
        }

        if !self.multiline
            && before == EmbeddedVimSubmode::Normal
            && (notation == "o" || notation == "O")
        {
            return VimKeyOutcome::Handled;
        }

        self.engine.feed_notation(notation);
        self.enforce_single_line();
        VimKeyOutcome::Handled
    }

    pub fn handle_keystroke(
        &mut self,
        ks: &Keystroke,
        coupling: FieldCoupling,
    ) -> Option<VimKeyOutcome> {
        let notation = gpui_keystroke_to_vim(ks)?;
        Some(self.handle_notation(&notation, coupling))
    }

    /// Sole paint-phase IME text path (sable contract): in Insert submode, printable keys
    /// matching `key_char.is_some() && !control && !platform && !function && !alt` (Shift
    /// allowed; `tab` and `enter` handled explicitly!) return `PropagateForIme` so GPUI
    /// routes text exclusively through `EntityInputHandler::replace_text_in_range`.
    pub fn handle_keystroke_with_ime(
        &mut self,
        ks: &Keystroke,
        coupling: FieldCoupling,
    ) -> Option<VimKeyOutcome> {
        if self.submode() == EmbeddedVimSubmode::Insert {
            let key = ks.key.as_str();
            if key == "q"
                && ks.modifiers.control
                && !ks.modifiers.alt
                && !ks.modifiers.platform
                && !self.takes_tab()
            {
                self.finish_preedit();
                self.quote_next = true;
                return Some(VimKeyOutcome::Handled);
            }
            if key == "tab" && !self.takes_tab() {
                return Some(VimKeyOutcome::Handled);
            }
            let is_printable_for_ime = ks.key_char.is_some()
                && !ks.modifiers.control
                && !ks.modifiers.platform
                && !ks.modifiers.function
                && !ks.modifiers.alt
                && !matches!(
                    key,
                    "escape" | "enter" | "return" | "backspace" | "delete" | "tab"
                );
            if is_printable_for_ime {
                return Some(VimKeyOutcome::PropagateForIme);
            }
        }
        let notation = gpui_keystroke_to_vim(ks)?;
        Some(self.handle_notation(&notation, coupling))
    }

    fn position_at(&self, position: Point<Pixels>) -> Option<Pos> {
        let bounds = self.last_bounds?;
        let rel_y = (position.y - bounds.top()).max(px(0.));
        let row_idx = (self.first_row + (rel_y / self.last_line_height).floor() as usize)
            .min(self.last_rows.len().checked_sub(1)?);
        let rel_x = (position.x - bounds.left()).max(px(0.)) + self.scroll_x;
        Some(self.position_on_row(row_idx, rel_x))
    }

    fn utf16_index(&self, pos: Pos) -> usize {
        let mut offset = 0;
        for (i, line) in self.lines().iter().enumerate() {
            if i == pos.row {
                return offset + line[..char_to_byte(line, pos.col)].encode_utf16().count();
            }
            offset += line.encode_utf16().count() + 1;
        }
        offset
    }

    pub fn click_at(&mut self, position: Point<Pixels>, coupling: FieldCoupling) {
        self.cancel_literal();
        self.finish_preedit();
        self.wheel_remainder = None;
        if !self.active_edit {
            self.enter_edit((coupling != FieldCoupling::TwoTier).then_some("i"));
        } else if coupling == FieldCoupling::DirectInsert
            && self.submode() == EmbeddedVimSubmode::Normal
        {
            self.enter_edit(Some("i"));
        }
        self.insertion = None;
        if let Some(pos) = self.position_at(position) {
            if self.engine.core.mode == Mode::Insert && pos != self.cursor() {
                self.insert_at(pos);
            } else {
                self.engine.core.set_cursor(pos);
            }
            self.preferred_x = None;
        }
    }
}

pub fn gpui_keystroke_to_vim(ks: &Keystroke) -> Option<String> {
    if ks.modifiers.platform || ks.modifiers.alt {
        return None;
    }
    let key = ks.key.as_str();
    if ks.modifiers.control {
        return match key {
            "space" => Some("<C-Space>".into()),
            "backspace" => Some("<C-w>".into()),
            k if k.chars().count() == 1 => Some(format!("<C-{}>", k.to_lowercase())),
            _ => None,
        };
    }
    match key {
        "escape" => Some("<Esc>".into()),
        "backspace" => Some("<BS>".into()),
        "delete" => Some("<Del>".into()),
        "enter" | "return" => Some("<CR>".into()),
        "tab" => Some(
            if ks.modifiers.shift {
                "<S-Tab>"
            } else {
                "<Tab>"
            }
            .into(),
        ),
        "space" => Some(" ".into()),
        "left" => Some("<Left>".into()),
        "right" => Some("<Right>".into()),
        "up" => Some("<Up>".into()),
        "down" => Some("<Down>".into()),
        "home" => Some("<Home>".into()),
        "end" => Some("<End>".into()),
        _ => {
            let text = ks.key_char.as_deref().unwrap_or(key);
            if text.is_empty() {
                return None;
            }
            let mut ch_iter = text.chars();
            let first = ch_iter.next()?;
            if ch_iter.next().is_some() {
                return None;
            }
            let rendered = if ks.modifiers.shift && first.is_ascii_lowercase() {
                first.to_ascii_uppercase()
            } else {
                first
            };
            if rendered == '<' {
                Some("<lt>".into())
            } else {
                Some(rendered.to_string())
            }
        }
    }
}

mod breaks;
mod ime;

struct VimTextCanvas {
    state: Entity<VimInputState>,
    ime_focus: Option<FocusHandle>,
}

struct VimPrepaint {
    rows: Vec<ShapedRow>,
    visible: Range<usize>,
    underlays: Vec<PaintQuad>,
    block_cursor: Option<PaintQuad>,
    scroll_x: Pixels,
    line_height: Pixels,
}

impl Element for VimTextCanvas {
    type RequestLayoutState = ();
    type PrepaintState = VimPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let st = self.state.read(cx);
        let lh = window.line_height();
        let count = if st.soft_wrap {
            st.rows
        } else if st.multiline {
            st.lines().len().max(st.rows)
        } else {
            1
        };
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (lh * count as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.theme().clone();
        let (active, submode, cursor_pos, vis_region, lines, placeholder) =
            self.state.update(cx, |st, _| {
                (
                    st.active_edit,
                    st.submode(),
                    st.cursor(),
                    st.engine.visual_region(),
                    st.lines().to_vec(),
                    st.shown_placeholder(),
                )
            });

        let text_style = window.text_style();
        let font = text_style.font();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let lh = window.line_height();

        let mut rows = Vec::new();
        let mut underlays = Vec::new();
        let mut cursor = None;

        let st = self.state.read(cx);
        let wrap = st.soft_wrap;
        let width = (bounds.size.width - px(6.)).max(px(1.));
        for (line, raw) in lines.iter().enumerate() {
            let text = placeholder.as_ref().map_or(raw.as_str(), |p| p.as_ref());
            let shape = |s: &str| {
                let run = TextRun {
                    len: s.len(),
                    font: font.clone(),
                    color: if placeholder.is_some() {
                        theme.colors.fg_muted
                    } else {
                        theme.colors.fg
                    },
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(s.to_owned().into(), font_size, &[run], None)
            };
            let shaped = shape(text);
            if wrap && shaped.width() > width {
                // Measure break candidates with one shaping pass, even for very long
                // words. Sum glyph advances in logical byte order for mixed scripts.
                let mut advances = vec![px(0.); text.len() + 1];
                let mut right = shaped.width();
                for glyph in shaped.runs.iter().flat_map(|run| &run.glyphs).rev() {
                    advances[glyph.index + 1] += right - glyph.position.x;
                    right = glyph.position.x;
                }
                let mut sum = px(0.);
                for x in &mut advances {
                    sum += *x;
                    *x = sum;
                }
                let ranges = crate::framework::logical_lines(text, |range| {
                    advances[range.end] - advances[range.start] <= width
                });
                let mut start_col = 0;
                for range in ranges {
                    rows.push(ShapedRow {
                        line,
                        start_col,
                        shaped: shape(&text[range.clone()]),
                    });
                    start_col += char_len(&text[range]);
                }
            } else {
                rows.push(ShapedRow {
                    line,
                    start_col: 0,
                    shaped,
                });
            }
        }
        let caret = visual_row(&rows, cursor_pos);
        let visible = if wrap {
            let mut first = st.first_row.min(rows.len().saturating_sub(st.rows));
            if active
                && st.wheel_remainder.is_none()
                && let Some(at) = caret
            {
                first = first.clamp((at + 1).saturating_sub(st.rows), at);
            }
            first..(first + st.rows).min(rows.len())
        } else {
            0..rows.len()
        };
        for i in visible.clone() {
            let row = &rows[i];
            let row_top = bounds.top() + lh * (i - visible.start) as f32;
            if active && let Some(region) = &vis_region {
                let row_idx = row.line;
                let line_len = char_len(&lines[row_idx]);
                let cols = match region {
                    Region::Line { start, end } if (start.row..=end.row).contains(&row_idx) => {
                        Some(0..line_len.max(1))
                    }
                    Region::Char { start, end, .. } if (start.row..=end.row).contains(&row_idx) => {
                        let first = if row_idx == start.row { start.col } else { 0 };
                        let last = if row_idx == end.row {
                            end.col
                        } else {
                            line_len
                        };
                        Some(first..last)
                    }
                    Region::Block { start, end, .. }
                        if (start.row..=end.row).contains(&row_idx) =>
                    {
                        Some(start.col.min(end.col)..start.col.max(end.col) + 1)
                    }
                    _ => None,
                };
                if let Some(cols) = cols {
                    let from = cols.start.max(row.start_col);
                    let to = cols
                        .end
                        .min(row.start_col + char_len(&row.shaped.text).max(1));
                    if from < to {
                        let x0 = row.x_for_col(from);
                        let x1 = row.x_for_col(to);
                        let left = x0.min(x1);
                        let width = if x0 == x1 { px(7.5) } else { x0.max(x1) - left };
                        underlays.push(fill(
                            Bounds::new(point(bounds.left() + left, row_top), size(width, lh)),
                            theme.colors.selection,
                        ));
                    }
                }
            }
            if let Some(mark) = &st.marked
                && (mark.range.start.row..=mark.range.end.row).contains(&row.line)
            {
                let left = if row.line == mark.range.start.row {
                    mark.range.start.col
                } else {
                    0
                };
                let right = if row.line == mark.range.end.row {
                    mark.range.end.col
                } else {
                    char_len(&lines[row.line])
                };
                let start = left.max(row.start_col);
                let end = right.min(row.start_col + char_len(&row.shaped.text));
                if start < end {
                    let (x0, x1) = (row.x_for_col(start), row.x_for_col(end));
                    underlays.push(fill(
                        Bounds::new(
                            point(bounds.left() + x0.min(x1), row_top + lh - px(2.)),
                            size((x1 - x0).abs().max(px(1.)), stroke(1.)),
                        ),
                        theme.colors.accent,
                    ));
                }
            }
            if active && caret == Some(i) {
                let x = row.x_for_col(cursor_pos.col);
                let (x, width, color) = if submode == EmbeddedVimSubmode::Insert {
                    ((x - px(0.5)).max(px(0.)), stroke(1.), theme.colors.accent)
                } else {
                    let mut block_color: Hsla = theme.colors.accent;
                    block_color.a = 0.42;
                    let w = if cursor_pos.col >= char_len(&lines[row.line]) {
                        px(7.5)
                    } else {
                        (row.x_for_col(cursor_pos.col + 1) - x).max(px(7.))
                    };
                    (x, w, block_color)
                };
                cursor = Some(fill(
                    Bounds::new(point(bounds.left() + x, row_top), size(width, lh)),
                    color,
                ));
            }
        }

        // Pan the editable text lane only. The mode indicator stays fixed,
        // and hit testing and IME use this same translation after painting.
        let mut scroll_x = px(0.);
        if !st.multiline
            && let Some(caret) = &mut cursor
        {
            let right = caret
                .bounds
                .right()
                .max(bounds.left() + rows[0].shaped.width());
            let limit = (right + px(2.) - bounds.right()).max(px(0.));
            let start = (caret.bounds.left() - bounds.left()).max(px(0.));
            let end = caret.bounds.right() + px(2.) - bounds.right();
            scroll_x = st.scroll_x.max(end).min(start).min(limit);
            caret.bounds.origin.x -= scroll_x;
            for quad in &mut underlays {
                quad.bounds.origin.x -= scroll_x;
            }
        }
        // Center the insertion mark on the boundary and draw glyphs
        // over it. An opaque foreground bar can hide an entire l or i.
        if submode == EmbeddedVimSubmode::Insert
            && let Some(caret) = cursor.take()
        {
            underlays.push(caret);
        }
        VimPrepaint {
            scroll_x,
            rows,
            visible,
            underlays,
            block_cursor: cursor,
            line_height: lh,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(ref fh) = self.ime_focus
            && self.state.read(cx).active_edit
        {
            window.handle_input(fh, ElementInputHandler::new(bounds, self.state.clone()), cx);
        }
        for quad in &prepaint.underlays {
            window.paint_quad(quad.clone());
        }
        for (i, row) in prepaint.rows[prepaint.visible.clone()].iter().enumerate() {
            let origin = point(
                bounds.left() - prepaint.scroll_x,
                bounds.top() + prepaint.line_height * i as f32,
            );
            let _ = row.shaped.paint(
                origin,
                prepaint.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if let Some(cur) = &prepaint.block_cursor {
            window.paint_quad(cur.clone());
        }
        let visible = prepaint.visible.len();
        let rows = std::mem::take(&mut prepaint.rows);
        let lh = prepaint.line_height;
        self.state.update(cx, |st, _| {
            // A placeholder is not text, so a click in it lands at the start.
            st.last_rows = if st.shown_placeholder().is_some() {
                vec![ShapedRow {
                    line: 0,
                    start_col: 0,
                    shaped: ShapedLine::default(),
                }]
            } else {
                rows
            };
            st.first_row = prepaint.visible.start;
            st.visible_rows = visible;
            st.scroll_x = prepaint.scroll_x;
            st.last_bounds = Some(bounds);
            st.last_line_height = lh;
        });
    }
}

// Paint after the text so the thumb uses this frame's rows. It belongs on the
// edge of the box, because beside the text it looks like a second caret.
fn scroll_thumb(
    track: Bounds<Pixels>,
    first: usize,
    visible: usize,
    total: usize,
) -> Option<Bounds<Pixels>> {
    let step = track.size.height / total.max(1) as f32;
    (total > visible).then(|| {
        Bounds::new(
            point(track.left(), track.top() + step * first as f32),
            size(track.size.width, step * visible as f32),
        )
    })
}

fn scroll_track(state: Entity<VimInputState>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let st = state.read(cx);
            let Some(thumb) =
                scroll_thumb(bounds, st.first_row, st.visible_rows, st.last_rows.len())
            else {
                return;
            };
            let colors = &cx.theme().colors;
            window.paint_quad(fill(bounds, colors.bg_sunken));
            window.paint_quad(fill(thumb, colors.fg_muted));
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .right_0()
    .w(px(3.))
}

type ClickCallback = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

/// The shell creates the editor after the frame that first mentions it. This
/// paints the same box meanwhile, so the field neither flashes nor moves.
#[derive(IntoElement)]
pub(crate) struct FirstVimFrame {
    pub id: SharedString,
    pub value: String,
    pub rows: Option<usize>,
    pub placeholder: Option<SharedString>,
    pub focused: bool,
    pub entry_hint: bool,
    pub in_dialog: bool,
}

impl RenderOnce for FirstVimFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let store = memory_register_store();
        let state = cx.new(|_| match self.rows {
            Some(rows) => VimInputState::multiline(self.value, rows, store).soft_wrap(true),
            None => VimInputState::single_line(self.value, store),
        });
        VimInput::new(self.id, state)
            .visible_rows(self.rows)
            .placeholder(self.placeholder)
            .ui_focused(self.focused)
            .show_entry_hint(self.entry_hint)
            .in_dialog(self.in_dialog)
    }
}

#[derive(IntoElement)]
pub struct VimInput {
    id: ElementId,
    state: Entity<VimInputState>,
    ui_focused: bool,
    visible_rows: Option<usize>,
    placeholder: Option<SharedString>,
    show_entry_hint: bool,
    in_dialog: bool,
    ime_focus: Option<FocusHandle>,
    on_mouse_down: Option<ClickCallback>,
}

impl VimInput {
    pub fn new(id: impl Into<ElementId>, state: Entity<VimInputState>) -> Self {
        Self {
            id: id.into(),
            state,
            ui_focused: false,
            visible_rows: None,
            placeholder: None,
            show_entry_hint: true,
            in_dialog: false,
            ime_focus: None,
            on_mouse_down: None,
        }
    }

    pub(crate) fn visible_rows(mut self, rows: Option<usize>) -> Self {
        self.visible_rows = rows;
        self
    }

    pub(crate) fn placeholder(mut self, text: Option<SharedString>) -> Self {
        self.placeholder = text;
        self
    }

    pub(crate) fn show_entry_hint(mut self, show: bool) -> Self {
        self.show_entry_hint = show;
        self
    }

    pub(crate) fn in_dialog(mut self, in_dialog: bool) -> Self {
        self.in_dialog = in_dialog;
        self
    }

    pub fn ui_focused(mut self, focused: bool) -> Self {
        self.ui_focused = focused;
        self
    }

    pub fn ime_focus(mut self, focus_handle: FocusHandle) -> Self {
        self.ime_focus = Some(focus_handle);
        self
    }

    pub fn on_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_down = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for VimInput {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = &theme.colors;
        if let Some(rows) = self.visible_rows
            && self.state.read(cx).rows != rows
        {
            self.state.update(cx, |state, _| {
                state.rows = rows;
                state.engine.set_size(120, rows);
            });
        }
        if let Some(text) = &self.placeholder
            && self.state.read(cx).placeholder != *text
        {
            let text = text.clone();
            self.state.update(cx, |state, _| state.placeholder = text);
        }
        let st = self.state.read(cx);
        let multiline = st.multiline;
        let monospace = st.monospace;
        let active = st.active_edit;
        let submode = st.submode();

        let border_color = if active {
            match submode {
                EmbeddedVimSubmode::Insert => Some(colors.success),
                EmbeddedVimSubmode::Visual => Some(colors.warning),
                _ => Some(colors.accent_strong),
            }
        } else if self.ui_focused {
            Some(colors.focus)
        } else {
            None
        };

        let (tag_text, tag_color) = if active {
            match submode {
                EmbeddedVimSubmode::Insert => ("INS", colors.success),
                EmbeddedVimSubmode::Visual => ("VIS", colors.warning),
                _ => ("VIM", colors.accent),
            }
        } else if self.ui_focused && self.show_entry_hint {
            ("i", colors.fg_muted)
        } else {
            ("", colors.fg_muted)
        };

        let fill = if self.in_dialog {
            colors.dialog_field()
        } else {
            colors.bg_deep
        };
        let mut box_el = div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_row()
            .items_start()
            .gap(Space::S2.px())
            .px(Space::S2.px())
            .bg(fill)
            .border(px(1.))
            .border_color(border_color.unwrap_or(fill))
            .rounded(px(theme.metrics.radius))
            .text_size(FontSize::Md.px());

        if multiline {
            box_el = box_el.py(Space::S1.px());
        } else {
            box_el = box_el.items_center().h(px(theme.metrics.control_height));
        }

        if monospace {
            box_el = box_el.font_family(theme.metrics.font_mono.clone());
        }

        if st.soft_wrap {
            let state = self.state.clone();
            box_el = box_el.on_scroll(move |event, _, cx| {
                state.update(cx, |st, cx| st.scroll_rows(event.delta, cx))
            });
        }

        if let Some(cb) = self.on_mouse_down {
            box_el = box_el.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                cb(ev, window, cx);
            });
        }

        let track_state = self.state.clone();
        let mut text = div().flex_1().min_w_0();
        if !st.multiline || st.soft_wrap {
            text = text.overflow_hidden();
        }
        box_el = box_el.child(text.child(VimTextCanvas {
            state: self.state,
            ime_focus: self.ime_focus,
        }));

        if multiline || !tag_text.is_empty() {
            // Keep wrapped rows and the caret stationary when the hint is
            // hidden, or the user enters or leaves Insert.
            let tag = if multiline {
                div().w(px(35.)).flex_shrink_0().text_right()
            } else {
                div()
            };
            box_el = box_el.child(
                tag.font_family(theme.metrics.font_mono.clone())
                    .text_size(FontSize::Xs.px())
                    .text_color(tag_color)
                    .child(tag_text),
            );
        }

        if multiline {
            box_el = box_el.relative().child(scroll_track(track_state));
        }

        box_el
    }
}
