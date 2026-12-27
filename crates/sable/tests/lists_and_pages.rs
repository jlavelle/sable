#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Job(usize, &'static str);
impl ModalItem for Job {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
    fn search_haystack(&self) -> String {
        format!("Job {}", self.0)
    }
}

const JOBS: [Job; 7] = [
    Job(1, "Waiting"),
    Job(2, "Running"),
    Job(3, "Waiting"),
    Job(4, "Done"),
    Job(5, "Running"),
    Job(6, "Done"),
    Job(7, "Done"),
];

#[derive(Default)]
struct Board {
    is_list: bool,
    counts_odd: bool,
    page: Option<usize>,
    has_dialog: bool,
    note: String,
    early: Vec<Job>,
    group: Option<&'static str>,
    has_field: bool,
}

#[derive(Clone)]
enum Msg {
    Arrive(Job),
    Show(Option<&'static str>),
    Leave,
    Open(usize),
    Back,
    Ask,
    Close,
    Write(String),
}

impl ModalApp for Board {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "board",
            slug: "board",
            title: "Board",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }

    fn on_back(&self, _: Self::Screen) -> Option<Msg> {
        self.page.is_some().then_some(Msg::Back)
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Open(n) => {
                self.page = Some(n);
                ctx.focus_control("ask");
            }
            Msg::Back => {
                if let Some(n) = self.page.take() {
                    ctx.focus_control(format!("jobs:row:{n}"));
                }
            }
            Msg::Ask => {
                self.has_dialog = true;
                ctx.open_confirmation(
                    OverlayId::new("stop"),
                    ConfirmSpec::new("Stop?", "", "Stop", Msg::Close, Msg::Close),
                );
            }
            Msg::Close => self.has_dialog = false,
            Msg::Arrive(job) => self.early.push(job),
            Msg::Show(group) => {
                self.group = group;
                ctx.scroll_to_top("jobs");
            }
            Msg::Leave => drop(self.early.pop()),
            Msg::Write(text) => self.note = text,
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if let Some(n) = self.page {
            return El::stack(vec![
                El::text(format!("Page of job {n}")),
                ui.action_button("ask", "Stop", None, Msg::Ask),
                ui.vim_field("note", "Note", &self.note, false, Msg::Write),
            ]);
        }
        let name = TableColumn::new("name", "Name", Job::search_haystack)
            .sortable(|a: &Job, b: &Job| a.0.cmp(&b.0));
        let mut spec = TableSpec::new("jobs", vec![name]).grouped_by(|job| job.1.into());
        if self.counts_odd {
            spec = spec.counted_by(|job| job.0 % 2 == 1);
        }
        let options = TableOptions {
            list: self.is_list,
            ..TableOptions::default()
        };
        let mut jobs = [&self.early[..], &JOBS].concat();
        jobs.retain(|job| self.group.is_none_or(|group| job.1 == group));
        let table = ui.table_with_options(&spec, &jobs, options, |job| Msg::Open(job.0));
        let mut parts = vec![El::group_heading("Snoozed", 0), table];
        if self.has_field {
            parts.push(ui.vim_field("note", "Note", &self.note, false, Msg::Write));
        }
        El::fill_stack(parts)
    }
}

fn board(app: Board, height: f32) -> ShellTestHarness<Board> {
    let mut h = ShellTestHarness::with_viewport(app, 744., height);
    h.click_target("jobs:row:1");
    h
}

fn command(h: &mut ShellTestHarness<Board>, line: &str) {
    h.dispatch_key_tokens(":");
    h.simulate_input(line);
    h.dispatch_key_tokens("enter");
}

fn order(h: &mut ShellTestHarness<Board>) -> Vec<String> {
    let text = h.screen_text();
    let line = |line: &&str| {
        ["Job ", "Waiting", "Running", "Done"]
            .iter()
            .any(|start| line.starts_with(start))
    };
    text.lines().filter(line).map(str::to_owned).collect()
}

#[test]
fn rows_stand_under_the_heading_of_their_group() {
    for is_list in [false, true] {
        let app = Board {
            is_list,
            ..Board::default()
        };
        check_groups(board(app, 700.));
    }
}

fn check_groups(mut h: ShellTestHarness<Board>) {
    let grouped = [
        "Waiting 2",
        "Job 1",
        "Job 3",
        "Running 2",
        "Job 2",
        "Job 5",
        "Done 3",
        "Job 4",
        "Job 6",
        "Job 7",
    ];
    assert_eq!(order(&mut h), grouped);

    command(&mut h, "sort name");
    command(&mut h, "sort name");
    let sorted = [
        "Waiting 2",
        "Job 3",
        "Job 1",
        "Running 2",
        "Job 5",
        "Job 2",
        "Done 3",
        "Job 7",
        "Job 6",
        "Job 4",
    ];
    assert_eq!(order(&mut h), sorted);

    command(&mut h, "sort none");
    command(&mut h, "filter job 5");
    assert_eq!(order(&mut h), ["Running 1", "Job 5"]);
}

#[test]
fn a_heading_counts_only_the_rows_that_the_app_chooses() {
    let app = Board {
        counts_odd: true,
        ..Board::default()
    };
    let mut h = board(app, 700.);
    let headings: Vec<_> = order(&mut h)
        .into_iter()
        .filter(|line| !line.starts_with("Job"))
        .collect();
    assert_eq!(headings, ["Waiting 2", "Running 1", "Done 1"]);
    assert!(h.screen_text().contains("Snoozed 0"));

    command(&mut h, "filter job 4");
    assert_eq!(order(&mut h), ["Done 0", "Job 4"]);
}

#[test]
fn a_group_without_a_name_has_no_heading() {
    let has_a_lone_count = |h: &mut ShellTestHarness<Board>| {
        let text = h.screen_text();
        text.lines().any(|line| line.trim() == "1")
    };
    let app = Board {
        early: vec![Job(8, "")],
        ..Board::default()
    };
    let mut h = board(app, 700.);
    assert!(!has_a_lone_count(&mut h));
    assert_eq!(order(&mut h)[..3], ["Job 8", "Waiting 2", "Job 1"]);
    h.dispatch_key_tokens("k");
    assert_eq!(h.observe().focused_id, "jobs:row:8");
}

#[test]
fn moving_through_groups_visits_each_row_once_and_keeps_it_in_view() {
    for is_list in [false, true] {
        let app = Board {
            is_list,
            ..Board::default()
        };
        let mut h = board(app, 260.);
        let first = h.target_bounds("jobs:row:1").y;
        for n in [3, 2, 5, 4, 6, 7] {
            h.dispatch_key_tokens("j");
            let row = format!("jobs:row:{n}");
            assert_eq!(h.observe().focused_id, row);
            h.assert_target_visible(&row);
            h.assert_invariants(&row);
        }
        for back in ["g g", "shift-g k k k k k k"] {
            h.dispatch_key_tokens(back);
            assert_eq!(h.observe().focused_id, "jobs:row:1");
            assert_eq!(h.target_bounds("jobs:row:1").y, first, "{back}");
        }
        h.dispatch_key_tokens("v j j enter");
        assert_eq!(h.observe().selection_counts["jobs"], 3);
    }
}

/// The first row that reaches below the column titles, and where it is.
fn top_row(h: &mut ShellTestHarness<Board>) -> (usize, f32) {
    let bounds = h.observe().target_bounds;
    let titles = bounds["jobs:col:name"].bounds;
    let top = titles.y + titles.h + 6.;
    (1..=7)
        .filter_map(|n| Some((n, bounds.get(&format!("jobs:row:{n}"))?.bounds)))
        .filter(|(_, row)| row.y + row.h > top)
        .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y))
        .map(|(n, row)| (n, row.y))
        .unwrap()
}

#[test]
fn the_top_row_stays_when_a_group_gets_or_loses_its_first_row() {
    let mut tops = Vec::new();
    for wheel in [-9., -18., -27., -36., -45., -63., -72., -81., -108., -117.] {
        let mut h = board(Board::default(), 320.);
        let list = h.target_bounds("jobs:row:1");
        h.scroll_at(list.x + 40., list.y + 5., 0., wheel);
        let before = top_row(&mut h);
        tops.push(before.0);
        for (n, group) in [(8, "Waiting"), (9, "Running"), (10, "Done")] {
            h.dispatch_app_msg(Msg::Arrive(Job(n, group)));
            assert_eq!(top_row(&mut h), before, "{group} arrives at {wheel}");
        }
        for group in ["Done", "Running", "Waiting"] {
            h.dispatch_app_msg(Msg::Leave);
            assert_eq!(top_row(&mut h), before, "{group} leaves at {wheel}");
        }
    }
    assert!(tops.contains(&1) && tops.contains(&2), "{tops:?}");
}

#[test]
fn a_list_narrowed_by_the_app_shows_its_first_rows() {
    let app = Board {
        has_field: true,
        ..Board::default()
    };
    let mut h = board(app, 300.);
    let list = h.target_bounds("jobs:row:1");
    for n in 8..30 {
        h.dispatch_app_msg(Msg::Arrive(Job(n, "Waiting")));
    }
    h.click_target("note");
    h.scroll_at(list.x + 40., list.y + 5., 0., -9000.);
    h.dispatch_app_msg(Msg::Show(Some("Waiting")));
    h.run_frame();
    assert_eq!(h.target_bounds("jobs:row:8").y, list.y);
}

#[test]
fn scrolling_a_table_to_its_top_takes_the_focus_along() {
    let mut h = board(Board::default(), 260.);
    h.dispatch_key_tokens("shift-g");
    assert_eq!(h.observe().focused_id, "jobs:row:7");
    h.dispatch_app_msg(Msg::Show(None));
    h.run_frame();
    assert_eq!(h.observe().focused_id, "jobs:row:1");
    h.assert_target_visible("jobs:row:1");
}

#[test]
fn a_list_has_no_column_titles() {
    let mut h = board(Board::default(), 700.);
    let table = h.target_bounds("jobs:row:1").y;
    assert!(h.has_target("jobs:col:name"));

    let app = Board {
        is_list: true,
        ..Board::default()
    };
    let mut h = board(app, 700.);
    assert!(h.target_bounds("jobs:row:1").y < table);
    assert!(!h.has_target("jobs:col:name"));
}

#[test]
fn escape_leaves_a_page_only_when_nothing_else_is_open() {
    let mut h = board(Board::default(), 500.);
    assert!(!h.observe().status_msg.contains("Esc"));
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "jobs:row:1");

    h.dispatch_key_tokens("j enter");
    let page = |h: &mut ShellTestHarness<Board>| h.read_app(|app| app.page);
    assert_eq!(page(&mut h), Some(3));
    assert!(h.observe().status_msg.contains("Esc back"));

    h.dispatch_key_tokens("enter");
    assert!(!h.observe().status_msg.contains("Esc back"));
    h.dispatch_key_tokens("escape");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(page(&mut h), Some(3));

    for keys in ["4 escape", "space escape", ", escape", "f escape"] {
        h.dispatch_key_tokens(keys);
        assert_eq!(page(&mut h), Some(3), "{keys}");
    }

    h.click_target("note");
    h.simulate_input("wait");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(page(&mut h), Some(3));

    h.dispatch_key_tokens("escape");
    assert_eq!(page(&mut h), None);
    assert_eq!(h.observe().focused_id, "jobs:row:3");
    assert_eq!(h.read_app(|app| app.note.clone()), "wait");
}

#[derive(Default)]
struct Letter {
    lines: usize,
    search: String,
    hint: Option<&'static str>,
}

#[derive(Clone)]
enum LetterMsg {
    Lines(usize),
    Search(String),
    Hint(Option<&'static str>),
}

impl ModalApp for Letter {
    type Screen = &'static str;
    type Msg = LetterMsg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "letter",
            slug: "letter",
            title: "Letter",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<LetterMsg> {
        LocalKeymap::new()
    }

    fn update(&mut self, msg: LetterMsg, _: &mut ShellCtx<Self::Screen, LetterMsg>) {
        match msg {
            LetterMsg::Lines(lines) => self.lines = lines,
            LetterMsg::Search(text) => self.search = text,
            LetterMsg::Hint(hint) => self.hint = hint,
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<LetterMsg>) -> El {
        let text = ui.fitted_scroll_area("text", |_| {
            El::stack(
                (1..=self.lines)
                    .map(|n| El::text(format!("Line {n}")))
                    .collect(),
            )
        });
        let mut search = ui.vim_editor("search", &self.search);
        if let Some(hint) = self.hint {
            search = search.placeholder(hint);
        }
        El::fill_stack(vec![
            search.single_line(ui, "Filter the letters", LetterMsg::Search),
            text,
            ui.action_button("sign", "Sign", None, LetterMsg::Lines(1)),
        ])
    }
}

#[test]
fn buttons_stand_right_below_a_short_text_and_stay_below_a_long_one() {
    let mut h = letter("Filter");
    let mut place = |lines| {
        h.dispatch_app_msg(LetterMsg::Lines(lines));
        h.run_frame();
        h.assert_invariants(&format!("{lines} lines"));
        h.assert_target_visible("sign")
    };
    let (one, three) = (place(1), place(3));
    assert!(three.y > one.y + 30. && three.y < 200., "{one:?} {three:?}");
    let (many, more) = (place(60), place(90));
    assert_eq!(many, more);
    assert_eq!(many.h, one.h);

    h.click_target("scroll:text");
    h.dispatch_key_tokens("shift-g");
    assert!(h.screen_text().contains("Line 90"));
    h.dispatch_app_msg(LetterMsg::Lines(1));
    h.run_frame();
    assert_eq!(h.assert_target_visible("sign"), one);
    assert!(h.screen_text().contains("Line 1"));
}

#[test]
fn a_placeholder_shows_only_in_an_empty_idle_field() {
    let mut h = letter("Filter");
    assert_eq!(h.placeholder("search").as_deref(), Some("Filter"));
    h.click_target("search");
    assert_eq!(h.placeholder("search"), None);
    h.dispatch_key_tokens("escape escape");
    assert_eq!(h.placeholder("search").as_deref(), Some("Filter"));
    h.click_target("search");
    h.simulate_input("ab");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(h.placeholder("search"), None);
}

fn letter(hint: &'static str) -> ShellTestHarness<Letter> {
    let app = Letter {
        hint: Some(hint),
        ..Letter::default()
    };
    ShellTestHarness::with_viewport(app, 600., 400.)
}

#[test]
fn a_click_on_a_placeholder_starts_an_empty_field() {
    for keys in ["backspace", "ctrl-u", "ctrl-w", "delete"] {
        let mut h = letter("Filter the letters");
        let field = h.target_bounds("search");
        h.click_at(field.x + 60., field.center().1);
        h.dispatch_key_tokens(keys);
        h.simulate_input("ab");
        h.dispatch_key_tokens("backspace escape escape");
        assert_eq!(h.read_app(|app| app.search.clone()), "a", "{keys}");
    }
}

#[test]
fn a_placeholder_follows_the_app() {
    let mut h = letter("Filter\nthe letters");
    assert_eq!(
        h.placeholder("search").as_deref(),
        Some("Filter the letters")
    );
    h.dispatch_app_msg(LetterMsg::Hint(Some("Search")));
    h.run_frame();
    assert_eq!(h.placeholder("search").as_deref(), Some("Search"));
    h.dispatch_app_msg(LetterMsg::Hint(None));
    h.run_frame();
    assert_eq!(h.placeholder("search"), None);
}
