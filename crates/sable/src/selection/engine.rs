//! Translate between logical Vim positions and the displayed grapheme cells.
//! Only the documented read-only keys reach the engine. Sable owns the pixel
//! geometry of wrapped lines, jump labels, and pointer hit testing.
use super::Document;
use std::{ops::Range, rc::Rc};
use vim_engine_rs::{
    engine::{EngineConfig, VimEngine},
    pos::Pos,
    registers::{RegisterKind, RegisterValue, SharedRegisterStore},
    utf8::{byte_to_char, char_to_byte},
};

/// A cheap snapshot for paint. Only the engine changes the visual selection.
#[derive(Clone)]
pub(super) struct Cursor {
    source: Rc<str>,
    pub(super) caret: usize,
    pub(super) anchor: Option<usize>,
}

impl Cursor {
    pub(super) fn matches(&self, doc: &Document) -> bool {
        *self.source == doc.text
            && self.caret < doc.cells.len()
            && self.anchor.is_none_or(|a| a < doc.cells.len())
    }

    pub(super) fn range(&self) -> Option<Range<usize>> {
        self.anchor
            .map(|a| a.min(self.caret)..a.max(self.caret) + 1)
    }
}

pub(super) struct TextVim {
    engine: VimEngine,
    line_starts: Vec<usize>,
    cursor: Cursor,
}

impl TextVim {
    pub(super) fn new(doc: &Document, store: &SharedRegisterStore, caret: usize) -> Self {
        let mut config = EngineConfig::with_text(doc.text.as_str());
        config.register_store = Some(store.clone());
        let mut this = Self {
            engine: VimEngine::new(config),
            line_starts: std::iter::once(0)
                .chain(doc.text.match_indices('\n').map(|(i, _)| i + 1))
                .collect(),
            cursor: Cursor {
                source: doc.text.as_str().into(),
                caret,
                anchor: None,
            },
        };
        this.move_to(doc, caret, false);
        this
    }

    pub(super) fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    fn pos(&self, byte: usize) -> Pos {
        let row = self.line_starts.partition_point(|&start| start <= byte) - 1;
        Pos::new(
            row,
            byte_to_char(&self.engine.core.lines()[row], byte - self.line_starts[row]),
        )
    }

    fn byte(&self, pos: Pos) -> usize {
        self.line_starts[pos.row] + char_to_byte(&self.engine.core.lines()[pos.row], pos.col)
    }

    fn refresh(&mut self, doc: &Document) {
        self.cursor.caret = doc.cell_at(self.byte(self.engine.core.cursor()));
        self.cursor.anchor = self
            .engine
            .core
            .visual
            .as_ref()
            .map(|v| doc.cell_at(self.byte(v.anchor)));
    }

    pub(super) fn move_to(&mut self, doc: &Document, to: usize, extend: bool) {
        if extend && self.engine.core.visual.is_none() {
            self.engine.feed('v');
        }
        self.engine.sync_cursor(self.pos(doc.cells[to].start));
        self.refresh(doc);
    }

    pub(super) fn select(&mut self, doc: &Document, anchor: Option<usize>, caret: usize) {
        if self.cursor.anchor != anchor {
            self.clear(doc);
            if let Some(i) = anchor {
                self.move_to(doc, i, false);
                self.engine.feed('v');
            }
        }
        self.move_to(doc, caret, false);
    }

    pub(super) fn select_word(&mut self, doc: &Document, at: usize) {
        self.select(doc, None, at);
        self.engine.feed_notation("viw");
        self.refresh(doc);
    }

    pub(super) fn clear(&mut self, doc: &Document) -> bool {
        if self.engine.core.visual.is_none() {
            return false;
        }
        self.engine.feed("<Esc>");
        self.refresh(doc);
        true
    }

    pub(super) fn key(&mut self, doc: &Document, key: char, extend: bool) {
        if extend && self.engine.core.visual.is_none() {
            self.engine.feed('v');
        }
        // A displayed flag or joined emoji can span several Vim characters.
        // Step over the entire grapheme before handing the result to paint.
        let start = self.cursor.caret;
        loop {
            let previous = self.engine.core.cursor();
            self.engine.feed(key);
            self.refresh(doc);
            if !matches!(key, 'h' | 'l')
                || self.cursor.caret != start
                || self.engine.core.cursor() == previous
            {
                break;
            }
        }
        self.engine
            .sync_cursor(self.pos(doc.cells[self.cursor.caret].start));
    }

    pub(super) fn yank(&mut self, doc: &Document) -> Option<String> {
        if let Some(cells) = self.cursor.range() {
            // A whole source block can include invisible line endings. A
            // displayed grapheme may include additional scalar values. Widen
            // the native selection only for those extra source bytes.
            let bytes = doc.bytes(cells);
            let region = self.engine.visual_region()?;
            if self.byte(region.start()) > bytes.start {
                if self.engine.core.cursor() != region.start() {
                    self.engine.feed('o'); // Move the active end to the earlier edge.
                }
                self.engine.sync_cursor(self.pos(bytes.start));
            }
            if self.byte(region.end()) < bytes.end {
                if self.engine.core.cursor() < self.engine.core.visual.as_ref()?.anchor {
                    self.engine.feed('o');
                }
                let (last, _) = doc.text[bytes.clone()].char_indices().next_back()?;
                self.engine.sync_cursor(self.pos(bytes.start + last));
            }
            self.engine.feed('y');
            self.refresh(doc);
        } else {
            // A bare copy is Sable's block action. It has no Visual range.
            let block = &doc.blocks[doc.cells[self.cursor.caret].block];
            let text = doc.slice(block.cells.clone());
            let clipboard = self.engine.core.unnamed_is_clipboard();
            self.engine.core.registers.yank(
                None,
                RegisterValue::new(text, RegisterKind::Char),
                clipboard,
            );
        }
        self.engine.read_register('"').map(|value| value.text)
    }

    /// Keep the two ends of a selection whose enclosed text has changed.
    pub(super) fn reselect(
        &mut self,
        before: &Document,
        doc: &Document,
        store: &SharedRegisterStore,
    ) -> Option<()> {
        let end = |i: usize| match i {
            0 => Some(0),
            i if i + 1 == before.cells.len() => Some(doc.cells.len() - 1),
            i => doc.remap(before, i),
        };
        let caret = end(self.cursor.caret)?;
        let anchor = end(self.cursor.anchor?)?;
        *self = Self::new(doc, store, caret);
        self.select(doc, Some(anchor), caret);
        Some(())
    }

    // A live register preview may change another block. Check the full range
    // before carrying a selection across layout or content changes.
    pub(super) fn remap(
        &mut self,
        before: &Document,
        doc: &Document,
        store: &SharedRegisterStore,
        long: bool,
    ) -> Option<()> {
        let caret = doc.remap(before, self.cursor.caret)?;
        let mut anchor = None;
        if let Some(a) = self.cursor.anchor {
            let mapped = doc.remap(before, a)?;
            let old = self.cursor.range()?;
            let new = mapped.min(caret)..mapped.max(caret) + 1;
            let left = before.blocks_for(old.clone());
            let right = doc.blocks_for(new.clone());
            let same = if long {
                doc.keeps_rows(before, left)
            } else {
                before.slice(old) == doc.slice(new)
                    && left.len() == right.len()
                    && left.iter().zip(right).all(|(a, b)| a.same_owner(b))
            };
            if !same {
                return None;
            }
            anchor = Some(mapped);
        }
        if *self.cursor.source != doc.text {
            *self = Self::new(doc, store, caret);
        }
        self.select(doc, anchor, caret);
        Some(())
    }
}
