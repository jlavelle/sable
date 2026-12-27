//! One line shows each line break of the app's value as a space. When the
//! field takes several lines, those spaces become breaks again, in the text
//! and in all that the engine remembers about it.
use super::*;
use vim_engine_rs::{
    algebra::{
        history::{History, HistoryNode},
        patch::Change,
    },
    doc::MemoryDoc,
    engine::{UndoMarks, VisualState},
};

/// Each character as the line shows it and as it is.
#[derive(Clone)]
struct Text(Vec<(char, char)>);

fn position(before: impl Iterator<Item = char>) -> Pos {
    before.fold(Pos::default(), |at, c| match c {
        '\n' => Pos::new(at.row + 1, 0),
        _ => Pos::new(at.row, at.col + 1),
    })
}

impl Text {
    fn new(shown: &str, real: &str) -> Self {
        Self(shown.chars().zip(real.chars()).collect())
    }

    fn shown(&self) -> String {
        self.0.iter().map(|c| c.0).collect()
    }

    fn real(&self) -> String {
        self.0.iter().map(|c| c.1).collect()
    }

    fn index(&self, pos: Pos) -> usize {
        let mut at = Pos::default();
        let is_there = |c: &(char, char)| {
            let found = at == pos;
            at = match c.0 {
                '\n' => Pos::new(at.row + 1, 0),
                _ => Pos::new(at.row, at.col + 1),
            };
            found
        };
        self.0.iter().position(is_there).unwrap_or(self.0.len())
    }

    fn place(&self, pos: Pos) -> Pos {
        position(self.0[..self.index(pos)].iter().map(|c| c.1))
    }

    /// Replaces text of the line, and writes both texts as they really are.
    fn replace(&mut self, start: Pos, old: &mut String, new: &str) -> Option<()> {
        let from = self.index(start);
        let to = from + old.chars().count();
        let was = Self(self.0.get(from..to)?.to_vec());
        (was.shown() == *old).then_some(())?;
        *old = was.real();
        self.0.splice(from..to, new.chars().map(|c| (c, c)));
        Some(())
    }

    fn redo(&mut self, change: &mut Change) -> Option<()> {
        let start = self.place(change.start);
        self.replace(change.start, &mut change.old_text, &change.new_text)?;
        change.start = start;
        Some(())
    }

    fn undo(&mut self, change: &mut Change) -> Option<()> {
        let start = self.place(change.start);
        self.replace(change.start, &mut change.new_text, &change.old_text)?;
        change.start = start;
        Some(())
    }

    fn place_visual(&self, visual: &mut VisualState) {
        visual.anchor = self.place(visual.anchor);
        visual.cursor = self.place(visual.cursor);
        visual.eol_from = visual.eol_from.map(|pos| self.place(pos));
    }

    /// Where the cursor and the marks were before a change of this text.
    fn place_state(&self, node: &mut HistoryNode<UndoMarks>) {
        node.cursor = self.place(node.cursor);
        (node.saves, node.saved_sizes) = (None, None);
        if let Some(marks) = &mut node.marks {
            for mark in marks.named.values_mut() {
                *mark = self.place(*mark);
            }
            if let Some(visual) = &mut marks.visual {
                self.place_visual(visual);
            }
        }
    }
}

/// The parts of the app's value outside those that were typed over.
fn around_typing(now: &str, was: &str, app_value: &str) -> Text {
    let now: Vec<char> = now.chars().collect();
    let was: Vec<char> = was.chars().collect();
    let real: Vec<char> = app_value.chars().collect();
    let same = |(a, b): &(&char, &char)| a == b;
    let head = now.iter().zip(&was).take_while(same).count();
    let (typed, left) = (&now[head..], &was[head..]);
    let ends = typed.iter().rev().zip(left.iter().rev());
    let tail = ends.take_while(same).count();
    let typed = &typed[..typed.len() - tail];
    let kept = real[..head].iter().chain(typed);
    let kept = kept.chain(&real[real.len() - tail..]);
    Text(now.iter().copied().zip(kept.copied()).collect())
}

/// The first state in which the text was the app's value. Text that was cut
/// and put back later is typed text.
fn stored_state(history: &History<UndoMarks>, now: &str, was: &str) -> Option<usize> {
    let mut text = Text::new(now, now);
    let mut seq = history.current;
    let mut found = None;
    loop {
        if text.shown() == was {
            found = Some(seq);
        }
        let node = history.node(seq)?;
        let Some(parent) = node.parent else {
            return found;
        };
        for change in node.patch.iter().rev() {
            text.undo(&mut change.clone())?;
        }
        seq = parent;
    }
}

/// Rewrites every state that can be reached from this one. Returns the text
/// of the current one.
fn rewrite(history: &mut History<UndoMarks>, from: usize, text: Text) -> Option<Text> {
    let mut current = None;
    let mut open = vec![(from, None, text)];
    while let Some((seq, came_from, text)) = open.pop() {
        if seq == history.current {
            current = Some(text.clone());
        }
        let node = history.node_mut(seq)?;
        let children = node.children.clone();
        if let Some(parent) = node.parent.filter(|_| node.parent != came_from) {
            let mut before = text.clone();
            for change in node.patch.iter_mut().rev() {
                before.undo(change)?;
            }
            before.place_state(node);
            open.push((parent, Some(seq), before));
        }
        for child in children.into_iter().filter(|seq| came_from != Some(*seq)) {
            let node = history.node_mut(child)?;
            let mut after = text.clone();
            after.place_state(node);
            for change in &mut node.patch {
                after.redo(change)?;
            }
            open.push((child, Some(seq), after));
        }
    }
    current
}

impl VimInputState {
    pub(super) fn restore_breaks(&mut self, app_value: &str) {
        let was = if self.active_edit {
            self.entered_with.clone()
        } else {
            self.display_value()
        };
        if was != app_value.replace('\n', " ") {
            return;
        }
        let left = self.left_insert.take();
        let left = left.filter(|left| left.still_holds(&self.engine));
        let now = self.engine.core.text();
        let buffer = self.engine.core.buffer_mut();
        let mut history = std::mem::take(&mut buffer.history);
        let stored = if self.active_edit {
            stored_state(&history, &now, &was)
        } else {
            Some(history.current)
        };
        let (from, text) = match stored {
            Some(seq) => (seq, Text::new(&was, app_value)),
            None => (history.current, around_typing(&now, &was, app_value)),
        };
        let rewritten = rewrite(&mut history, from, text);
        let text = rewritten.filter(|text| text.shown() == now);
        let text = if let Some(text) = text {
            buffer.history = history;
            text
        } else {
            around_typing(&now, &was, app_value)
        };
        for mark in buffer.marks.values_mut() {
            *mark = text.place(*mark);
        }
        for change in &mut buffer.changes {
            *change = text.place(*change);
        }
        if let Some(visual) = &mut buffer.last_visual {
            text.place_visual(visual);
        }
        buffer.line_undo = None;
        buffer.doc = MemoryDoc::new(&text.real());
        buffer.changedtick += 1;

        let core = &mut self.engine.core;
        core.set_cursor(text.place(core.cursor()));
        if let Some(visual) = &mut core.visual {
            text.place_visual(visual);
        }
        if let Some(insert) = &mut core.insert {
            insert.start = text.place(insert.start);
            insert.start_orig = text.place(insert.start_orig);
        }
        self.insertion = self.insertion.map(|pos| text.place(pos));
        self.entered_with = app_value.to_owned();
        self.place_marked(|pos| text.place(pos));
        if self.submode() == EmbeddedVimSubmode::Normal {
            let cursor = self.engine.core.cursor();
            let last = char_len(&self.engine.core.lines()[cursor.row]).saturating_sub(1);
            let cursor = Pos::new(cursor.row, cursor.col.min(last));
            self.engine.core.set_cursor(cursor);
        }
        self.left_insert = left.map(|left| LeftInsert {
            block: self.engine.core.cursor(),
            insertion: text.place(left.insertion),
            lines: self.engine.core.lines().to_vec(),
        });
    }
}
