#![cfg(feature = "testkit")]

use std::cell::RefCell;

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Line(usize);

impl ModalItem for Line {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("Line {} {}", self.0, ["even", "odd"][self.0 % 2])
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

/// Its own search found every third line.
#[derive(Default)]
struct Reader {
    lines: usize,
    finds_nothing: bool,
    asked: Vec<(bool, usize)>,
    cleared: usize,
    query: RefCell<Option<String>>,
}

#[derive(Clone)]
enum Msg {
    Next(bool, usize),
    Search,
    Cleared,
    Dialog,
    Nothing,
}

impl ModalApp for Reader {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        [("text", "Text"), ("notes", "Notes"), ("index", "Index")]
            .map(|(id, title)| ScreenSpec {
                id,
                slug: id,
                title,
                has_sidebar: false,
                default_bottom_open: false,
            })
            .into()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('d', "Open a dialog", Msg::Dialog).unwrap();
        keys
    }
    fn on_next_match(&self, screen: Self::Screen, forward: bool, count: usize) -> Option<Msg> {
        (screen != "index" && !self.finds_nothing).then_some(Msg::Next(forward, count))
    }
    fn on_clear_search(&self, _: Self::Screen) -> Option<Msg> {
        Some(Msg::Cleared)
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Next(forward, count) => {
                self.asked.push((forward, count));
                let at: usize = ctx
                    .current_row("lines")
                    .map_or(0, |row| row.parse().unwrap());
                let mut found = (1..=self.lines / 3).map(|n| n * 3);
                let next = if forward {
                    found.filter(|line| *line > at).nth(count - 1)
                } else {
                    found.rfind(|line| *line + 3 * (count - 1) < at)
                };
                if let Some(line) = next {
                    ctx.focus_control(row(line));
                    ctx.set_status(format!("Result {}", line / 3));
                }
            }
            Msg::Search => ctx.clear_search(),
            Msg::Cleared => {
                self.cleared += 1;
                ctx.clear_search();
            }
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("dialog"),
                CustomModalSpec::new("Two lines", Msg::Nothing, |ui| {
                    let lines = [("odd", "An odd line"), ("even", "An even line")];
                    El::stack(
                        lines
                            .map(|(id, name)| ui.action_button(id, name, None, Msg::Nothing))
                            .into(),
                    )
                }),
                "odd",
            ),
            Msg::Nothing => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        self.query.replace(ui.search_query().map(str::to_owned));
        let lines: Vec<_> = (1..=self.lines).map(Line).collect();
        ui.list_with(
            &TableSpec::new("lines", vec![]),
            &lines,
            TableOptions::default(),
            |line, _| El::text(line.search_haystack()),
            |_| Msg::Nothing,
        )
    }
}

fn row(line: usize) -> String {
    format!("lines:row:{line}")
}

fn open(app: Reader) -> ShellTestHarness<Reader> {
    let mut h = ShellTestHarness::with_viewport(app, 1200., 520.);
    h.click_target(&row(1));
    h
}

fn reader(lines: usize) -> ShellTestHarness<Reader> {
    open(Reader {
        lines,
        ..Reader::default()
    })
}

fn press(h: &mut ShellTestHarness<Reader>, keys: &str, line: usize) {
    h.dispatch_key_tokens(keys);
    assert_eq!(h.observe().focused_id, row(line), "{keys}");
    h.assert_target_visible(&row(line));
    h.assert_invariants(keys);
}

fn asked(h: &mut ShellTestHarness<Reader>) -> Vec<(bool, usize)> {
    h.read_app(|app| app.asked.clone())
}

#[test]
fn n_goes_to_the_next_result_of_the_app() {
    let mut h = reader(200);
    press(&mut h, "n", 3);
    assert_eq!(h.observe().status_msg, "Result 1");
    press(&mut h, "n", 6);
    press(&mut h, "shift-n", 3);
    assert_eq!(asked(&mut h), [(true, 1), (true, 1), (false, 1)]);
}

#[test]
fn a_count_before_n_goes_to_the_app_in_one_message() {
    let mut h = reader(200);
    press(&mut h, "4 0 n", 120);
    press(&mut h, "2 shift-n", 114);
    assert_eq!(asked(&mut h), [(true, 40), (false, 2)]);
}

#[test]
fn a_typed_search_answers_n_until_it_is_cleared() {
    let mut h = reader(200);
    press(&mut h, "/ e v e n enter", 2);
    press(&mut h, "n", 4);
    press(&mut h, "shift-n", 2);
    h.dispatch_key_tokens("escape / enter");
    press(&mut h, "n", 4);
    assert!(asked(&mut h).is_empty());
    h.dispatch_key_tokens("space s c");
    press(&mut h, "n", 6);
    assert_eq!(asked(&mut h), [(true, 1)]);
}

#[test]
fn a_search_in_the_app_takes_n_back_from_a_typed_one() {
    let mut h = reader(200);
    press(&mut h, "/ e v e n enter n", 4);
    assert_eq!(
        h.read_app(|app| app.query.borrow().clone()).unwrap(),
        "even"
    );
    h.dispatch_key_tokens("x");
    press(&mut h, "n shift-n", 4);
    assert!(h.observe().status_msg.starts_with("/even"));
    h.dispatch_app_msg(Msg::Search);
    assert_eq!(h.read_app(|app| app.query.borrow().clone()), None);
    assert_eq!(h.observe().status_msg.find("/even"), None);
    assert_eq!(h.observe().selection_counts["lines"], 1);
    assert_eq!(h.read_app(|app| app.cleared), 0);
    press(&mut h, "n", 6);
    assert_eq!(asked(&mut h), [(true, 1)]);
    // A later one that is typed wins again.
    press(&mut h, "/ e v e n enter n", 8);
    h.dispatch_key_tokens("space s c");
    assert_eq!(h.read_app(|app| app.cleared), 0);
    assert_eq!(h.observe().status_msg, "Cleared /even");
    press(&mut h, "n", 9);
    h.dispatch_key_tokens("space s c");
    assert_eq!(h.read_app(|app| app.cleared), 1);
}

#[test]
fn without_results_of_the_app_one_clear_search_clears_it_all() {
    let mut h = open(Reader {
        lines: 200,
        finds_nothing: true,
        ..Reader::default()
    });
    press(&mut h, "/ e v e n enter", 2);
    h.dispatch_key_tokens("space s c");
    assert_eq!(h.read_app(|app| app.cleared), 1);
}

#[test]
fn a_search_typed_on_another_screen_leaves_n_to_the_app() {
    let mut h = reader(200);
    press(&mut h, "/ e v e n enter", 2);
    h.dispatch_key_tokens("space 2");
    h.click_target(&row(1));
    press(&mut h, "n", 3);
    h.dispatch_key_tokens("space 1");
    press(&mut h, "n", 4);
    assert_eq!(asked(&mut h), [(true, 1)]);
    // The app has no results here, so the typed query goes on.
    h.dispatch_key_tokens("space 3");
    h.click_target(&row(1));
    press(&mut h, "n", 2);
}

#[test]
fn n_without_a_search_or_a_result_does_nothing() {
    let mut h = open(Reader {
        lines: 200,
        finds_nothing: true,
        ..Reader::default()
    });
    let before = h.observe().status_msg;
    assert!(!before.contains("n/N"), "{before}");
    press(&mut h, "n", 1);
    press(&mut h, "3 shift-n", 1);
    assert_eq!(h.observe().status_msg, before);
}

#[test]
fn n_keeps_an_open_range() {
    let mut h = reader(200);
    h.dispatch_key_tokens("v j");
    press(&mut h, "n", 2);
    assert_eq!(h.observe().visual_range, ["1", "2"]);
    assert_eq!(h.observe().mode_kind, "UiVisual");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn n_in_a_dialog_stays_in_the_dialog() {
    let mut h = reader(200);
    h.dispatch_key_tokens(", d");
    let before = h.observe();
    assert_eq!(before.focused_id, "odd");
    assert!(!before.status_msg.contains("n/N"), "{}", before.status_msg);
    h.dispatch_key_tokens("n shift-n 3 n");
    assert_eq!(h.observe().focused_id, "odd");
    h.dispatch_key_tokens("/ l i n e enter n");
    assert_eq!(h.observe().focused_id, "even");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn a_search_typed_in_a_dialog_leaves_n_on_the_page_to_the_app() {
    for finds_nothing in [false, true] {
        let mut h = open(Reader {
            lines: 200,
            finds_nothing,
            ..Reader::default()
        });
        h.dispatch_key_tokens(", d / e v e n enter escape");
        assert!(h.observe().overlay_stack.is_empty());
        assert_eq!(h.observe().focused_id, row(1));
        press(&mut h, "n", if finds_nothing { 2 } else { 3 });
    }
}

#[test]
fn a_held_n_walks_through_the_results_of_a_long_document() {
    let mut h = reader(5000);
    press(&mut h, "n", 3);
    for at in 2..=60 {
        h.repeat_key("n");
        assert_eq!(h.observe().focused_id, row(at * 3));
        h.assert_target_visible(&row(at * 3));
    }
    h.dispatch_keys_in_one_frame("n n n");
    assert_eq!(h.observe().focused_id, row(63 * 3));
    h.assert_target_visible(&row(63 * 3));
    h.assert_invariants("after a held n");
}

#[test]
fn the_bottom_bar_names_n_only_where_the_app_answers() {
    let mut h = reader(200);
    let mut names_n = |keys: &str| {
        h.dispatch_key_tokens(keys);
        h.observe().status_msg.contains("n/N next result")
    };
    assert!(names_n("j"));
    assert!(!names_n("/ e v e n enter escape"));
    assert!(names_n("space s c escape"));
}
