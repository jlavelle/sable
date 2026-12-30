//! A long list against a plain model of it. The model knows how tall a row is
//! from the number of its lines and works out focus, marks, range and scroll
//! position itself.
#![cfg(feature = "testkit")]

use std::{cell::Cell, collections::BTreeSet};

use SableElement as El;
use proptest::prelude::*;
use sable::{prelude::*, testkit::ShellTestHarness};

const LIST: &str = "doc";
const VIEW: f32 = 374.;
const LINE: f32 = 22.;
const AROUND_LINES: f32 = 14.;
const EDGE: f32 = 1.;

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: usize,
    lines: usize,
}

impl Row {
    fn text(&self) -> String {
        let kind = if self.id.is_multiple_of(3) {
            "third"
        } else {
            "other"
        };
        format!("Row {}. {kind}", self.id)
    }

    fn height(&self) -> f32 {
        AROUND_LINES + LINE * self.lines as f32
    }
}

impl ModalItem for Row {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.id
    }
    fn search_haystack(&self) -> String {
        self.text()
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.text())
    }
}

#[derive(Default)]
struct App {
    rows: Vec<Row>,
    commented: Vec<String>,
    is_live: bool,
    end: Cell<(bool, usize)>,
}

#[derive(Clone)]
enum Msg {
    Rows(Vec<Row>),
    Unfold(Vec<Row>, usize),
    Reveal(Vec<Row>, usize, ScrollAlign),
    Comment,
    Nothing,
}

impl ModalApp for App {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "doc",
            slug: "doc",
            title: "Document",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('c', "Comment", Msg::Comment).unwrap();
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Rows(rows) => self.rows = rows,
            Msg::Unfold(rows, id) => {
                self.rows = rows;
                ctx.focus_control(format!("{LIST}:row:{id}"));
            }
            Msg::Reveal(rows, id, align) => {
                self.rows = rows;
                ctx.reveal_row(LIST, id.to_string(), align);
            }
            Msg::Comment => {
                let marks = ctx.table_selection(LIST).map(|s| s.matching.clone());
                self.commented = marks.unwrap_or_default();
            }
            Msg::Nothing => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let spec = TableSpec::new(LIST, vec![]);
        let options = TableOptions::default();
        let row = |row: &Row, _: &mut UiFrame<'_, Msg>| {
            let text = row.text() + &"\nmore".repeat(row.lines - 1);
            El::min_height(LINE * row.lines as f32, El::text(text))
        };
        let list = if self.is_live {
            let log = ui.live_list_with(&spec, &self.rows, options, row, |_| Msg::Nothing);
            self.end.set((log.following, log.unseen));
            log.body
        } else {
            ui.list_with(&spec, &self.rows, options, row, |_| Msg::Nothing)
        };
        El::fill_stack(vec![list])
    }
}

#[derive(Clone, Debug)]
enum Op {
    Down(usize),
    Up(usize),
    /// One key with a count, which can go past the end of the list.
    CountDown(usize),
    CountUp(usize),
    End,
    Start,
    HalfDown,
    HalfUp,
    Wheel(f32),
    Find(usize),
    Mark,
    Range,
    Escape,
    Accept,
    Copy,
    Comment,
    Filter(Option<&'static str>),
    Insert(usize, usize, usize),
    Remove(usize, usize),
    Resize(usize, usize),
    Append(usize, usize),
    Unfold(usize, usize),
    /// The app shows a row, after it put some new ones on top.
    Reveal(usize, usize, ScrollAlign),
    GrowLast(usize),
    Reset,
}

fn align() -> impl Strategy<Value = ScrollAlign> {
    let aligns = [ScrollAlign::Top, ScrollAlign::Center, ScrollAlign::Bottom];
    prop::sample::select(aligns.to_vec())
}

fn op() -> impl Strategy<Value = Op> {
    let at = || 0..400usize;
    prop_oneof![
        4 => (1..12usize).prop_map(Op::Down),
        4 => (1..12usize).prop_map(Op::Up),
        2 => (2..260usize).prop_map(Op::CountDown),
        2 => (2..260usize).prop_map(Op::CountUp),
        1 => Just(Op::End),
        1 => Just(Op::Start),
        1 => Just(Op::HalfDown),
        1 => Just(Op::HalfUp),
        4 => (-190..190i16).prop_map(|dy| Op::Wheel(f32::from(dy))),
        2 => at().prop_map(Op::Find),
        2 => Just(Op::Mark),
        2 => Just(Op::Range),
        1 => Just(Op::Escape),
        1 => Just(Op::Accept),
        1 => Just(Op::Copy),
        1 => Just(Op::Comment),
        1 => prop::option::of(prop::sample::select(vec!["third", "other"])).prop_map(Op::Filter),
        3 => (at(), 1..30usize, 1..6usize).prop_map(|(at, n, lines)| Op::Insert(at, n, lines)),
        3 => (at(), 1..4usize).prop_map(|(at, n)| Op::Remove(at, n)),
        3 => (at(), 1..6usize).prop_map(|(at, lines)| Op::Resize(at, lines)),
        2 => (0..30usize, 1..6usize).prop_map(|(n, lines)| Op::Unfold(n, lines)),
        3 => (at(), 0..20usize, align()).prop_map(|(at, n, align)| Op::Reveal(at, n, align)),
    ]
}

fn live_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => op(),
        3 => (1..5usize, 1..6usize).prop_map(|(n, lines)| Op::Append(n, lines)),
        1 => (1..30usize, 1..6usize).prop_map(|(n, lines)| Op::Insert(0, n, lines)),
        1 => (1..6usize).prop_map(Op::GrowLast),
        1 => Just(Op::Reset),
        1 => Just(Op::End),
    ]
}

/// What the reader of a live list has seen of its end.
struct End {
    follows: bool,
    known: BTreeSet<usize>,
    unseen: usize,
}

struct Model {
    rows: Vec<Row>,
    next_id: usize,
    filter: Option<&'static str>,
    focus: usize,
    marks: BTreeSet<usize>,
    range: Option<usize>,
    offset: f32,
    copied: Option<String>,
    commented: Vec<usize>,
    end: Option<End>,
}

impl Model {
    fn last(&self) -> usize {
        self.shown().last().unwrap().id
    }

    fn lowest_offset(&self) -> f32 {
        (self.places().last().unwrap().2 + EDGE - VIEW).max(0.)
    }

    /// The reader moved the focus, or pressed a key for the last row.
    fn arrive(&mut self) {
        let is_last = self.focus == self.last();
        if let Some(end) = &mut self.end {
            end.follows = is_last;
        }
    }

    fn follows(&self) -> bool {
        self.range.is_none() && self.end.as_ref().is_some_and(|end| end.follows)
    }

    /// Changes the rows of a live list. The reader at its end goes along.
    fn change_live(&mut self, change: impl FnOnce(&mut Self)) {
        let follows = self.follows();
        let last = self.last();
        let sees_bottom = self.offset > self.lowest_offset() - 0.5;
        self.change_rows(change);
        if follows && (sees_bottom || self.last() != last) {
            self.focus = self.last();
            self.offset = self.lowest_offset();
        }
        let new_last = self.last();
        if let Some(end) = &mut self.end {
            end.follows &= follows || new_last == last || end.known.contains(&new_last);
        }
        self.look_at_end(follows);
        // The change can have ended the range that held the reader up.
        if self.follows() {
            self.look_at_end(true);
        }
    }

    fn look_at_end(&mut self, follows: bool) {
        let shown = self.shown();
        let Some(end) = &mut self.end else { return };
        let seen = if follows {
            shown.len()
        } else {
            let known = shown.iter().rposition(|row| end.known.contains(&row.id));
            known.map_or(0, |at| at + 1)
        };
        end.known.extend(shown[..seen].iter().map(|row| row.id));
        end.unseen = shown.len() - seen;
    }

    fn shown(&self) -> Vec<Row> {
        let fits = |row: &&Row| self.filter.is_none_or(|kind| row.text().contains(kind));
        self.rows.iter().filter(fits).cloned().collect()
    }

    /// Where each shown row starts and ends.
    fn places(&self) -> Vec<(usize, f32, f32)> {
        let mut y = 0.;
        let place = |row: &Row| {
            let top = y + EDGE;
            let bottom = top + row.height();
            y = bottom + EDGE;
            (row.id, top, bottom)
        };
        self.shown().iter().map(place).collect()
    }

    fn index(&self, id: usize) -> Option<usize> {
        self.shown().iter().position(|row| row.id == id)
    }

    fn place(&self, id: usize) -> (f32, f32) {
        let (_, top, bottom) = self.places()[self.index(id).unwrap()];
        (top, bottom)
    }

    fn scroll_to(&mut self, offset: f32) {
        let height = self.places().last().unwrap().2 + EDGE;
        self.offset = offset.min(height - VIEW).max(0.);
    }

    /// Move as little as possible, with some room at the edge.
    fn reveal(&mut self) {
        let (top, bottom) = self.place(self.focus);
        if top - 6. < self.offset {
            self.scroll_to(top - 6.);
        } else if bottom + 6. > self.offset + VIEW {
            self.scroll_to(bottom + 6. - VIEW);
        }
    }

    fn step(&mut self, by: isize) {
        if by == 0 {
            return;
        }
        let shown = self.shown();
        let at = self.index(self.focus).unwrap();
        let next = at.saturating_add_signed(by).min(shown.len() - 1);
        self.focus = shown[next].id;
        self.reveal();
    }

    fn is_seen(&self, (_, top, bottom): (usize, f32, f32)) -> bool {
        let inside = bottom.min(self.offset + VIEW) - top.max(self.offset);
        inside >= ((bottom - top) * 0.35).min(8.)
    }

    fn wheel(&mut self, dy: f32) {
        self.scroll_to(self.offset - dy);
    }

    /// The rows from one end of the range to the other.
    fn ranged(&self) -> Vec<usize> {
        let ends = self
            .range
            .map(|anchor| (self.index(anchor), self.index(self.focus)));
        let Some((Some(a), Some(b))) = ends else {
            return Vec::new();
        };
        let shown = self.shown();
        shown[a.min(b)..=a.max(b)]
            .iter()
            .map(|row| row.id)
            .collect()
    }

    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        if self.end.is_some() {
            self.change_live(change);
        } else {
            self.change_rows(change);
        }
    }

    /// The app changes the rows and puts the focus on its row again. Whether
    /// that is the last one goes by the new rows.
    fn change_and_ask(&mut self, change: impl FnOnce(&mut Self)) {
        self.reveal();
        self.change_rows(change);
        self.arrive();
        self.look_at_end(self.follows());
    }

    fn change_rows(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.places();
        let ranged = self.ranged();
        let at = self.index(self.focus).unwrap();
        change(self);
        let after = self.places();
        let now = |id: usize| after.iter().find(|place| place.0 == id);
        if let Some(focus) = now(self.focus) {
            let focus_in_view = before[at].2 > self.offset && before[at].1 < self.offset + VIEW;
            if focus_in_view {
                self.scroll_to(focus.1 - (before[at].1 - self.offset));
                if focus.2 - focus.1 > before[at].2 - before[at].1 {
                    self.reveal();
                }
            } else {
                let held = before
                    .iter()
                    .filter(|place| place.2 > self.offset)
                    .find_map(|place| Some((place.1, now(place.0)?.1)));
                if self.offset > 0. || self.end.is_some() {
                    let shift = held.map_or(0., |(was, is)| is - was);
                    self.scroll_to(self.offset + shift);
                }
            }
        } else {
            let held = before
                .iter()
                .filter(|place| place.2 > self.offset)
                .find_map(|place| Some((place.1, now(place.0)?.1)));
            if self.offset > 0. || self.end.is_some() {
                let shift = held.map_or(0., |(was, is)| is - was);
                self.scroll_to(self.offset + shift);
            }
            let (above, below) = before.split_at(at);
            let mut beside = below.iter().chain(above.iter().rev());
            self.focus = beside.find(|place| now(place.0).is_some()).unwrap().0;
            self.reveal();
        }
        if self.ranged() != ranged {
            self.range = None;
            self.reveal();
        }
    }

    fn texts(&self, ids: &[usize]) -> String {
        let shown = self.shown();
        let rows = shown.iter().filter(|row| ids.contains(&row.id));
        rows.map(Row::text).collect::<Vec<_>>().join("\n")
    }

    fn marked(&self) -> Vec<usize> {
        let shown = self.shown();
        let ids = shown.iter().map(|row| row.id);
        ids.filter(|id| self.marks.contains(id)).collect()
    }
}

fn count(times: usize, key: &str) -> String {
    let digits = times.to_string();
    let digits = digits.chars().map(|digit| format!("{digit} "));
    digits.collect::<String>() + key
}

struct Pair {
    h: ShellTestHarness<App>,
    model: Model,
}

impl Pair {
    fn new(lines: Vec<usize>, is_live: bool) -> Self {
        let rows: Vec<_> = lines
            .into_iter()
            .enumerate()
            .map(|(id, lines)| Row { id, lines })
            .collect();
        let app = App {
            rows: rows.clone(),
            is_live,
            ..App::default()
        };
        let focus = if is_live { rows.len() - 1 } else { 0 };
        let end = is_live.then(|| End {
            follows: true,
            known: (0..rows.len()).collect(),
            unseen: 0,
        });
        let mut h = ShellTestHarness::with_viewport(app, 500., 460.);
        h.click_target(&format!("doc:row:{focus}"));
        let mut model = Model {
            next_id: rows.len(),
            rows,
            filter: None,
            focus,
            marks: BTreeSet::new(),
            range: None,
            offset: 0.,
            copied: None,
            commented: Vec::new(),
            end,
        };
        if is_live {
            model.offset = model.lowest_offset();
        }
        Self { h, model }
    }

    fn send_rows(&mut self) {
        let rows = self.model.rows.clone();
        self.h.dispatch_app_msg(Msg::Rows(rows));
    }

    /// Run one step on both sides. True when it moved the focus.
    fn run(&mut self, op: &Op) -> bool {
        let before = self.model.focus;
        let moved = self.step(op);
        let changes_rows = matches!(
            op,
            Op::Insert(..)
                | Op::Remove(..)
                | Op::Resize(..)
                | Op::Append(..)
                | Op::GrowLast(_)
                | Op::Unfold(..)
                | Op::Reveal(..)
        ) || matches!(op, Op::Filter(_) | Op::Reset);
        if !changes_rows && (self.model.focus != before || matches!(op, Op::End)) {
            self.model.arrive();
        }
        if !changes_rows {
            let follows = self.model.follows();
            self.model.look_at_end(follows);
        }
        moved
    }

    fn step(&mut self, op: &Op) -> bool {
        let Self { h, model } = self;
        let before = model.focus;
        let in_range = model.range.is_some();
        // A single step from the row at an end leaves the list.
        let above = model.index(model.focus).unwrap();
        let below = model.shown().len() - 1 - above;
        match op {
            Op::Down(n) => {
                let n = below.min(*n);
                h.dispatch_key_tokens(&"j ".repeat(n));
                for _ in 0..n {
                    model.step(1);
                }
            }
            Op::Up(n) => {
                let n = above.min(*n);
                h.dispatch_key_tokens(&"k ".repeat(n));
                for _ in 0..n {
                    model.step(-1);
                }
            }
            Op::End => {
                h.dispatch_key_tokens("shift-g");
                model.step(isize::MAX);
            }
            Op::Start => {
                h.dispatch_key_tokens("g g");
                model.step(isize::MIN);
            }
            Op::CountDown(n) => {
                h.dispatch_key_tokens(&count(*n, "j"));
                model.step(*n as isize);
            }
            Op::CountUp(n) => {
                h.dispatch_key_tokens(&count(*n, "k"));
                model.step(-(*n as isize));
            }
            Op::HalfDown => {
                h.dispatch_key_tokens("ctrl-d");
                model.step(6);
            }
            Op::HalfUp => {
                h.dispatch_key_tokens("ctrl-u");
                model.step(-6);
            }
            Op::Find(at) if !in_range => {
                let shown = model.shown();
                let row = &shown[at % shown.len()];
                h.dispatch_key_tokens("/");
                h.simulate_input(&format!("Row {}.", row.id));
                h.dispatch_key_tokens("enter z t");
                model.focus = row.id;
                model.scroll_to(model.place(row.id).0 - 6.);
            }
            Op::Wheel(dy) => {
                h.scroll_at(200., 250., 0., *dy);
                model.wheel(*dy);
                return false;
            }
            Op::Mark if !in_range => {
                h.dispatch_key_tokens("x");
                if !model.marks.remove(&model.focus) {
                    model.marks.insert(model.focus);
                }
                return false;
            }
            Op::Range if !in_range => {
                h.dispatch_key_tokens("v");
                model.range = Some(model.focus);
                return false;
            }
            Op::Escape if in_range => {
                h.dispatch_key_tokens(", escape escape");
                model.range = None;
                return false;
            }
            Op::Accept if in_range => {
                h.dispatch_key_tokens("enter");
                let range = model.ranged();
                if range.iter().all(|id| model.marks.contains(id)) {
                    model.marks.retain(|id| !range.contains(id));
                } else {
                    model.marks.extend(range);
                }
                model.range = None;
                return false;
            }
            Op::Copy => {
                h.dispatch_key_tokens(if in_range { "y" } else { "y y" });
                let ids = [model.ranged(), model.marked(), vec![model.focus]];
                let ids = ids.iter().find(|ids| !ids.is_empty()).unwrap();
                model.copied = Some(model.texts(ids));
                model.range = None;
                return false;
            }
            Op::Comment => {
                h.dispatch_key_tokens(", c");
                let range = model.ranged();
                model.marks.extend(range);
                model.range = None;
                model.commented = model.marked();
                return false;
            }
            Op::Filter(kind) if !in_range => {
                h.dispatch_key_tokens(":");
                h.simulate_input(&format!("filter {}", kind.unwrap_or("clear")));
                h.dispatch_key_tokens("enter");
                let focus = model.rows.iter().find(|row| row.id == model.focus);
                if kind.is_none_or(|kind| focus.unwrap().text().contains(kind)) {
                    model.change(|model| model.filter = *kind);
                } else if model.follows() {
                    model.filter = *kind;
                    model.focus = model.last();
                    model.offset = model.lowest_offset();
                    model.look_at_end(true);
                } else {
                    model.filter = *kind;
                    model.focus = model.shown()[0].id;
                    model.offset = 0.;
                    model.look_at_end(false);
                }
                return false;
            }
            Op::Insert(at, count, lines) => {
                let at = at % (model.rows.len() + 1);
                let ids = model.next_id..model.next_id + count;
                model.next_id += count;
                let new = ids.map(|id| Row {
                    id,
                    lines: 1 + (id + lines) % 6,
                });
                model.change(|model| drop(model.rows.splice(at..at, new)));
                self.send_rows();
                return false;
            }
            Op::Remove(at, count) => {
                let at = at % model.rows.len();
                let end = (at + count).min(model.rows.len());
                model.change(|model| drop(model.rows.drain(at..end)));
                self.send_rows();
                return false;
            }
            Op::Resize(at, lines) => {
                let at = at % model.rows.len();
                model.change(|model| model.rows[at].lines = *lines);
                self.send_rows();
                return false;
            }
            Op::Append(count, lines) => {
                let ids = model.next_id..model.next_id + count;
                model.next_id += count;
                let new = ids.map(|id| Row { id, lines: *lines });
                model.change(|model| model.rows.extend(new));
                self.send_rows();
                return false;
            }
            Op::Unfold(count, lines) => {
                let ids = model.next_id..model.next_id + count;
                model.next_id += count;
                let new = ids.map(|id| Row { id, lines: *lines });
                let focus = model.focus;
                let at = model.rows.iter().position(|row| row.id == focus).unwrap() + 1;
                let unfold = |model: &mut Model| drop(model.rows.splice(at..at, new));
                if in_range {
                    model.change(unfold);
                } else {
                    model.change_and_ask(unfold);
                }
                let rows = model.rows.clone();
                h.dispatch_app_msg(Msg::Unfold(rows, focus));
                return false;
            }
            Op::Reveal(at, count, align) if !in_range => {
                let shown = model.shown();
                let id = shown[at % shown.len()].id;
                let ids = model.next_id..model.next_id + count;
                model.next_id += count;
                let new = ids.map(|id| Row {
                    id,
                    lines: 1 + id % 6,
                });
                model.rows.splice(0..0, new);
                model.focus = id;
                let (top, bottom) = model.place(id);
                model.scroll_to(match align {
                    ScrollAlign::Top => top - 6.,
                    ScrollAlign::Center => (top + bottom - VIEW) / 2.,
                    ScrollAlign::Bottom => bottom + 6. - VIEW,
                });
                model.arrive();
                if model.follows() {
                    model.offset = model.lowest_offset();
                }
                model.look_at_end(model.follows());
                h.dispatch_app_msg(Msg::Reveal(model.rows.clone(), id, *align));
                return false;
            }
            Op::GrowLast(lines) => {
                let last = model.last();
                let grow = |row: &&mut Row| row.id == last;
                model.change(|model| {
                    let row = model.rows.iter_mut().find(grow).unwrap();
                    row.lines = (row.lines + lines).min(7);
                });
                self.send_rows();
                return false;
            }
            Op::Reset => {
                h.dispatch_app_msg(Msg::Rows(Vec::new()));
                model.range = None;
                if model.follows() {
                    model.offset = model.lowest_offset();
                }
                let follows = model.follows();
                model.look_at_end(follows);
                self.send_rows();
                return false;
            }
            _ => return false,
        }
        model.focus != before
    }

    fn check(&mut self, moved: bool) -> Result<(), TestCaseError> {
        let Self { h, model } = self;
        let seen = h.observe();
        prop_assert_eq!(&seen.focused_id, &format!("doc:row:{}", model.focus));
        let range: Vec<_> = model.ranged().iter().map(usize::to_string).collect();
        prop_assert_eq!(seen.visual_range, range);
        prop_assert_eq!(seen.selection_counts[LIST], model.marks.len());
        prop_assert!(seen.invariants_ok, "{:?}", seen.invariant_errors);

        let (top, bottom) = model.place(model.focus);
        if let Some(row) = seen.target_bounds.get(&seen.focused_id) {
            let view = row.clip.unwrap();
            let (is, wanted) = (row.bounds.y - view.y, top - model.offset);
            prop_assert!(
                (is - wanted).abs() < 0.6,
                "the row is at {is}, not {wanted}"
            );
            prop_assert!((row.bounds.h - (bottom - top)).abs() < 1.);
            if moved {
                prop_assert!(row.fully_visible, "{row:?}");
            }
        } else {
            prop_assert!(!moved, "moved focus `{}` must be visible", seen.focused_id);
            let bounds = seen
                .focused_bounds
                .expect("focused row stays mounted in virtualized lists");
            prop_assert!((bounds.h - (bottom - top)).abs() < 1.);
        }
        let status = &seen.table_scroll_status[LIST];
        let shown = model.places();
        prop_assert_eq!(status.total_rows, shown.len());
        let first = shown.iter().position(|place| model.is_seen(*place));
        let near = status.remaining_above.abs_diff(first.unwrap());
        prop_assert!(near <= 1, "{} above", status.remaining_above);

        if let Some(end) = &model.end {
            let (follows, unseen) = h.read_app(|app| app.end.get());
            prop_assert_eq!((follows, unseen), (model.follows(), end.unseen));
        }
        if let Some(copied) = &model.copied {
            let clipboard = h.clipboard_text();
            prop_assert_eq!(clipboard.as_ref(), Some(copied));
        }
        let commented: Vec<_> = model.commented.iter().map(usize::to_string).collect();
        prop_assert_eq!(h.read_app(|app| app.commented.clone()), commented);
        Ok(())
    }
}

#[test]
fn refiltering_while_focus_is_scrolled_away_does_not_snap_viewport() {
    let ops = [
        Op::Filter(Some("other")),
        Op::Down(4),
        Op::Wheel(64.0),
        Op::Mark,
        Op::Escape,
        Op::Filter(None),
    ];
    let mut pair = Pair::new((0..90).map(|id| 1 + id * 59 % 11 % 6).collect(), false);
    for (at, op) in ops.iter().enumerate() {
        let moved = pair.run(op);
        pair.check(moved)
            .unwrap_or_else(|e| panic!("step {at}, {op:?}: {e}"));
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_long_list_agrees_with_a_plain_model(
        ops in prop::collection::vec(op(), 1..45),
        count in 90..220usize,
        salt in 0..90usize,
    ) {
        let mut pair = Pair::new((0..count).map(|id| 1 + id * salt % 11 % 6).collect(), false);
        for (at, op) in ops.iter().enumerate() {
            let moved = pair.run(op);
            pair.check(moved)
                .map_err(|e| TestCaseError::fail(format!("step {at}, {op:?}: {e}")))?;
        }
    }

    #[test]
    fn a_live_list_agrees_with_a_plain_model(
        ops in prop::collection::vec(live_op(), 1..45),
        count in 90..220usize,
        salt in 0..90usize,
    ) {
        let mut pair = Pair::new((0..count).map(|id| 1 + id * salt % 11 % 6).collect(), true);
        for (at, op) in ops.iter().enumerate() {
            let moved = pair.run(op);
            pair.check(moved)
                .map_err(|e| TestCaseError::fail(format!("step {at}, {op:?}: {e}")))?;
        }
    }
}
