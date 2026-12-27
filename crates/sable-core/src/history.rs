//! The order of changes that `u` and `Ctrl+r` step through.

/// Where a change was made, which decides where `u` can reach it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeScope {
    /// A screen, by its slug.
    Page(&'static str),
    /// One opening of a dialog.
    Dialog(u64),
}

/// A field, a cell of a row, or a group of options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub control: String,
    pub column: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The app keeps the change and says how to take it back.
    App,
    Value {
        place: Place,
        before: String,
        after: String,
    },
    Marks {
        table: &'static str,
        added: Vec<String>,
        removed: Vec<String>,
    },
}

impl Change {
    /// `None` when nothing differs.
    pub fn marks(table: &'static str, before: &[String], after: &[String]) -> Option<Self> {
        let missing = |from: &[String], other: &[String]| -> Vec<String> {
            let absent = from.iter().filter(|id| !other.contains(id));
            absent.cloned().collect()
        };
        let (added, removed) = (missing(after, before), missing(before, after));
        (added.len() + removed.len() > 0).then_some(Self::Marks {
            table,
            added,
            removed,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub scope: ChangeScope,
    pub change: Change,
}

impl Entry {
    // A page can take back what a closed dialog made the app do, but not
    // the marks of a table that closed with it.
    fn reachable_from(&self, scope: ChangeScope) -> bool {
        self.scope == scope
            || matches!(scope, ChangeScope::Page(_)) && matches!(self.change, Change::App)
    }
}

/// Changes taken from one side of the history go to the other side only
/// when the caller could apply them.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    superseded: bool,
}

impl History {
    /// Add a change, which drops everything that could be redone.
    pub fn record(&mut self, scope: ChangeScope, change: Change) {
        self.redo.clear();
        self.superseded = true;
        self.undo.push(Entry { scope, change });
    }

    pub fn take_undo(&mut self, scope: ChangeScope) -> Option<Entry> {
        Self::take(&mut self.undo, scope)
    }

    /// The newest change of the app, also when marks or values came after it.
    pub fn take_app_undo(&mut self, scope: ChangeScope) -> Option<Entry> {
        let is_app = |entry: &Entry| entry.change == Change::App && entry.reachable_from(scope);
        let at = self.undo.iter().rposition(is_app)?;
        Some(self.undo.remove(at))
    }

    pub fn take_redo(&mut self, scope: ChangeScope) -> Option<Entry> {
        Self::take(&mut self.redo, scope)
    }

    pub fn undone(&mut self, entry: Entry) {
        if entry.change == Change::App {
            self.superseded = false;
        }
        self.redo.push(entry);
    }

    pub fn redone(&mut self, entry: Entry) {
        self.undo.push(entry);
    }

    /// The app took back a change on its own, as with an Undo button.
    pub fn app_can_redo(&mut self) {
        self.superseded = false;
    }

    /// Whether a change came after everything the app could redo.
    pub fn superseded(&self) -> bool {
        self.superseded
    }

    /// The app took a mark off a row, so no step may put it back.
    pub fn forget_mark(&mut self, table: &'static str, id: &str) {
        self.retain_marks(table, |other| other != id);
    }

    /// The app stored `current` for the newest change, which can differ
    /// from the text it was sent. An unchanged value leaves nothing to undo.
    pub fn settle_value(&mut self, at: &Place, current: &str) {
        let Some(Entry {
            change:
                Change::Value {
                    place,
                    before,
                    after,
                },
            ..
        }) = self.undo.last_mut()
        else {
            return;
        };
        if place != at {
            return;
        }
        if before == current {
            self.undo.pop();
        } else {
            current.clone_into(after);
        }
    }

    /// The same field can show another record after the app acts, so no
    /// step may put an older value into it.
    pub fn forget_values(&mut self) {
        for side in [&mut self.undo, &mut self.redo] {
            side.retain(|entry| !matches!(entry.change, Change::Value { .. }));
        }
    }

    pub fn forget_marks(&mut self, table: &'static str) {
        self.retain_marks(table, |_| false);
    }

    fn retain_marks(&mut self, table: &'static str, keep: impl Fn(&str) -> bool) {
        for side in [&mut self.undo, &mut self.redo] {
            side.retain_mut(|entry| match &mut entry.change {
                Change::Marks {
                    table: t,
                    added,
                    removed,
                } if *t == table => {
                    added.retain(|id| keep(id));
                    removed.retain(|id| keep(id));
                    added.len() + removed.len() > 0
                }
                _ => true,
            });
        }
    }

    fn take(side: &mut Vec<Entry>, scope: ChangeScope) -> Option<Entry> {
        let at = side.iter().rposition(|e| e.reachable_from(scope))?;
        Some(side.remove(at))
    }
}
