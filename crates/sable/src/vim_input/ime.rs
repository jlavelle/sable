//! The platform speaks UTF-16. The Vim buffer uses rows and scalar columns.
//! Keep an IME preedit in the same undo group as the surrounding insertion.
use super::*;
use vim_engine_rs::{doc::splice_lines, keys::Key};

pub(super) struct Marked {
    pub range: Range<Pos>,
    selection: Range<usize>,
    // Repeated IME updates must replace only the provisional display.
    // Keep the real insert session intact until the platform commits.
    replace: Range<Pos>,
    text: String,
    pub(super) lines: Vec<String>,
    pub(super) cursor: Pos,
}

impl VimInputState {
    fn pos_utf16(&self, mut offset: usize) -> Pos {
        let lines = self.lines();
        for (row, line) in lines.iter().enumerate() {
            for (col, ch) in line.chars().enumerate() {
                let Some(next) = offset.checked_sub(ch.len_utf16()) else {
                    return Pos::new(row, col);
                };
                offset = next;
            }
            if offset == 0 || row + 1 == lines.len() {
                return Pos::new(row, char_len(line));
            }
            offset -= 1;
        }
        Pos::default()
    }

    fn utf16_range(&self, range: Range<Pos>) -> Range<usize> {
        self.utf16_index(range.start)..self.utf16_index(range.end)
    }

    fn positions(&self, range: Range<usize>) -> Range<Pos> {
        let start = self.pos_utf16(range.start);
        start..self.pos_utf16(range.end).max(start)
    }

    /// Insert literal text, including clipboard contents. A line break in a
    /// single-line field must never turn two separate numbers into one.
    pub fn insert_ime_text(&mut self, text: &str) {
        self.replace_input(None, text, false, None);
    }

    /// Keep the composition at its place in a text whose lines changed. Its
    /// UTF-16 offsets stay the same.
    pub(super) fn place_marked(&mut self, place: impl Fn(Pos) -> Pos) {
        if let Some(mark) = self.marked.take() {
            let range = place(mark.replace.start)..place(mark.replace.end);
            let base = self.utf16_index(range.start);
            let selected = mark.selection.start - base..mark.selection.end - base;
            self.mark_text(range, mark.text, Some(selected));
        }
    }

    // A platform can accept the last marked text without sending its bytes
    // again. Finalize that insertion before a motion, click or field exit.
    pub(super) fn finish_preedit(&mut self) {
        if let Some(mark) = self.marked.take() {
            self.commit_range(mark.replace, &mark.text);
        }
    }

    fn commit_range(&mut self, range: Range<Pos>, text: &str) {
        let replaces_text = range.start != range.end;
        if replaces_text && self.engine.replace(range.start, range.end, "").is_err() {
            return;
        }
        self.engine.core.set_cursor(range.start);
        Self::commit_input(&mut self.engine, text, replaces_text);
    }

    fn commit_input(engine: &mut VimEngine, text: &str, replaces_text: bool) {
        if text.is_empty() {
            return;
        }
        // The engine records paste as one literal insertion for dot repeat.
        // Replace needs actual character keys to overwrite existing columns.
        // Raw keys also keep a literal string like "<Esc>" out of the parser.
        if !replaces_text && engine.core.mode == Mode::Replace {
            for ch in text.chars() {
                if ch == '\n' {
                    engine.paste("\n");
                } else {
                    engine.feed(Key::from_char(ch));
                }
            }
        } else if !replaces_text && text.chars().count() == 1 && !text.contains(['\n', '\t']) {
            engine.feed(Key::new(text));
        } else {
            engine.paste(text);
        }
    }

    fn replace_input(
        &mut self,
        replacement: Option<Range<usize>>,
        text: &str,
        mark: bool,
        selected: Option<Range<usize>>,
    ) {
        if self.held.get() || self.submode() != EmbeddedVimSubmode::Insert {
            return;
        }
        self.typed = true;
        if std::mem::take(&mut self.quote_next) && !mark && text.chars().count() == 1 {
            self.engine.feed_notation("<C-q>");
        }
        self.preferred_x = None;
        self.wheel_remainder = None;
        let explicit = replacement.map(|r| self.positions(r));
        if let (Some(old), Some(new)) = (&self.marked, &explicit)
            && old.range != *new
        {
            // A different replacement refers to the displayed document.
            self.finish_preedit();
        }
        let range = self
            .marked
            .take()
            .map(|old| old.replace)
            .or(explicit)
            .unwrap_or_else(|| self.cursor()..self.cursor());
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = if self.multiline {
            text
        } else {
            text.replace(['\n', '\t'], " ")
        };
        if !mark {
            self.commit_range(range, &text);
            return;
        }
        if !text.is_empty() {
            self.mark_text(range, text, selected);
        }
    }

    fn mark_text(&mut self, range: Range<Pos>, text: String, selected: Option<Range<usize>>) {
        let base = self.utf16_index(range.start);
        let mut lines = self.lines().to_vec();
        if self.engine.core.mode == Mode::Replace && range.start == range.end {
            // Ask Vim to preview overtyping on just the affected line. A
            // shorter preedit can expose previously covered characters.
            let row = range.start.row;
            let mut preview = VimEngine::from_text(&lines[row]);
            preview.feed('R');
            preview.core.set_cursor(Pos::new(0, range.start.col));
            Self::commit_input(&mut preview, &text, false);
            lines.splice(row..=row, preview.core.lines().iter().cloned());
        } else {
            splice_lines(&mut lines, range.start, range.end, &text);
        }
        let len = text.encode_utf16().count();
        self.marked = Some(Marked {
            cursor: range.start,
            range: range.start..range.start,
            replace: range,
            text,
            lines,
            selection: base..base,
        });
        let end = self.pos_utf16(base + len);
        let selection = selected.map_or(end..end, |r| {
            self.positions(base + r.start.min(len)..base + r.end.min(len))
        });
        let utf16 = self.utf16_range(selection.clone());
        if let Some(mark) = &mut self.marked {
            mark.range.end = end;
            mark.cursor = selection.end;
            mark.selection = utf16;
        }
    }
}

impl EntityInputHandler for VimInputState {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.utf16_range(self.positions(range));
        let text: Vec<_> = self.display_value().encode_utf16().collect();
        *adjusted = Some(range.clone());
        String::from_utf16(&text[range]).ok()
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self
            .marked
            .as_ref()
            .map(|m| m.selection.clone())
            .unwrap_or_else(|| {
                let offset = self.utf16_index(self.cursor());
                offset..offset
            });
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|m| self.utf16_range(m.range.clone()))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_preedit();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_input(range, text, false, None);
        win.invalidate_character_coordinates();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_input(range, text, true, selection);
        win.invalidate_character_coordinates();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.positions(range);
        let Some(i) = visual_row(&self.last_rows, range.start) else {
            return Some(bounds);
        };
        let row = &self.last_rows[i];
        let x_at = |col| (row.x_for_col(col) - self.scroll_x).clamp(px(0.), bounds.size.width);
        let start = x_at(range.start.col);
        let end = if range.start.row == range.end.row {
            x_at(range.end.col)
        } else {
            row.shaped.width().min(bounds.size.width)
        };
        let line_height = self.last_line_height.min(bounds.size.height);
        let y = (self.last_line_height * i.saturating_sub(self.first_row) as f32)
            .min(bounds.size.height - line_height);
        Some(Bounds::new(
            point(bounds.left() + start.min(end), bounds.top() + y),
            size((end - start).abs().max(px(1.)), line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.position_at(point).map(|p| self.utf16_index(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use vim_engine_rs::registers::memory_register_store;

    #[test]
    fn a_relative_preedit_selection_handles_surrogate_pairs_and_replacement() {
        let mut base = TestAppContext::single();
        base.add_empty_window().update(|win, cx| {
            let field = cx.new(|_| VimInputState::multiline("A🙂Z\nB", 4, memory_register_store()));
            field.update(cx, |st, cx| {
                st.enter_edit(Some("i"));
                st.replace_and_mark_text_in_range(Some(1..3), "é🙂", Some(1..3), win, cx);
                assert_eq!(st.display_value(), "Aé🙂Z\nB");
                assert_eq!(st.marked_text_range(win, cx), Some(1..4));
                assert_eq!(st.selected_text_range(false, win, cx).unwrap().range, 2..4);
                st.replace_and_mark_text_in_range(None, "に", None, win, cx);
                assert_eq!(st.display_value(), "AにZ\nB");
                st.replace_text_in_range(None, "日", win, cx);
                assert_eq!(st.display_value(), "A日Z\nB");
                assert_eq!(st.marked_text_range(win, cx), None);
                assert_eq!(st.cursor(), Pos::new(0, 2));
                st.replace_and_mark_text_in_range(Some(4..5), "かな", None, win, cx);
                assert_eq!(st.display_value(), "A日Z\nかな");
                st.unmark_text(win, cx);
                st.replace_text_in_range(None, "!", win, cx);
                assert_eq!(st.display_value(), "A日Z\nかな!");
                st.replace_and_mark_text_in_range(None, "abc", None, win, cx);
                st.replace_and_mark_text_in_range(None, "", None, win, cx);
                assert_eq!(st.marked_text_range(win, cx), None);
                assert_eq!(st.display_value(), "A日Z\nかな!");
                st.handle_notation("<Esc>", FieldCoupling::TwoTier);
                st.handle_notation("u", FieldCoupling::TwoTier);
                assert_eq!(st.display_value(), "A🙂Z\nB");
            });
        });
    }
}
