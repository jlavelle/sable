//! Whether a list follows its end, from what the reader does with it.
use std::{collections::HashSet, rc::Rc};

/// What the app asked for since the last frame.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Asks<'a> {
    Nothing,
    End,
    Row(&'a str),
    /// A control that only this frame can place, in a row or elsewhere.
    Unplaced,
}

#[derive(Clone, Copy)]
pub(crate) struct Reader<'a> {
    /// The row with the focus, itself or through a control inside it.
    pub(crate) row: Option<&'a str>,
    /// Selecting text or rows, or using a control in a row.
    pub(crate) busy: bool,
    /// Typing a search. Where the focus and the view are is not a choice yet.
    pub(crate) searches: bool,
    /// The next key acts on this row, so the end can come only after it.
    pub(crate) waits: bool,
    /// The view moved since it was drawn.
    pub(crate) scrolled: bool,
    /// The end is in view, or would be if nothing had held it back.
    pub(crate) at_bottom: bool,
}

pub(crate) struct Tail {
    rows: Rc<[String]>,
    /// Rows that were there when the reader last saw the end, and all that
    /// came above those.
    known: HashSet<String>,
    longest: usize,
    follows: bool,
    emptied: bool,
    pub(crate) focus: Option<String>,
    /// Set in a frame that begins with the focus in a row: whether the end
    /// was in view.
    left_at_bottom: Option<bool>,
    /// The last frame left it to the next one to show the end. Until then,
    /// the reader counts as being there.
    pub(crate) owes_end: bool,
    /// The row that the app put the focus on after the last frame.
    asked: Option<String>,
    pub(crate) following: bool,
    pub(crate) unseen: usize,
}

impl Default for Tail {
    fn default() -> Self {
        Self {
            rows: Rc::default(),
            known: HashSet::new(),
            longest: 0,
            follows: true,
            emptied: false,
            focus: None,
            left_at_bottom: None,
            owes_end: false,
            asked: None,
            following: true,
            unseen: 0,
        }
    }
}

impl Reader<'_> {
    pub(crate) fn pauses(&self) -> bool {
        self.busy || self.searches
    }
}

impl Tail {
    pub(crate) fn has_rows(&self) -> bool {
        !self.rows.is_empty()
    }

    fn last(&self) -> Option<&str> {
        self.rows.last().map(String::as_str)
    }

    /// Where the focus belongs when it comes back to the list by itself.
    pub(crate) fn way_in(&self) -> Option<&str> {
        if self.follows {
            self.last()
        } else {
            self.focus.as_deref()
        }
    }

    /// The reader moved the focus to this row.
    pub(crate) fn arrive(&mut self, row: &str) {
        self.follows = self.last() == Some(row);
        self.focus = Some(row.to_owned());
        self.asked = None;
    }

    /// The app put the focus on this row. Its update can also change the rows,
    /// so the next frame decides whether this is the last one.
    pub(crate) fn ask_for(&mut self, row: &str) {
        self.asked = Some(row.to_owned());
    }

    /// A row left and the focus moved on without the reader. That neither
    /// starts nor stops following.
    pub(crate) fn follows_from_within(&self) -> Option<bool> {
        self.focus.is_some().then_some(self.follows)
    }

    /// The focus went to a row above the end while this frame was built.
    pub(crate) fn has_left_end(&self) -> bool {
        self.following && !self.follows
    }

    pub(crate) fn keep_following(&mut self, follows: bool) {
        self.follows = follows;
        self.left_at_bottom = None;
    }

    /// Remember the row with the focus at the end of a frame. The reader can
    /// have left the list during it.
    pub(crate) fn settle(&mut self, row: Option<String>) {
        let left_at_bottom = self.left_at_bottom.take().filter(|_| row.is_none());
        if let Some(at_bottom) = left_at_bottom {
            self.follows = at_bottom;
            self.owes_end = at_bottom;
        }
        self.focus = row;
    }

    pub(crate) fn is_at_end(&self, reader: Reader<'_>) -> bool {
        if self.emptied || reader.searches {
            return self.follows;
        }
        match reader.row {
            Some(row) if self.focus.as_deref() != Some(row) => self.last() == Some(row),
            None if self.focus.is_some() || reader.scrolled => reader.at_bottom,
            _ => self.follows,
        }
    }

    /// Take the rows of a new frame. True when it has to show the end.
    pub(crate) fn update(
        &mut self,
        next: &Rc<[String]>,
        reader: Reader<'_>,
        asks: Asks<'_>,
    ) -> bool {
        self.left_at_bottom = reader.row.map(|_| reader.at_bottom);
        let owed = std::mem::take(&mut self.owes_end);
        let Some(last) = next.last() else {
            self.emptied |= self.has_rows();
            return false;
        };
        let first = !self.has_rows();
        let had_last = self.last() == Some(last);
        let asked = self.asked.take().filter(|row| next.contains(row));
        self.follows = match (asks, asked) {
            (Asks::Row(row), _) => row == last,
            (_, Some(row)) => row == *last,
            _ => first || self.is_at_end(reader),
        };
        if reader.pauses() && !first {
            let rests = !self.emptied && !reader.searches;
            let grew = rests && reader.row.is_none() && !reader.at_bottom;
            self.follows &= !grew && (had_last || self.known.contains(last));
        }
        self.follows |= asks == Asks::End;
        self.following = self.follows && !reader.pauses();
        let sees_end = self.following && asks != Asks::Unplaced && !reader.waits;
        let end = if sees_end || first || asks == Asks::End {
            next.len()
        } else {
            let known = |row: &String| self.known.contains(row);
            next.iter().rposition(known).map_or(0, |row| row + 1)
        };
        self.known.extend(next[..end].iter().cloned());
        self.unseen = if self.following { 0 } else { next.len() - end };
        self.longest = self.longest.max(next.len());
        if self.known.len() > 2 * self.longest + 1000 {
            let current: HashSet<_> = next.iter().collect();
            self.known.retain(|row| current.contains(row));
        }
        self.rows = next.clone();
        self.emptied = false;
        // With the focus on the last row, the wheel can hide its bottom.
        let shows_end = reader.row.is_none() || reader.at_bottom || !had_last || owed;
        self.owes_end = self.following && !sees_end && shows_end;
        asks == Asks::End || sees_end && shows_end
    }
}
