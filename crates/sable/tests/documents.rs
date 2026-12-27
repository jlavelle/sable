#![cfg(feature = "testkit")]

use std::cell::{Cell, RefCell};

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

const LIST: &str = "doc";

#[derive(Clone, Debug)]
struct Line {
    id: usize,
    words: usize,
    note: bool,
    part: &'static str,
    folded: &'static str,
    found: String,
}

impl ModalItem for Line {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.id
    }
    fn search_haystack(&self) -> String {
        self.text() + &self.found
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.text())
    }
}

const BLANK: usize = usize::MAX;

impl Line {
    fn new(id: usize) -> Self {
        Self {
            id,
            words: id * 7 % 40,
            note: false,
            part: "",
            folded: "",
            found: String::new(),
        }
    }

    fn text(&self) -> String {
        if self.words == BLANK {
            return String::new();
        }
        format!("Line {}.{}", self.id, " word".repeat(self.words))
    }

    fn has_links(&self) -> bool {
        self.id % 5 == 3
    }
}

#[derive(Default)]
struct Doc {
    lines: Vec<Line>,
    draft: String,
    grouped: bool,
    alike: bool,
    drawn: Cell<usize>,
    frames: Cell<u32>,
    log: Vec<String>,
    marked: Vec<String>,
    folds: bool,
    hides_position: bool,
    ranges: RefCell<Vec<Option<Vec<String>>>>,
    binds_q: bool,
}

#[derive(Clone)]
enum Msg {
    Fold(String, Fold),
    Open(usize),
    Follow(String),
    Note(String),
    Send(usize),
    Comment,
    Quote,
    Insert(usize, usize),
    Remove(usize, usize),
    Words(usize, usize),
    OpenNote(usize),
    Top,
    Focus(String),
    Type(String),
}

impl Doc {
    fn new(count: usize) -> Self {
        Self {
            lines: (1..=count).map(Line::new).collect(),
            ..Self::default()
        }
    }

    fn line(&self, line: &Line, ui: &mut UiFrame<'_, Msg>) -> El {
        self.drawn.set(self.drawn.get() + 1);
        let id = line.id;
        if self.alike {
            return El::row(vec![El::text("The same line"), El::text("Ready")]);
        }
        let mut spans = vec![TextSpan::new(SpanStyle::Plain, line.text()).into()];
        if line.has_links() {
            for name in ["plan", "rest"] {
                spans.push(TextSpan::new(SpanStyle::Plain, " See ").into());
                let message = Msg::Follow(format!("{name} {id}"));
                spans.push(ParagraphSpan::link(name, format!("the {name}"), message));
            }
        }
        let style = TypeStyle::new(TextRole::Body);
        let text = ui.link_paragraph(&format!("text:{id}"), style, spans);
        if !line.note {
            return text;
        }
        let field = ui.vim_field(
            &format!("note:{id}"),
            "Comment",
            &self.draft,
            true,
            Msg::Note,
        );
        let send = ui.action_button(format!("send:{id}"), "Send", None, Msg::Send(id));
        El::stack(vec![text, field, send])
    }
}

impl ModalApp for Doc {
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
        keys.bind('c', "Comment on lines", Msg::Comment).unwrap();
        if self.binds_q {
            keys.bind('q', "Quote lines", Msg::Quote).unwrap();
        }
        keys
    }
    fn on_fold_row(&self, table: &'static str, key: &str, fold: Fold) -> Option<Msg> {
        (self.folds && table == LIST).then(|| Msg::Fold(key.into(), fold))
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Fold(key, fold) => self.log.push(format!("{fold:?} {key}")),
            Msg::Open(id) => self.log.push(format!("open {id}")),
            Msg::Quote => {
                let marks = ctx.selected_keys(LIST).join(" ");
                self.log.push(format!("quote {marks}"));
            }
            Msg::Follow(link) => self.log.push(link),
            Msg::Note(text) => {
                self.log.push(format!("note {text}"));
                self.draft = text;
            }
            Msg::Send(id) => self.log.push(format!("send {id} {}", self.draft)),
            Msg::OpenNote(id) => {
                for line in self.lines.iter_mut().filter(|line| line.id == id) {
                    line.note = true;
                }
            }
            Msg::Comment => {
                let marks = ctx.table_selection(LIST).map(|s| s.matching.clone());
                self.marked = marks.unwrap_or_default();
            }
            Msg::Insert(at, count) => {
                let next = self.lines.iter().map(|line| line.id).max().unwrap_or(0) + 1;
                self.lines
                    .splice(at..at, (next..next + count).map(Line::new));
            }
            Msg::Remove(at, count) => drop(self.lines.drain(at..at + count)),
            Msg::Words(id, words) => {
                for line in self.lines.iter_mut().filter(|line| line.id == id) {
                    line.words = words;
                }
            }
            Msg::Top => ctx.scroll_to_top(LIST),
            Msg::Focus(id) => ctx.focus_control(id),
            Msg::Type(id) => ctx.type_in_field(id),
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        self.drawn.set(0);
        self.frames.set(self.frames.get() + 1);
        let mut spec = TableSpec::new(LIST, vec![]);
        if self.grouped {
            spec = spec.grouped_by(|line: &Line| line.part.into());
        }
        let options = TableOptions {
            hide_position: self.hides_position,
            ..TableOptions::default()
        };
        let before = ui.open_range(LIST);
        let mut lines = self.lines.clone();
        if let Some(query) = ui.search_query() {
            for line in lines.iter_mut().filter(|l| ui.search_matches(l.folded)) {
                line.found = format!(" {query}");
            }
        }
        let list = ui.list_with(
            &spec,
            &lines,
            options,
            |line: &Line, ui: &mut UiFrame<'_, Msg>| self.line(line, ui),
            |line| Msg::Open(line.id),
        );
        let range = ui.open_range(LIST);
        assert_eq!(range, before);
        assert_eq!(ui.open_range("other"), None);
        self.ranges.borrow_mut().push(range);
        El::fill_stack(vec![list])
    }
}

fn open(app: Doc) -> ShellTestHarness<Doc> {
    let mut h = ShellTestHarness::with_viewport(app, 700., 520.);
    let first = h.read_app(|app| app.lines[0].id);
    h.click_target(&row(first));
    h
}

fn doc(count: usize) -> ShellTestHarness<Doc> {
    open(Doc::new(count))
}

fn row(id: usize) -> String {
    format!("{LIST}:row:{id}")
}

fn focused(h: &mut ShellTestHarness<Doc>) -> String {
    h.observe().focused_id
}

fn press(h: &mut ShellTestHarness<Doc>, keys: &str, stop: usize) {
    h.dispatch_key_tokens(keys);
    assert_eq!(focused(h), row(stop), "{keys}");
    let bounds = h.observe().target_bounds[&row(stop)];
    let taller = bounds.clip.is_some_and(|clip| bounds.bounds.h > clip.h);
    assert!(
        bounds.fully_visible || taller,
        "{keys} left row {stop} at {bounds:?}"
    );
    h.assert_invariants(keys);
}

fn top_of(h: &mut ShellTestHarness<Doc>, id: usize) -> f32 {
    h.target_bounds(&row(id)).y
}

fn assert_still(h: &mut ShellTestHarness<Doc>, id: usize, before: f32, why: &str) {
    let now = top_of(h, id);
    assert!((now - before).abs() < 1.5, "{why}: {before} to {now}");
}

fn wheel(h: &mut ShellTestHarness<Doc>, dy: f32) {
    h.scroll_at(300., 300., 0., dy);
}

fn log(h: &mut ShellTestHarness<Doc>) -> Vec<String> {
    h.read_app(|app| app.log.clone())
}

#[test]
fn a_row_drawn_with_ui_holds_links_and_is_still_a_row_of_a_list() {
    let mut h = doc(40);
    h.click_target("text:3:plan");
    assert_eq!(log(&mut h), ["plan 3"]);
    h.dispatch_key_tokens("f");
    let keys = h.hint_keys_for("text:3:rest").unwrap();
    h.dispatch_key_tokens(&keys);
    assert_eq!(log(&mut h), ["plan 3", "rest 3"]);
    h.dispatch_key_tokens("g g");
    press(&mut h, "j", 2);
    h.dispatch_key_tokens("enter");
    assert_eq!(log(&mut h).pop().unwrap(), "open 2");
    h.dispatch_key_tokens("x j j x");
    assert_eq!(h.observe().selection_counts[LIST], 2);
    h.dispatch_key_tokens("y y");
    let copied = h.clipboard_text().unwrap();
    assert!(copied.starts_with("Line 2."), "{copied}");
    assert!(copied.contains("\nLine 4."), "{copied}");
    h.dispatch_key_tokens("/");
    h.simulate_input("Line 31.");
    press(&mut h, "enter", 31);
    h.dispatch_key_tokens(":");
    h.simulate_input("filter Line 3");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().table_scroll_status[LIST].total_rows, 11);
}

#[test]
fn only_the_rows_near_the_view_are_drawn() {
    let mut h = doc(3000);
    let few = |h: &mut ShellTestHarness<Doc>, why: &str| {
        let drawn = h.read_app(|app| app.drawn.get());
        assert!((5..150).contains(&drawn), "{drawn} rows drawn {why}");
    };
    few(&mut h, "at the start");
    press(&mut h, "shift-g", 3000);
    few(&mut h, "at the end");
    press(&mut h, "k", 2999);
    press(&mut h, "4 0 k", 2959);
    press(&mut h, "g g", 1);
    press(&mut h, "ctrl-d", 7);
    press(&mut h, "ctrl-u", 1);
    h.dispatch_key_tokens("/");
    h.simulate_input("Line 1500.");
    press(&mut h, "enter", 1500);
    few(&mut h, "after a search");
    press(&mut h, "j", 1501);
    h.dispatch_app_msg(Msg::Top);
    assert_eq!(h.observe().table_scroll_status[LIST].remaining_above, 0);
}

#[test]
fn hints_belong_to_the_rows_in_view() {
    let mut h = doc(900);
    press(&mut h, "shift-g", 900);
    h.dispatch_key_tokens("f");
    let seen = h.observe();
    let view = seen.target_bounds[&row(900)].clip.unwrap();
    assert!(seen.active_hints.contains_key(&row(900)));
    for id in seen.active_hints.keys().filter(|id| id.contains(':')) {
        if let Some(target) = seen
            .target_bounds
            .get(id)
            .filter(|_| !id.starts_with("nav:"))
        {
            assert!(target.bounds.bottom() > view.y && target.bounds.y < view.bottom());
        }
    }
}

#[test]
fn a_range_and_a_copy_reach_rows_that_are_not_drawn() {
    let mut h = doc(900);
    h.dispatch_key_tokens("j v shift-g");
    assert_eq!(h.observe().visual_range.len(), 899);
    h.dispatch_key_tokens("y");
    let copied = h.clipboard_text().unwrap();
    let copied: Vec<_> = copied.lines().collect();
    let all: Vec<_> = (2..=900).map(|id| Line::new(id).text()).collect();
    assert_eq!(copied, all);
    h.dispatch_key_tokens("g g v 9 9 j enter");
    assert_eq!(h.observe().selection_counts[LIST], 100);
    h.dispatch_key_tokens("shift-g y y");
    assert_eq!(h.clipboard_text().unwrap().lines().count(), 100);
}

#[test]
fn the_row_under_the_cursor_stays_while_rows_above_it_change() {
    let mut h = doc(900);
    press(&mut h, "4 0 j", 41);
    let before = top_of(&mut h, 41);
    let changes = [
        (Msg::Insert(0, 200), "rows arrive at the top"),
        (Msg::Insert(238, 1), "a row arrives just above"),
        (Msg::Remove(10, 150), "rows leave"),
        (Msg::Words(39, 90), "a row above gets taller"),
        (Msg::Words(38, 0), "a row above gets shorter"),
        (Msg::OpenNote(40), "a field opens above"),
        (Msg::Insert(400, 5), "rows arrive below"),
    ];
    for (change, why) in changes {
        h.dispatch_app_msg(change);
        assert_eq!(focused(&mut h), row(41), "{why}");
        assert_still(&mut h, 41, before, why);
    }
}

#[test]
fn a_new_row_above_the_first_one_leaves_the_cursor_where_it_is() {
    let mut h = doc(200);
    let before = top_of(&mut h, 1);
    h.dispatch_app_msg(Msg::Insert(0, 3));
    assert_still(&mut h, 1, before, "at the top");
}

#[test]
fn the_view_goes_by_the_wheel_without_jumps() {
    let mut h = doc(900);
    for step in 0..60 {
        let seen = h.observe();
        let (id, bounds) = seen
            .target_bounds
            .iter()
            .find(|(id, at)| {
                id.starts_with("doc:row:") && at.clip.is_some_and(|c| at.bounds.y > c.y + 130.)
            })
            .unwrap();
        let (id, before) = (id.clone(), bounds.bounds.y);
        wheel(&mut h, -120.);
        let now = h.target_bounds(&id).y;
        assert!(
            (before - 120. - now).abs() < 1.5,
            "step {step}: {id} went from {before} to {now}"
        );
    }
    let above = h.observe().table_scroll_status[LIST].remaining_above;
    assert!(above > 80, "{above}");
    h.assert_invariants("after the wheel");
}

#[test]
fn a_field_keeps_its_text_when_its_row_scrolls_out() {
    let mut app = Doc::new(900);
    app.lines[4].note = true;
    let mut h = open(app);
    h.click_target("note:5");
    h.simulate_input("half a sent");
    for _ in 0..20 {
        wheel(&mut h, -200.);
    }
    assert!(!h.observe().visible_targets.contains(&"note:5".to_owned()));
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.simulate_input("ence");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(log(&mut h), ["note half a sentence"]);
    h.assert_target_visible("note:5");
}

#[test]
fn a_click_on_a_control_in_a_row_does_not_focus_the_row() {
    let mut app = Doc::new(40);
    app.lines[4].note = true;
    let mut h = open(app);
    h.click_target("note:5");
    assert_eq!(focused(&mut h), "note:5");
    h.simulate_input("typed");
    assert_eq!(h.observe().mode_badge, "INSERT");
    wheel(&mut h, -100.);
    h.click_target("send:5");
    assert_eq!(focused(&mut h), "send:5");
    assert_eq!(log(&mut h), ["note typed", "send 5 typed"]);
    wheel(&mut h, 200.);
    h.click_target("text:3:rest");
    assert_eq!(focused(&mut h), "text:3:rest");
    let plain = h.target_bounds(&row(4));
    h.click_at(plain.x + 30., plain.y + 8.);
    assert_eq!(focused(&mut h), row(4));
}

#[test]
fn text_can_be_selected_past_the_edge_of_the_view() {
    let mut h = doc(900);
    let first = h.target_bounds(&row(1));
    let clip = h.observe().target_bounds[&row(1)].clip.unwrap();
    h.press_at(first.x + 24., first.y + 14.);
    h.drag_to(first.x + 60., first.y + 14.);
    for _ in 0..90 {
        h.drag_to(first.x + 60., clip.bottom() + 20.);
        h.advance_time(std::time::Duration::from_millis(35));
    }
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.release_at(first.x + 60., clip.bottom() + 20.);
    h.dispatch_key_tokens("ctrl-c");
    let copied = h.clipboard_text().unwrap();
    let copied: Vec<_> = copied.lines().collect();
    assert!(copied.len() > 30, "{} lines", copied.len());
    for (index, line) in copied.iter().enumerate().skip(1).take(copied.len() - 2) {
        assert!(line.starts_with(&format!("Line {}.", index + 1)), "{line}");
    }
}

#[test]
fn text_keys_reach_rows_that_are_not_drawn() {
    let mut h = doc(300);
    let mut lines: Vec<_> = (1..=300).map(|id| Line::new(id).text()).collect();
    for (at, line) in lines.iter_mut().enumerate() {
        if Line::new(at + 1).has_links() {
            line.push_str(" See the plan See the rest");
        }
    }
    let mut copy = |keys: &str| {
        h.dispatch_key_tokens(keys);
        assert!(h.observe().mode_kind.starts_with("Text"), "{keys}");
        h.clipboard_text().unwrap()
    };
    assert_eq!(copy("ctrl-t ctrl-a y"), lines.join("\n"));
    assert!(lines[299].ends_with(&copy("g g shift-g shift-v y")));
    assert!(lines[0].starts_with(&copy("g g shift-v y")));
    let paged = copy("ctrl-d ctrl-d ctrl-d ctrl-d v ctrl-d ctrl-d ctrl-d y");
    assert!(lines.join("\n").contains(&paged) && paged.lines().count() > 8);
    h.dispatch_key_tokens("escape");
    assert_eq!(focused(&mut h), row(1));
    h.assert_target_visible(&row(1));
}

#[test]
fn the_ends_of_a_text_are_near_whatever_its_length() {
    let mut app = Doc::new(1500);
    for (at, line) in app.lines.iter_mut().enumerate() {
        line.part = ["one", "two", "three"][at / 500];
    }
    app.grouped = true;
    let mut h = open(app);
    h.dispatch_key_tokens("ctrl-t");
    for keys in ["shift-g", "g g", "v shift-g", "k k", "j", "ctrl-a"] {
        h.dispatch_key_tokens(keys);
        let drawn = h.read_app(|app| app.drawn.get());
        assert!(drawn < 200, "{drawn} rows drawn after {keys}");
    }
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.dispatch_key_tokens("y");
    let copied = h.clipboard_text().unwrap();
    let lines: Vec<_> = (copied.lines())
        .filter(|line| line.starts_with("Line "))
        .collect();
    assert_eq!(lines.len(), 1500);
    for (id, line) in (1..).zip(lines) {
        assert!(line.starts_with(&Line::new(id).text()), "{line}");
    }
    h.dispatch_key_tokens("shift-g");
    assert!(h.read_app(|app| app.drawn.get()) < 200);
}

#[test]
fn a_control_takes_the_focus_before_its_row_is_drawn() {
    let mut h = doc(2000);
    for id in [1703, 48, 998] {
        let link = format!("text:{id}:rest");
        h.dispatch_app_msg(Msg::Focus(link.clone()));
        assert_eq!(focused(&mut h), link);
        h.assert_target_visible(&link);
        h.assert_invariants(&link);
        assert!(h.read_app(|app| app.drawn.get()) < 200);
    }
    h.dispatch_app_msg(Msg::OpenNote(1500));
    h.dispatch_app_msg(Msg::Type("note:1500".into()));
    h.dispatch_key_tokens("h i");
    h.assert_target_visible("note:1500");
    h.dispatch_key_tokens("escape escape");
    h.read_app(|app| assert_eq!(app.draft, "hi"));
    h.dispatch_app_msg(Msg::Focus("text:9999:rest".into()));
    assert_eq!(focused(&mut h), "note:1500");
}

#[test]
fn the_caret_follows_its_row_through_lines_that_look_alike() {
    let mut app = Doc::new(300);
    app.alike = true;
    let mut h = open(app);
    h.dispatch_key_tokens("ctrl-t");
    for _ in 0..90 {
        h.dispatch_key_tokens("j");
        assert_eq!(h.observe().mode_kind, "TextCursor");
    }
    assert!(h.observe().table_scroll_status[LIST].remaining_above > 60);
    h.dispatch_key_tokens("shift-v k k y");
    assert_eq!(h.clipboard_text().unwrap().lines().count(), 3);
}

#[test]
fn the_wheel_scrolls_away_from_the_caret() {
    let mut h = doc(2000);
    h.dispatch_key_tokens("ctrl-t");
    let mut above = 0;
    for _ in 0..8 {
        wheel(&mut h, -700.);
        let now = h.observe().table_scroll_status[LIST].remaining_above;
        assert!(now > above, "{above} to {now}");
        above = now;
    }
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("j");
    assert!(h.observe().table_scroll_status[LIST].remaining_above < 3);
}

#[test]
fn a_command_in_a_range_sees_the_range_as_the_selection() {
    let mut h = doc(200);
    h.dispatch_key_tokens("j v j j ,");
    assert_eq!(h.observe().visual_range, ["2", "3", "4"]);
    assert!(h.observe().local_commands.is_some());
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiVisual");
    assert_eq!(h.observe().visual_range, ["2", "3", "4"]);
    assert_eq!(h.observe().selection_counts[LIST], 0);
    h.dispatch_key_tokens("j , z");
    assert_eq!(h.observe().visual_range, ["2", "3", "4", "5"]);
    h.dispatch_key_tokens(", c");
    assert_eq!(h.read_app(|app| app.marked.clone()), ["2", "3", "4", "5"]);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    // Enter would unmark a range that is marked already.
    h.dispatch_key_tokens("k v k , c");
    assert_eq!(h.read_app(|app| app.marked.clone()), ["2", "3", "4", "5"]);
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().selection_counts[LIST], 0);
}

#[test]
fn q_after_the_comma_runs_the_command_that_is_bound_to_it() {
    let mut app = Doc::new(200);
    app.binds_q = true;
    let mut h = open(app);
    h.dispatch_key_tokens("j ,");
    let shown = h.observe().local_commands.unwrap();
    assert_eq!(shown[&'q'], "Quote lines");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().local_commands.is_none());
    assert!(h.read_app(|app| app.log.is_empty()));
    h.dispatch_key_tokens(", q");
    assert_eq!(h.read_app(|app| app.log.clone()), ["quote "]);

    h.dispatch_key_tokens("v j ,");
    assert_eq!(h.observe().local_commands.unwrap()[&'q'], "Quote lines");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiVisual");
    assert_eq!(h.observe().visual_range, ["2", "3"]);
    h.dispatch_key_tokens(", q");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.read_app(|app| app.log.clone()), ["quote ", "quote 2 3"]);
}

#[test]
fn q_after_the_comma_cancels_when_nothing_is_bound_to_it() {
    let mut h = doc(200);
    h.dispatch_key_tokens("j , q");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().local_commands.is_none());
    let status = h.observe().status_msg;
    assert!(!status.contains("undefined"), "{status}");
    h.dispatch_key_tokens("v j , q");
    assert_eq!(h.observe().mode_kind, "UiVisual");
    assert_eq!(h.observe().visual_range, ["2", "3"]);
    assert_eq!(h.observe().selection_counts[LIST], 0);
}

#[test]
fn a_command_does_nothing_when_its_range_changed_under_it() {
    let mut h = doc(200);
    h.dispatch_key_tokens("j v j j ,");
    h.dispatch_app_msg(Msg::Insert(2, 1));
    h.dispatch_key_tokens("c");
    assert!(h.read_app(|app| app.marked.is_empty()));
    assert!(h.observe().status_msg.contains("Rows changed"));
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(focused(&mut h), row(4));
}

#[test]
fn a_heading_stands_above_each_part_of_a_long_document() {
    let mut app = Doc::new(600);
    app.grouped = true;
    for line in &mut app.lines {
        line.part = ["Start", "Middle", "End"][(line.id - 1) / 200];
    }
    let mut h = open(app);
    assert!(h.screen_text().contains("Start 200"));
    h.dispatch_key_tokens("/");
    h.simulate_input("Line 401.");
    press(&mut h, "enter", 401);
    h.dispatch_key_tokens("z t");
    press(&mut h, "k", 400);
    press(&mut h, "j", 401);
    assert!(h.screen_text().contains("End 200"));
    press(&mut h, "shift-g", 600);
    press(&mut h, "g g", 1);
    assert!(h.screen_text().contains("Start 200"));
}

/// Prints how long each action takes, and the frames that it draws:
/// `cargo test --release -p sable --features testkit --test documents -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement to run by hand"]
fn measure_long_documents() {
    type Act = fn(&mut ShellTestHarness<Doc>);
    for count in [400, 1_500, 5_000] {
        let start = std::time::Instant::now();
        let mut h = ShellTestHarness::with_viewport(Doc::new(count), 1488., 1040.);
        println!("{count} rows, open: {:.1?}", start.elapsed());
        h.click_target(&row(1));
        let mut time = |what: &str, times: u32, act: Act| {
            h.read_app(|app| app.frames.set(0));
            let start = std::time::Instant::now();
            (0..times).for_each(|_| act(&mut h));
            let took = start.elapsed();
            let frames = h.read_app(|app| app.frames.get()).max(1);
            println!(
                "{count} rows, {what}: {:.1?}, {:.1} frames of {:.1?}",
                took / times,
                f64::from(frames) / f64::from(times),
                took / frames,
            );
        };
        time("an update", 20, |h| h.dispatch_app_msg(Msg::Remove(0, 0)));
        time("j", 60, |h| h.dispatch_key_tokens("j"));
        time("a wheel step", 20, |h| wheel(h, -100.));
        time("G", 1, |h| h.dispatch_key_tokens("shift-g"));
        time("a range of all rows", 1, |h| h.dispatch_key_tokens("v g g"));
        time("j in that range", 20, |h| h.dispatch_key_tokens("j"));
        time("text mode", 1, |h| h.dispatch_key_tokens("escape ctrl-t"));
        time("G in text mode", 1, |h| h.dispatch_key_tokens("shift-g"));
        time("gg in text mode", 1, |h| h.dispatch_key_tokens("g g"));
        time("a copy of all text", 1, |h| {
            h.dispatch_key_tokens("ctrl-a ctrl-c");
        });
    }
}

#[test]
fn the_ring_steps_through_the_controls_in_a_row() {
    let mut app = Doc::new(200);
    app.lines[2].note = true;
    let mut h = open(app);
    let mut walk = |steps: &[(&str, &str)]| {
        for (keys, stop) in steps {
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().focused_id, *stop, "{keys}");
            h.assert_invariants(keys);
        }
    };
    walk(&[
        ("j", "doc:row:2"),
        ("w", "doc:row:3"),
        ("w", "text:3:plan"),
        ("w", "text:3:rest"),
        ("w", "note:3"),
        ("w", "send:3"),
        ("w", "doc:row:4"),
        ("b", "send:3"),
        ("0", "doc:row:3"),
        ("$", "send:3"),
        ("j", "doc:row:4"),
        ("k", "doc:row:3"),
        ("l", "text:3:plan"),
        ("2 l", "note:3"),
        ("h", "text:3:rest"),
        ("k", "doc:row:2"),
        ("j l h", "doc:row:3"),
        ("h", "doc:row:3"),
        ("$ l", "send:3"),
        ("escape", "doc:row:3"),
        ("4 w", "send:3"),
        ("5 w", "doc:row:8"),
        ("w w", "text:8:rest"),
        ("w", "doc:row:9"),
        ("3 b", "doc:row:8"),
    ]);
}

#[test]
fn keys_for_a_row_work_from_a_link_in_it() {
    let mut h = doc(200);
    h.dispatch_key_tokens("2 j w");
    assert_eq!(focused(&mut h), "text:3:plan");
    h.dispatch_key_tokens("x");
    assert_eq!(h.observe().selection_counts[LIST], 1);
    assert_eq!(focused(&mut h), "text:3:plan");
    h.dispatch_key_tokens("x enter");
    assert_eq!(h.observe().selection_counts[LIST], 0);
    h.read_app(|app| assert_eq!(app.log, ["plan 3"]));
    h.dispatch_key_tokens("v j");
    assert_eq!(h.observe().visual_range, ["3", "4"]);
    h.dispatch_key_tokens("escape k w z t");
    let clip = h.observe().target_bounds["text:3:plan"].clip.unwrap();
    assert!(h.target_bounds("text:3:plan").y < clip.y + 30.);
    press(&mut h, "shift-g", 200);
    press(&mut h, "k k w g g", 1);
    h.dispatch_key_tokens("2 j w ctrl-d");
    assert!(focused(&mut h).starts_with("doc:row:"));
}

#[test]
fn a_row_shows_whole_around_the_control_that_has_the_focus() {
    let mut h = doc(200);
    let shown = |h: &mut ShellTestHarness<Doc>, id: &str| {
        let bounds = h.observe().target_bounds[id];
        assert!(bounds.fully_visible, "{id} at {bounds:?}");
    };
    let last = |h: &mut ShellTestHarness<Doc>| {
        let seen = h.observe();
        let ids = (1..=200).rev();
        ids.map(row)
            .find(|id| seen.target_bounds.get(id).is_some_and(|b| b.fully_visible))
            .and_then(|id| id.rsplit(':').next()?.parse::<usize>().ok())
            .unwrap()
    };
    let id = last(&mut h);
    let keys = format!("{} j", id - 1);
    h.dispatch_key_tokens(&keys.chars().map(|c| format!("{c} ")).collect::<String>());
    assert_eq!(focused(&mut h), row(id));
    h.dispatch_app_msg(Msg::OpenNote(id));
    shown(&mut h, &row(id));
    shown(&mut h, &format!("send:{id}"));

    h.dispatch_app_msg(Msg::OpenNote(150));
    h.dispatch_app_msg(Msg::Type("note:150".into()));
    shown(&mut h, "send:150");
    shown(&mut h, &row(150));
    h.dispatch_app_msg(Msg::Words(150, 2000));
    assert_eq!(focused(&mut h), "note:150");
    shown(&mut h, "note:150");
    h.assert_invariants("a row taller than the list");
}

#[test]
fn an_empty_line_is_a_row() {
    let mut app = Doc::new(100);
    app.lines[1].words = BLANK;
    let mut h = open(app);
    h.assert_invariants("an empty line");
    press(&mut h, "j", 2);
    h.dispatch_key_tokens("k v j j y");
    let text = |id| Line::new(id).text();
    let expected = format!("{}\n\n{}", text(1), text(3));
    assert_eq!(h.clipboard_text().as_deref(), Some(&*expected));
}

#[test]
fn a_field_that_goes_with_its_row_takes_the_rest_of_the_sentence() {
    let mut app = Doc::new(300);
    app.lines[4].note = true;
    let mut h = open(app);
    h.click_target("note:5");
    h.simulate_input("typed");
    h.dispatch_app_msg(Msg::Remove(4, 1));
    h.simulate_input("j x");
    h.dispatch_key_tokens("shift-g enter");
    let seen = h.observe();
    assert!(seen.status_msg.contains("Press Esc to go on"));
    assert_eq!(seen.focused_id, row(6));
    assert_eq!(seen.selection_counts[LIST], 0);
    assert_eq!(log(&mut h), ["note typed"]);
    h.dispatch_key_tokens("escape j");
    assert_eq!(focused(&mut h), row(7));
}

#[test]
fn a_fold_key_on_a_link_folds_its_row() {
    let mut h = doc(200);
    for keys in ["z a", "z o", "z c"] {
        h.dispatch_key_tokens("g g 2 j w");
        assert_eq!(focused(&mut h), "text:3:plan");
        h.dispatch_key_tokens(keys);
        assert_eq!(focused(&mut h), row(3), "{keys}");
    }
    assert_eq!(log(&mut h), ["open 3"; 3]);
}

#[test]
fn a_row_that_shrinks_out_of_view_keeps_the_focus() {
    let mut app = Doc::new(200);
    app.lines[40].words = 90;
    let mut h = open(app);
    h.dispatch_key_tokens("4 0 j z t");
    let height = h.target_bounds(&row(41)).h;
    assert!(height > 60., "{height}");
    wheel(&mut h, 30. - height);
    assert_eq!(focused(&mut h), row(41));
    h.dispatch_app_msg(Msg::Words(41, 0));
    assert_eq!(focused(&mut h), row(41));
    h.assert_target_visible(&row(41));
}

#[test]
fn a_search_stops_at_a_row_that_hides_the_text() {
    let mut app = Doc::new(300);
    for at in [79, 219] {
        app.lines[at].folded = "Put the Kettle on";
    }
    let mut h = open(app);
    h.dispatch_key_tokens("/");
    h.simulate_input("kettle ON ");
    assert_eq!(focused(&mut h), row(80));
    h.dispatch_key_tokens("enter");
    press(&mut h, "n", 220);
    press(&mut h, "n", 80);
    press(&mut h, "shift-n", 220);
    h.assert_target_visible(&row(220));
    let frames = h.read_app(|app| app.frames.get());
    h.advance_time(std::time::Duration::from_secs(1));
    assert!(h.read_app(|app| app.frames.get()) <= frames + 1);
    // Sable also accepts letters with gaps between them, but only in text on
    // the screen.
    h.dispatch_key_tokens("/");
    h.simulate_input("kttle");
    h.dispatch_key_tokens("enter");
    assert_eq!(focused(&mut h), row(220));
    assert!(h.observe().status_msg.contains("No match"));
}

fn folding(count: usize) -> ShellTestHarness<Doc> {
    let mut app = Doc::new(count);
    app.folds = true;
    open(app)
}

#[test]
fn a_fold_key_asks_the_app_and_enter_still_opens() {
    let mut h = folding(200);
    h.dispatch_key_tokens("2 j z a z o z c");
    assert_eq!(log(&mut h), ["Toggle 3", "Open 3", "Close 3"]);
    h.dispatch_key_tokens("enter");
    h.click_target(&row(4));
    h.click_target(&row(4));
    let opened = log(&mut h).split_off(3);
    assert!(opened.contains(&"open 3".into()), "{opened:?}");
    assert!(!opened.iter().any(|did| did.contains("Toggle")));
}

#[test]
fn a_fold_key_on_a_link_asks_for_its_row() {
    let mut h = folding(200);
    h.dispatch_key_tokens("2 j w");
    assert_eq!(focused(&mut h), "text:3:plan");
    h.dispatch_key_tokens("z a");
    assert_eq!(log(&mut h), ["Toggle 3"]);
    assert_eq!(focused(&mut h), row(3));
}

#[test]
fn a_fold_key_in_a_range_asks_for_the_row_with_the_cursor() {
    let mut h = folding(200);
    h.dispatch_key_tokens("v 3 j z a z o z c");
    assert_eq!(log(&mut h), ["Toggle 4", "Open 4", "Close 4"]);
    assert_eq!(focused(&mut h), row(4));
    assert_eq!(h.observe().visual_range, ["1", "2", "3", "4"]);
    h.dispatch_key_tokens("z j");
    assert_eq!(h.observe().visual_range.len(), 5);
}

#[test]
fn the_fold_keys_in_a_range_stay_the_same_without_an_answer() {
    let mut h = doc(200);
    h.dispatch_key_tokens("v 3 j z a z c");
    assert_eq!(focused(&mut h), row(4));
    h.dispatch_key_tokens("z o");
    assert_eq!(focused(&mut h), row(1));
    assert_eq!(h.observe().visual_range.len(), 4);
    assert!(log(&mut h).is_empty());
}

/// The range in each frame that these keys draw.
fn ranges(h: &mut ShellTestHarness<Doc>, keys: &str) -> Vec<Option<Vec<String>>> {
    h.read_app(|app| app.ranges.borrow_mut().clear());
    h.dispatch_key_tokens(keys);
    h.read_app(|app| app.ranges.borrow().clone())
}

#[test]
fn the_view_sees_an_open_range_from_its_first_frame_on() {
    let keys = |rows: std::ops::RangeInclusive<usize>| {
        Some(rows.map(|id| id.to_string()).collect::<Vec<_>>())
    };
    let mut h = doc(5_000);
    assert!(ranges(&mut h, "j").iter().all(Option::is_none));
    for (press, wanted) in [
        ("v", keys(2..=2)),
        ("j", keys(2..=3)),
        ("shift-g", keys(2..=5_000)),
        ("k", keys(2..=4_999)),
        (",", keys(2..=4_999)),
        ("escape", keys(2..=4_999)),
    ] {
        let seen = ranges(&mut h, press);
        assert!(!seen.is_empty(), "{press}");
        assert!(seen.iter().all(|range| *range == wanted), "{press}");
        assert_eq!(h.observe().selection_counts[LIST], 0);
    }
    assert!(ranges(&mut h, "escape").iter().all(Option::is_none));
}

fn without_position(count: usize) -> ShellTestHarness<Doc> {
    let mut app = Doc::new(count);
    app.hides_position = true;
    open(app)
}

fn list_height(h: &mut ShellTestHarness<Doc>) -> f32 {
    h.observe().target_bounds[&row(1)].clip.unwrap().h
}

#[test]
fn a_table_without_a_position_line_gives_its_height_to_the_rows() {
    let gained = list_height(&mut without_position(300)) - list_height(&mut doc(300));
    assert_eq!(gained, 26.);
}

#[test]
fn a_range_moves_no_row_and_is_described_in_the_bottom_bar() {
    let mut h = without_position(300);
    h.dispatch_key_tokens("x shift-g");
    let places = |h: &mut ShellTestHarness<Doc>| {
        let bounds = h.observe().target_bounds;
        let rows = bounds
            .into_iter()
            .filter(|(id, _)| id.starts_with("doc:row:"));
        rows.map(|(id, at)| (id, at.bounds.y)).collect::<Vec<_>>()
    };
    let before = places(&mut h);
    h.dispatch_key_tokens("v k k");
    assert_eq!(places(&mut h), before);
    let status = h.observe().status_msg;
    let wanted = "Range 3 · 1 marked · Enter mark · Esc cancel";
    assert!(status.starts_with(wanted), "{status}");
    h.dispatch_key_tokens(",");
    assert_eq!(h.observe().status_msg, "Range 3 · 1 marked");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(places(&mut h), before);
    assert!(!h.observe().status_msg.contains("Range"));

    let mut h = doc(300);
    h.dispatch_key_tokens("v j");
    let status = h.observe().status_msg;
    assert!(status.starts_with("Enter mark · Esc cancel"), "{status}");
}

#[test]
fn a_filter_is_described_in_the_bottom_bar() {
    let filter = |h: &mut ShellTestHarness<Doc>, query: &str| {
        h.dispatch_key_tokens(":");
        h.simulate_input(&format!("filter {query}"));
        h.dispatch_key_tokens("enter");
        let first = h.observe().status_msg;
        h.advance_time(std::time::Duration::from_secs(11));
        [first, h.observe().status_msg]
    };
    let mut h = without_position(300);
    h.dispatch_key_tokens("x");
    for status in filter(&mut h, "line 30") {
        assert!(status.contains("2 rows match"), "{status}");
        assert!(status.contains("1 mark hidden"), "{status}");
        assert!(status.contains("`line 30`"), "{status}");
    }
    for status in filter(&mut h, "nothing") {
        assert!(status.contains("No matches · :filter clear"), "{status}");
    }
    for status in filter(&mut h, "clear") {
        assert!(!status.contains("match"), "{status}");
    }

    let mut h = doc(300);
    for status in filter(&mut h, "line 30") {
        assert!(!status.contains("match"), "{status}");
    }
}
