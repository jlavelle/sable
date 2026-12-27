//! Links, buttons and fields in the rows of a list too long to draw whole.
#![cfg(feature = "testkit")]

use std::{cell::Cell, rc::Rc};

use SableElement as El;
use proptest::prelude::*;
use sable::{
    prelude::*,
    testkit::{ShellTestHarness, draw_all_rows},
};

#[derive(Clone)]
struct Row {
    id: usize,
    words: usize,
    height: f32,
    has_link: bool,
    has_field: bool,
    problem: Option<&'static str>,
    is_required: bool,
}

impl ModalItem for Row {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.id
    }
    fn search_haystack(&self) -> String {
        format!("Row {}.{}", self.id, " word".repeat(self.words))
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

fn rows(ids: impl IntoIterator<Item = usize>) -> Vec<Row> {
    let row = |id| Row {
        id,
        words: 0,
        height: 0.,
        has_link: true,
        has_field: false,
        problem: None,
        is_required: false,
    };
    ids.into_iter().map(row).collect()
}

type Ctx = ShellCtx<&'static str, Msg>;

type Change = dyn Fn(&mut App, &mut Ctx);

#[derive(Clone)]
enum Msg {
    Do(Rc<Change>),
    Log(String),
    Note(usize, String),
    Nothing,
}

fn act(change: impl Fn(&mut App, &mut Ctx) + 'static) -> Msg {
    Msg::Do(Rc::new(change))
}

fn focus(id: impl Into<String>) -> Msg {
    let id = id.into();
    act(move |_, ctx| ctx.focus_control(id.clone()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Kind {
    Table,
    #[default]
    List,
    Live,
}

#[derive(Default)]
struct App {
    kind: Kind,
    rows: Vec<Row>,
    notes: std::collections::HashMap<usize, String>,
    log: Vec<String>,
    /// What the ID of a link starts with.
    link: &'static str,
    /// A field below the list.
    has_reply: bool,
    follows: Cell<Option<bool>>,
    /// What the command in the palette does, and the button if there is one.
    asks: Option<Rc<Change>>,
    has_button: bool,
    frames: Cell<usize>,
}

impl App {
    fn row(&self, row: &Row, ui: &mut UiFrame<'_, Msg>) -> El {
        let id = row.id;
        let link = format!("{}link:{id}", self.link);
        let link = ui.action_button(link, "Link", None, Msg::Log(format!("link {id}")));
        let text = El::text(row.search_haystack());
        let mut parts = vec![El::min_height(row.height, text)];
        parts.extend(row.has_link.then_some(link));
        if row.has_field {
            let note = self.notes.get(&id).map_or("", String::as_str);
            let commit = move |text| Msg::Note(id, text);
            let mut field = ui.vim_editor(format!("note:{id}"), note).error(row.problem);
            if row.is_required {
                field = field.required();
            }
            parts.push(field.multiline(ui, "Note", commit));
            if !note.is_empty() {
                parts.push(El::text(format!("Saved {note}")));
            }
        }
        El::stack(parts)
    }
}

impl ModalApp for App {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        ["list", "other"]
            .map(|id| ScreenSpec {
                id,
                slug: id,
                title: id,
                has_sidebar: false,
                default_bottom_open: false,
            })
            .into()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        let selected = act(|app, ctx| {
            let keys = ctx.selected_keys("doc").to_vec();
            app.log
                .push(format!("{keys:?} {:?}", ctx.current_row("doc")));
        });
        keys.bind('c', "Comment", selected).unwrap();
        if let Some(ask) = &self.asks {
            keys.bind('g', "Go there", Msg::Do(ask.clone())).unwrap();
        }
        keys
    }
    fn on_delete_selected(&self, _: &'static str, keys: &[String]) -> Option<Msg> {
        Some(Msg::Log(format!("delete {}", keys.join(" "))))
    }
    fn update(&mut self, msg: Msg, ctx: &mut Ctx) {
        match msg {
            Msg::Do(change) => change(self, ctx),
            Msg::Log(line) => self.log.push(line),
            Msg::Note(id, text) => {
                self.log.push(format!("note {id} {text}"));
                self.notes.insert(id, text);
            }
            Msg::Nothing => {}
        }
    }
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        self.frames.set(self.frames.get() + 1);
        if screen == "other" {
            return ui.action_button("elsewhere", "Elsewhere", None, Msg::Nothing);
        }
        let top = ui.action_button("top", "Top", None, Msg::Log("top".into()));
        let open = |row: &Row| Msg::Log(format!("open {}", row.id));
        let options = TableOptions::default();
        let list = if self.kind == Kind::Table {
            let column = TableColumn::new("text", "Text", Row::search_haystack);
            let spec = TableSpec::new("doc", vec![column]);
            ui.table_with_options(&spec, &self.rows, options, open)
        } else {
            let spec = TableSpec::new("doc", vec![]);
            let row = |row: &Row, ui: &mut UiFrame<'_, Msg>| self.row(row, ui);
            if self.kind == Kind::Live {
                let log = ui.live_list_with(&spec, &self.rows, options, row, open);
                self.follows.set(Some(log.following));
                log.body
            } else {
                ui.list_with(&spec, &self.rows, options, row, open)
            }
        };
        let mut parts = vec![top, list];
        if let Some(ask) = self.asks.as_ref().filter(|_| self.has_button) {
            parts.push(ui.action_button("go", "Go", None, Msg::Do(ask.clone())));
        }
        if !self.rows.is_empty() {
            parts.push(ui.action_button("chat:3", "Chat", None, Msg::Nothing));
        }
        if self.has_reply {
            let save = |text| Msg::Log(format!("reply {text}"));
            parts.push(ui.vim_editor("reply:3", "").single_line(ui, "Reply", save));
        }
        El::fill_stack(parts)
    }
}

type Harness = ShellTestHarness<App>;

fn open(kind: Kind, rows: Vec<Row>) -> Harness {
    let app = App {
        kind,
        rows,
        ..App::default()
    };
    ShellTestHarness::with_viewport(app, 700., 520.)
}

fn with_field(at: usize, count: usize) -> Harness {
    let mut rows = rows(1..=count);
    rows[at - 1].has_field = true;
    open(Kind::List, rows)
}

fn focused(h: &mut Harness) -> String {
    h.observe().focused_id
}

fn log(h: &mut Harness) -> Vec<String> {
    h.read_app(|app| app.log.clone())
}

fn dialog() -> Msg {
    act(|_, ctx| {
        let spec = CustomModalSpec::new("Sure?", Msg::Nothing, |ui| ui.dismiss_button("ok", "OK"));
        ctx.open_modal(OverlayId::new("sure"), spec, "ok");
    })
}

#[test]
fn a_count_past_the_last_row_stays_in_the_list() {
    for kind in [Kind::Table, Kind::List, Kind::Live] {
        for keys in ["1 0 j", "2 0 j", "9 9 9 j", "ctrl-d ctrl-d"] {
            let mut h = open(kind, rows(0..90));
            h.dispatch_app_msg(focus("doc:row:80"));
            h.dispatch_key_tokens(keys);
            assert_eq!(focused(&mut h), "doc:row:89", "{kind:?} {keys}");
            h.dispatch_key_tokens("enter");
            assert_eq!(log(&mut h), ["open 89"]);
        }
        let mut h = open(kind, rows(0..90));
        h.dispatch_app_msg(focus("doc:row:40"));
        h.dispatch_keys_in_one_frame("shift-g j");
        assert_eq!(focused(&mut h), "doc:row:89", "{kind:?}");
        let mut h = open(kind, rows(0..90));
        h.dispatch_app_msg(focus("doc:row:40"));
        h.dispatch_key_tokens("9 9 k");
        assert_eq!(focused(&mut h), "doc:row:0", "{kind:?}");
    }
}

#[test]
fn a_step_below_the_last_row_still_leaves_the_list() {
    let mut h = open(Kind::List, rows(0..90));
    h.dispatch_app_msg(focus("doc:row:88"));
    h.dispatch_key_tokens("j j");
    assert_eq!(focused(&mut h), "chat:3");
}

#[test]
fn the_focus_comes_back_to_a_link_in_a_row() {
    for kind in [Kind::List, Kind::Live] {
        for (id, count) in [("link:250", 300), ("link:50", 60), ("doc:row:250", 300)] {
            for adds in [false, true] {
                for way in ["screen", "dialog"] {
                    let mut h = open(kind, rows(1..=count));
                    h.dispatch_app_msg(focus(id));
                    assert_eq!(focused(&mut h), id);
                    h.dispatch_app_msg(match way {
                        "screen" => act(|_, ctx| ctx.switch_screen("other")),
                        _ => dialog(),
                    });
                    if adds {
                        let more = act(|app, _| drop(app.rows.splice(0..0, rows(1000..1100))));
                        h.dispatch_app_msg(more);
                    }
                    match way {
                        "screen" => h.dispatch_app_msg(act(|_, ctx| ctx.switch_screen("list"))),
                        _ => h.dispatch_key_tokens("escape"),
                    }
                    let case = format!("{kind:?} {id} {way} {adds}");
                    assert_eq!(focused(&mut h), id, "{case}");
                    h.assert_target_visible(id);
                    h.assert_invariants(&case);
                }
            }
        }
    }
}

#[test]
fn the_app_reaches_a_control_in_any_row_of_a_live_list() {
    for from in ["the end", "g g", "chat:3"] {
        for count in [60, 90, 300] {
            for types in [false, true] {
                let mut rows = rows(1..=count);
                rows[19].has_field = true;
                let mut h = open(Kind::Live, rows);
                match from {
                    "the end" => h.click_target(&format!("doc:row:{count}")),
                    "g g" => {
                        h.click_target(&format!("doc:row:{count}"));
                        h.dispatch_key_tokens(from);
                    }
                    id => h.click_target(id),
                }
                let id = if types { "note:20" } else { "link:20" };
                h.dispatch_app_msg(act(move |_, ctx| {
                    if types {
                        ctx.type_in_field(id);
                    } else {
                        ctx.focus_control(id);
                    }
                }));
                let case = format!("{id} of {count} from {from}");
                assert_eq!(focused(&mut h), id, "{case}");
                h.assert_target_visible(id);
                if types {
                    h.simulate_input("hello");
                    h.dispatch_key_tokens("escape escape");
                    assert_eq!(log(&mut h), ["note 20 hello"], "{case}");
                }
                assert_eq!(h.read_app(|app| app.follows.get()), Some(false), "{case}");
            }
        }
    }
}

#[test]
fn a_live_list_starts_at_its_end_beside_a_control_named_like_a_row() {
    let mut h = open(Kind::Live, vec![]);
    h.dispatch_app_msg(act(|app, ctx| {
        app.rows = rows(1..=100);
        ctx.focus_control("chat:3");
    }));
    assert_eq!(focused(&mut h), "chat:3");
    assert_eq!(h.read_app(|app| app.follows.get()), Some(true));
    let status = &h.observe().table_scroll_status["doc"];
    assert_eq!(status.remaining_below, 0, "{status:?}");
}

#[test]
fn a_live_list_opens_at_the_control_that_the_app_asks_for() {
    let mut h = open(Kind::Live, vec![]);
    h.dispatch_app_msg(act(|app, ctx| {
        app.rows = rows(1..=100);
        ctx.focus_control("link:30");
    }));
    assert_eq!(focused(&mut h), "link:30");
    h.assert_target_visible("link:30");
    assert_eq!(h.read_app(|app| app.follows.get()), Some(false));
}

#[test]
fn a_search_from_a_control_in_a_row_leads_back_to_it() {
    for id in ["link:250", "note:250", "doc:row:250"] {
        for (query, end) in [
            ("Row 5.", "escape"),
            ("Row 9", "escape"),
            ("nowhere", "escape"),
            ("nowhere", "enter"),
            ("Row 9999.", "enter"),
        ] {
            let mut h = with_field(250, 300);
            h.dispatch_app_msg(focus(id));
            let before = h.assert_target_visible(id).y;
            h.dispatch_key_tokens("/");
            h.simulate_input(query);
            h.dispatch_key_tokens(end);
            let case = format!("/{query} from {id}, {end}");
            assert_eq!(focused(&mut h), id, "{case}");
            h.assert_target_visible(id);
            if query == "nowhere" {
                let after = h.assert_target_visible(id).y;
                assert!((after - before).abs() < 1., "{case}: {before} to {after}");
            }
        }
    }
}

#[test]
fn undo_reaches_a_field_whose_row_is_not_drawn() {
    for count in [40, 400] {
        let mut h = with_field(3, count);
        h.click_target("note:3");
        h.simulate_input("abc");
        h.dispatch_key_tokens("escape escape shift-g u");
        assert_eq!(log(&mut h), ["note 3 abc", "note 3 "], "{count}");
        assert_eq!(focused(&mut h), "note:3");
        h.assert_target_visible("note:3");
        h.dispatch_key_tokens("shift-g ctrl-r");
        assert_eq!(log(&mut h).last().unwrap(), "note 3 abc", "{count}");
        assert_eq!(focused(&mut h), "note:3");
    }
}

#[test]
fn an_undo_step_outlives_the_absence_of_its_row() {
    let mut h = with_field(3, 400);
    h.click_target("note:3");
    h.simulate_input("abc");
    h.dispatch_key_tokens("escape escape shift-g");
    h.dispatch_app_msg(act(|app, _| app.rows[2].has_field = false));
    h.dispatch_key_tokens("u");
    let gone = "The changed field is no longer here · Left as it is";
    assert_eq!(h.observe().status_msg, gone);
    assert_eq!(focused(&mut h), "doc:row:400");
    assert_eq!(log(&mut h), ["note 3 abc"]);
}

#[test]
fn typing_goes_on_in_a_field_whose_row_is_not_drawn() {
    for count in [40, 400] {
        let mut h = with_field(3, count);
        h.click_target("note:3");
        h.simulate_input("abc");
        h.dispatch_key_tokens("escape escape shift-g g i");
        assert_eq!(focused(&mut h), "note:3", "{count}");
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.simulate_input("d");
        h.dispatch_key_tokens("escape escape");
        assert_eq!(log(&mut h).last().unwrap(), "note 3 abcd");
        h.assert_target_visible("note:3");
    }
}

#[test]
fn typing_goes_on_elsewhere_when_the_last_field_is_gone() {
    let mut h = with_field(3, 400);
    h.click_target("note:3");
    h.simulate_input("abc");
    h.dispatch_key_tokens("escape escape shift-g");
    h.dispatch_app_msg(act(|app, _| {
        app.rows[2].has_field = false;
        app.rows[398].has_field = true;
    }));
    h.dispatch_key_tokens("g i");
    assert_eq!(focused(&mut h), "note:399");
    assert_eq!(h.observe().mode_badge, "INSERT");
}

#[test]
fn the_keys_for_errors_and_required_fields_reach_every_row() {
    for count in [60, 400] {
        for (keys, back) in [("] e", "[ e"), ("] r", "[ r")] {
            let mut rows = rows(1..=count);
            for at in [2, count / 2, count - 3] {
                rows[at].has_field = true;
                rows[at].problem = keys.ends_with('e').then_some("Too long");
                rows[at].is_required = keys.ends_with('r');
            }
            let mut h = open(Kind::List, rows);
            h.click_target("doc:row:1");
            let fields = [3, count / 2 + 1, count - 2, 3].map(|id| format!("note:{id}"));
            for field in &fields {
                h.dispatch_key_tokens(keys);
                assert_eq!(&focused(&mut h), field, "{keys} of {count}");
                h.assert_target_visible(field);
            }
            h.dispatch_key_tokens(back);
            assert_eq!(focused(&mut h), fields[2], "{back} of {count}");
            h.assert_target_visible(&fields[2]);
        }
    }
}

#[test]
fn a_count_stops_at_an_end_of_the_list_that_is_in_view() {
    for kind in [Kind::Table, Kind::List, Kind::Live] {
        let short = |from: &str, keys: &str| {
            let mut h = open(kind, rows(0..3));
            h.dispatch_app_msg(focus(from));
            h.dispatch_key_tokens(keys);
            (focused(&mut h), h)
        };
        for keys in ["1 0 k", "2 k", "ctrl-u"] {
            let (at, mut h) = short("doc:row:1", keys);
            assert_eq!(at, "doc:row:0", "{kind:?} {keys}");
            h.dispatch_key_tokens("enter");
            assert_eq!(log(&mut h), ["open 0"]);
        }
        for keys in ["1 0 j", "2 j", "ctrl-d"] {
            assert_eq!(short("doc:row:1", keys).0, "doc:row:2", "{kind:?} {keys}");
        }
        assert_eq!(short("top", "9 j").0, "doc:row:2", "{kind:?}");
        assert_eq!(short("doc:row:0", "k").0, "top", "{kind:?}");
        assert_eq!(short("doc:row:2", "j").0, "chat:3", "{kind:?}");
        if kind != Kind::Table {
            assert_eq!(short("link:1", "4 k").0, "doc:row:0", "{kind:?}");
            assert_eq!(short("link:1", "4 j").0, "doc:row:2", "{kind:?}");
        }
    }
}

#[test]
fn only_a_single_step_leaves_the_list() {
    for kind in [Kind::Table, Kind::List, Kind::Live] {
        for count in [1, 3, 90] {
            let last = count - 1;
            let lands_on = |keys: &str, back: usize, to: usize| {
                let mut h = open(kind, rows(0..count));
                let start = to.abs_diff(back.min(last));
                h.dispatch_app_msg(focus(format!("doc:row:{start}")));
                h.dispatch_key_tokens(keys);
                let wanted = format!("doc:row:{to}");
                assert_eq!(focused(&mut h), wanted, "{kind:?} {count} {keys}");
            };
            lands_on("ctrl-d ctrl-d ctrl-d", 8, last);
            lands_on("ctrl-u ctrl-u ctrl-u", 8, 0);
            lands_on("3 k", 0, 0);
            lands_on("3 j", 0, last);
            lands_on("3 k 2 k", 1, 0);
        }
        let mut h = open(kind, rows(0..1));
        h.click_target("top");
        h.dispatch_key_tokens("3 j");
        assert_eq!(focused(&mut h), "doc:row:0", "{kind:?}");
    }
}

#[test]
fn both_ways_to_ask_about_the_end_agree() {
    for link in ["", "doc:", "a "] {
        let app = App {
            kind: Kind::Live,
            rows: rows(1..=100),
            link,
            ..App::default()
        };
        let mut h = ShellTestHarness::with_viewport(app, 700., 520.);
        h.click_target("doc:row:100");
        for keys in ["", "w", "b", "h"] {
            h.dispatch_key_tokens(keys);
            h.dispatch_app_msg(act(|app, ctx| {
                app.log = vec![ctx.is_following("doc").to_string()];
            }));
            let follows = h.read_app(|app| app.follows.get()).unwrap();
            assert_eq!(log(&mut h), [follows.to_string()], "{link:?} {keys:?}");
        }
    }
}

#[test]
fn every_wheel_step_scrolls_past_rows_with_fields() {
    let mut rows = rows(0..200);
    for row in rows.iter_mut().step_by(7) {
        row.has_field = true;
    }
    let mut h = open(Kind::List, rows);
    h.dispatch_app_msg(focus("doc:row:180"));
    for step in 0..25 {
        let seen = h.observe().target_bounds;
        h.scroll_at(200., 250., 0., 120.);
        let now = h.observe().target_bounds;
        let moved: Vec<_> = (seen.iter())
            .filter(|(id, seen)| id.starts_with("doc:row:") && seen.fully_visible)
            .filter_map(|(id, seen)| Some(now.get(id)?.bounds.y - seen.bounds.y))
            .collect();
        assert!(!moved.is_empty());
        for moved in moved {
            assert!((moved - 120.).abs() < 1.5, "step {step} moved {moved}");
        }
    }
}

/// The rows leave no room free in the view.
fn assert_filled(h: &mut Harness) {
    let seen = h.observe().target_bounds.into_iter();
    let rows = seen.filter(|(id, _)| id.starts_with("doc:row:"));
    let mut rows: Vec<_> = rows.map(|(_, row)| row).collect();
    rows.sort_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y));
    let view = rows[0].clip.unwrap();
    let mut y = view.y;
    for row in rows {
        if row.bounds.bottom() > view.y && y < view.bottom() {
            assert!(row.bounds.y < y + 12., "nothing between {y} and {row:?}");
            y = row.bounds.bottom();
        }
    }
    assert!(y > view.bottom() - 12., "nothing below {y} in {view:?}");
}

#[test]
fn the_view_is_full_wherever_the_focus_goes() {
    let mut rows = rows(1..=300);
    for row in &mut rows[..60] {
        row.has_field = true;
    }
    for id in [100, 200, 280, 61, 40] {
        let mut h = open(Kind::List, rows.clone());
        h.dispatch_app_msg(focus(format!("doc:row:{id}")));
        assert_filled(&mut h);
        h.scroll_at(200., 250., 0., 900.);
        assert_filled(&mut h);
        h.scroll_at(200., 250., 0., -900.);
        assert_filled(&mut h);
    }
}

#[test]
fn the_view_is_full_after_a_row_as_tall_as_it_got_shorter() {
    let mut rows = rows(1..=1000);
    for row in &mut rows {
        row.words = 500;
    }
    let mut h = open(Kind::List, rows);
    h.click_target("top");
    h.dispatch_app_msg(act(|app, _| {
        app.rows[0].words = 0;
    }));
    assert_filled(&mut h);
}

#[test]
fn the_wheel_moves_the_rows_as_far_as_the_pointer() {
    let mut rows = rows(0..97);
    rows[93].has_field = true;
    let mut h = open(Kind::Live, rows);
    h.resize(420., 387.);
    h.scroll_at(200., 250., 0., 53.);
    let row = |h: &mut Harness| h.observe().target_bounds["doc:row:93"].bounds.y;
    let before = row(&mut h);
    h.scroll_at(200., 250., 0., 263.);
    let moved = row(&mut h) - before;
    assert!((moved - 263.).abs() < 1., "{moved}");
}

#[test]
fn the_view_is_full_after_all_rows_change_their_height() {
    for kind in [Kind::List, Kind::Live] {
        for count in [65, 150, 300] {
            for (from, to) in [(900., 0.), (3000., 0.), (0., 900.)] {
                for back in [150., 1000., 20_000.] {
                    let mut rows = rows(1..=count);
                    rows.iter_mut().for_each(|row| row.height = from);
                    let mut h = open(kind, rows);
                    h.click_target("top");
                    let dy = if kind == Kind::Live { back } else { -back };
                    h.scroll_at(200., 250., 0., dy);
                    h.dispatch_app_msg(act(move |app, _| {
                        app.rows.iter_mut().for_each(|row| row.height = to);
                    }));
                    assert_filled(&mut h);
                }
            }
        }
    }
}

#[test]
fn the_view_is_full_after_rows_in_a_new_order_get_shorter() {
    for count in [65, 200] {
        for part in [0.2, 0.5, 0.8] {
            let mut rows = rows(1..=count);
            rows.iter_mut().for_each(|row| row.height = 900.);
            let mut h = open(Kind::List, rows);
            h.click_target("top");
            h.scroll_at(200., 250., 0., -900. * part * count as f32);
            h.dispatch_app_msg(act(|app, _| {
                app.rows.reverse();
                app.rows.iter_mut().for_each(|row| row.height = 0.);
            }));
            assert_filled(&mut h);
        }
    }
}

#[test]
fn a_row_at_the_top_stays_in_view_when_it_gets_shorter() {
    let mut rows = rows(1..=300);
    rows.iter_mut().for_each(|row| row.height = 900.);
    let mut h = open(Kind::List, rows);
    h.click_target("top");
    h.scroll_at(200., 250., 0., -1500.);
    h.dispatch_app_msg(act(|app, _| app.rows[1].height = 0.));
    // One pixel of row 2 is left above row 3.
    let next = h.observe().target_bounds["doc:row:3"];
    let above = next.bounds.y - next.clip.unwrap().y;
    assert!((0.5..4.).contains(&above), "{next:?}");
}

fn with_reply(kind: Kind, count: usize) -> Harness {
    let app = App {
        kind,
        rows: rows(1..=count),
        has_reply: true,
        ..App::default()
    };
    ShellTestHarness::with_viewport(app, 700., 520.)
}

/// Whether the list follows its end, and how many rows are below the view.
fn end(h: &mut Harness) -> (Option<bool>, usize) {
    let below = h.observe().table_scroll_status["doc"].remaining_below;
    (h.read_app(|app| app.follows.get()), below)
}

#[test]
fn new_rows_are_shown_when_the_app_asks_for_a_control_named_like_a_row() {
    let ask: [fn(&mut Ctx); 3] = [
        |ctx| ctx.focus_control("nothing:3"),
        |ctx| ctx.focus_control("reply:3"),
        |ctx| ctx.type_in_field("reply:3"),
    ];
    for (at, ask) in ask.into_iter().enumerate() {
        for count in [20, 90, 300] {
            let mut h = with_reply(Kind::Live, count);
            h.click_target(&format!("doc:row:{count}"));
            for round in 1..4 {
                h.dispatch_app_msg(act(move |app, ctx| {
                    let next = app.rows.len() + 1;
                    app.rows.extend(rows(next..next + 2));
                    ask(ctx);
                }));
                assert_eq!(end(&mut h), (Some(true), 0), "{at} {count} {round}");
            }
        }
    }
}

#[test]
fn a_reader_who_goes_on_to_a_field_follows_the_end_in_view() {
    type Leave = fn(&mut Harness);
    let ways: [Leave; 4] = [
        |h| h.click_target("reply:3"),
        |h| h.dispatch_key_tokens("g i"),
        |h| h.dispatch_app_msg(act(|_, ctx| ctx.type_in_field("reply:3"))),
        |h| h.dispatch_app_msg(act(|_, ctx| ctx.enter_vim_field("reply:3"))),
    ];
    for (way, leave) in ways.into_iter().enumerate() {
        for count in [60, 90] {
            for (row, follows) in [(count - 2, true), (count, true), (count - 40, false)] {
                let mut h = with_reply(Kind::Live, count);
                h.dispatch_app_msg(focus(format!("doc:row:{row}")));
                h.dispatch_key_tokens("z t");
                leave(&mut h);
                assert_eq!(focused(&mut h), "reply:3");
                assert_eq!(end(&mut h).0, Some(follows), "{way} {count} {row}");
                h.dispatch_app_msg(act(|app, _| app.rows.extend(rows(500..503))));
                let (now, below) = end(&mut h);
                assert_eq!((now, below == 0), (Some(follows), follows), "{way} {row}");
            }
        }
    }
}

#[test]
fn a_jump_away_from_the_end_shows_the_whole_row() {
    let mut rows = rows(1..=118);
    rows[114].has_field = true;
    rows[114].problem = Some("Too long");
    let mut h = open(Kind::Live, rows);
    let cut = h.observe().target_bounds["doc:row:115"];
    assert!(!cut.fully_visible, "{cut:?}");
    h.dispatch_key_tokens("[ e");
    assert_eq!(focused(&mut h), "note:115");
    h.assert_target_visible("doc:row:115");
}

#[test]
fn tab_enters_a_live_list_at_the_end_that_it_follows() {
    for keys in ["tab tab", "shift-tab shift-tab"] {
        let mut h = with_reply(Kind::Live, 90);
        h.click_target("doc:row:90");
        h.click_target("reply:3");
        h.dispatch_key_tokens("escape escape");
        h.dispatch_key_tokens(keys);
        assert_eq!(focused(&mut h), "doc:row:90", "{keys}");
        assert_eq!(end(&mut h), (Some(true), 0), "{keys}");
    }
}

#[test]
fn keys_wait_for_a_field_whose_row_is_not_drawn() {
    let notes = |h: &mut Harness| h.read_app(|app| app.notes.clone());
    let mut h = with_field(3, 300);
    h.dispatch_key_tokens("shift-g");
    h.dispatch_keys_in_one_frame("g i d d");
    assert_eq!(focused(&mut h), "note:3");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(log(&mut h), ["note 3 dd"]);

    h.dispatch_app_msg(act(|app, _| app.rows[29].has_field = true));
    h.dispatch_app_msg(act(|_, ctx| ctx.type_in_field("note:30")));
    h.simulate_input("b");
    h.dispatch_key_tokens("escape escape shift-g");
    h.dispatch_keys_in_one_frame("u u");
    assert_eq!(notes(&mut h).len(), 2);
    assert!(notes(&mut h).values().all(String::is_empty));
    h.dispatch_key_tokens("shift-g");
    h.dispatch_keys_in_one_frame("ctrl-r ctrl-r");
    assert_eq!(notes(&mut h)[&3], "dd");
    assert_eq!(notes(&mut h)[&30], "b");
}

#[test]
fn keys_after_a_step_that_failed_do_nothing() {
    let mut h = open(Kind::List, rows(1..=300));
    h.dispatch_key_tokens("shift-g");
    h.dispatch_keys_in_one_frame("g i d d");
    assert!(log(&mut h).is_empty());
    let status = h.observe().status_msg;
    let why = "No field here \u{b7} Skipped the keys after it";
    assert!(status.starts_with(why), "{status}");
    h.dispatch_key_tokens("d d");
    assert_eq!(log(&mut h), ["delete 300"]);
}

#[test]
fn one_throw_of_the_wheel_reaches_the_end() {
    let mut rows = rows(1..=300);
    for row in &mut rows[200..] {
        row.has_field = true;
    }
    let mut h = open(Kind::List, rows);
    h.scroll_at(200., 250., 0., -100_000.);
    let status = &h.observe().table_scroll_status["doc"];
    assert_eq!(status.remaining_below, 0, "{status:?}");
    h.assert_target_visible("doc:row:300");
    assert_filled(&mut h);
}

#[test]
fn a_narrower_window_measures_the_rows_again() {
    let mut rows = rows(0..300);
    for row in &mut rows {
        row.words = match row.id {
            id if id >= 150 || id.is_multiple_of(4) => 0,
            _ => 30,
        };
    }
    let mut above = Vec::new();
    for whole in [true, false] {
        draw_all_rows(whole);
        let mut h = open(Kind::List, rows.clone());
        h.resize(1400., 520.);
        h.click_target("doc:row:0");
        for _ in 0..30 {
            h.dispatch_key_tokens("ctrl-d");
        }
        h.dispatch_key_tokens("g g");
        h.resize(400., 520.);
        let view = h.observe().target_bounds["doc:row:0"].clip.unwrap();
        let x = view.right() + 3.;
        h.press_at(x, view.y + 2.);
        h.drag_to(x, view.y + view.h / 2.);
        h.release_at(x, view.y + view.h / 2.);
        above.push(h.observe().table_scroll_status["doc"].remaining_above);
    }
    assert!(above[0].abs_diff(above[1]) < 12, "{above:?}");
}

#[test]
fn a_filter_draws_its_first_rows_at_once() {
    let mut frames = Vec::new();
    for whole in [true, false] {
        draw_all_rows(whole);
        let mut h = open(Kind::List, rows(0..300));
        h.scroll_at(200., 250., 0., -100_000.);
        h.click_target("top");
        let before = h.read_app(|app| app.frames.get());
        h.dispatch_app_msg(act(|_, ctx| ctx.set_table_filter("doc", "Row")));
        frames.push(h.read_app(|app| app.frames.get()) - before);
        h.assert_target_visible("doc:row:0");
    }
    assert_eq!(frames[1], frames[0]);
}

#[test]
fn a_click_reaches_a_link_that_moves_when_the_text_is_saved() {
    let mut h = with_field(2, 100);
    h.click_target("note:2");
    h.simulate_input("abc");
    h.click_target("link:3");
    assert_eq!(log(&mut h), ["note 2 abc", "link 3"]);
    assert_eq!(focused(&mut h), "link:3");
}

#[test]
fn a_row_can_be_copied_before_it_is_drawn() {
    let mut h = open(Kind::List, rows(1..=300));
    h.click_target("doc:row:1");
    h.dispatch_keys_in_one_frame("shift-g y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Row 300."));
}

#[test]
fn a_reader_who_leaves_with_the_end_in_view_follows_it() {
    for (row, follows) in [(299, true), (250, false)] {
        let mut h = open(Kind::Live, rows(1..=300));
        h.dispatch_app_msg(focus(format!("doc:row:{row}")));
        h.click_target("chat:3");
        h.dispatch_app_msg(act(|app, _| app.rows.extend(rows(301..303))));
        assert_eq!(h.read_app(|app| app.follows.get()), Some(follows), "{row}");
        let below = h.observe().table_scroll_status["doc"].remaining_below;
        assert_eq!(below == 0, follows, "{row}: {below} below");
    }
}

const ENDS: [Place; 2] = [Place::Top, Place::End];
const COUNTS: [usize; 2] = [40, 300];

fn on_row_20(kind: Kind, count: usize) -> Harness {
    let mut h = open(kind, rows(0..count));
    h.dispatch_app_msg(focus("doc:row:20"));
    h
}

#[test]
fn a_range_keeps_its_rows_when_the_app_asks_for_an_end() {
    for kind in [Kind::Table, Kind::List, Kind::Live] {
        for (place, count) in ENDS.into_iter().flat_map(|end| COUNTS.map(|n| (end, n))) {
            for (keys, then) in [("v j", "d"), ("v j", "escape d d")] {
                let mut h = on_row_20(kind, count);
                h.dispatch_key_tokens(keys);
                h.dispatch_app_msg(act(go(place, 0)));
                h.dispatch_key_tokens(then);
                let deleted = if then == "d" {
                    "delete 20 21"
                } else {
                    "delete 21"
                };
                assert_eq!(log(&mut h), [deleted], "{kind:?} {place:?} {count} {then}");
            }
        }
    }
}

#[test]
fn a_key_that_waits_for_the_next_one_keeps_its_row() {
    let on_20 = r#"[] Some("20")"#;
    let on_range = r#"["20", "21"] Some("21")"#;
    for (place, count) in ENDS.into_iter().flat_map(|end| COUNTS.map(|n| (end, n))) {
        for (before, after, wanted) in [
            (",", "c", on_20),
            ("v j ,", "c", on_range),
            ("d", "d", "delete 20"),
            ("3", "j enter", "open 23"),
            ("z", "t enter", "open 20"),
            ("f", "escape enter", "open 20"),
            (":", "escape enter", "open 20"),
        ] {
            let mut h = on_row_20(Kind::List, count);
            h.dispatch_key_tokens(before);
            h.dispatch_app_msg(act(go(place, 0)));
            h.dispatch_key_tokens(after);
            assert_eq!(log(&mut h), [wanted], "{place:?} {count} {before}");
        }
        let mut h = on_row_20(Kind::List, count);
        h.dispatch_key_tokens("/");
        h.simulate_input("Row 30.");
        h.dispatch_app_msg(act(go(place, 0)));
        h.dispatch_key_tokens("enter enter");
        assert_eq!(log(&mut h), ["open 30"], "{place:?} {count} search");
    }
}

#[test]
fn a_command_can_ask_for_an_end_itself() {
    for (place, count) in ENDS.into_iter().flat_map(|end| COUNTS.map(|n| (end, n))) {
        for road in [
            ", g", "3 , g", "v j , g", "palette", "dialog", "hint", "click",
        ] {
            let mut h = on_row_20(Kind::List, count);
            h.dispatch_app_msg(act(move |app, _| {
                app.asks = Some(Rc::new(go(place, 0)));
                app.has_button = ["hint", "click"].contains(&road);
            }));
            match road {
                "palette" => {
                    h.dispatch_key_tokens("space space");
                    h.simulate_input("go there");
                    h.dispatch_key_tokens("enter");
                }
                "dialog" => {
                    h.dispatch_app_msg(act(move |_, ctx| {
                        let run = act(move |app, ctx| {
                            ctx.close_overlay(OverlayId::new("ask"));
                            go(place, 0)(app, ctx);
                        });
                        let spec = CustomModalSpec::new("Go?", Msg::Nothing, move |ui| {
                            ui.action_button("yes", "Yes", None, run.clone())
                        });
                        ctx.open_modal(OverlayId::new("ask"), spec, "yes");
                    }));
                    h.dispatch_key_tokens("enter");
                }
                "hint" => {
                    h.dispatch_key_tokens("f");
                    let label = h.observe().active_hints["go"].clone();
                    for key in label.chars() {
                        h.dispatch_key_tokens(&key.to_string());
                    }
                }
                "click" => h.click_target("go"),
                keys => h.dispatch_key_tokens(keys),
            }
            let status = &h.observe().table_scroll_status["doc"];
            let (rest, row) = match place {
                Place::Top => (status.remaining_above, "doc:row:0".to_owned()),
                _ => (status.remaining_below, format!("doc:row:{}", count - 1)),
            };
            let case = format!("{place:?} {count} {road}");
            assert_eq!(rest, 0, "{case}");
            if !["hint", "click"].contains(&road) {
                assert_eq!(focused(&mut h), row, "{case}");
            }
        }
    }
}

#[test]
fn a_control_that_the_app_chooses_keeps_the_focus_beside_an_end() {
    let starts = [Kind::List, Kind::Live].map(|kind| ["doc:row:20", "top"].map(|id| (kind, id)));
    for (kind, start) in starts.into_iter().flatten() {
        for count in COUNTS {
            let last = format!("link:{}", count - 1);
            for (place, control) in [
                (Place::End, "link:15"),
                (Place::End, "doc:row:15"),
                (Place::End, last.as_str()),
                (Place::Top, "link:15"),
                (Place::Top, "doc:row:15"),
                (Place::Top, "link:0"),
            ] {
                let id = control.to_owned();
                let mut h = open(kind, rows(0..count));
                h.dispatch_app_msg(focus(start));
                h.dispatch_app_msg(act(move |app, ctx| {
                    go(place, 0)(app, ctx);
                    ctx.focus_control(id.clone());
                }));
                let case = format!("{kind:?} {start} {count} {place:?} {control}");
                assert_eq!(focused(&mut h), control, "{case}");
                h.assert_target_visible(control);
                h.assert_invariants(&case);
                let status = &h.observe().table_scroll_status["doc"];
                if control == last {
                    assert_eq!(status.remaining_below, 0, "{case}");
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Road {
    Update,
    Palette,
    Dialog,
    UnderDialog,
    Screen,
}

#[derive(Clone, Copy, Debug)]
enum Place {
    Row(ScrollAlign),
    /// The focus goes to a control in the row, asked for before or after it.
    Link(ScrollAlign, bool),
    Beside(ScrollAlign),
    Top,
    End,
}

fn place() -> impl Strategy<Value = Place> {
    let align = || {
        prop::sample::select(vec![
            ScrollAlign::Top,
            ScrollAlign::Center,
            ScrollAlign::Bottom,
        ])
    };
    prop_oneof![
        4 => align().prop_map(Place::Row),
        2 => (align(), any::<bool>()).prop_map(|(align, first)| Place::Link(align, first)),
        1 => align().prop_map(Place::Beside),
        1 => Just(Place::Top),
        1 => Just(Place::End),
    ]
}

fn go(place: Place, id: usize) -> impl Fn(&mut App, &mut Ctx) + Clone {
    move |_, ctx| match place {
        Place::Row(align) => ctx.reveal_row("doc", id.to_string(), align),
        Place::Link(align, first) => {
            let control = format!("link:{id}");
            if first {
                ctx.focus_control(control.clone());
            }
            ctx.reveal_row("doc", id.to_string(), align);
            if !first {
                ctx.focus_control(control);
            }
        }
        Place::Beside(align) => {
            ctx.reveal_row("doc", id.to_string(), align);
            ctx.focus_control("chat:3");
        }
        Place::Top => ctx.scroll_to_top("doc"),
        Place::End => ctx.scroll_to_end("doc"),
    }
}

#[derive(Clone, Debug)]
enum Op {
    Keys(&'static str),
    Wheel(i16),
    Insert(usize, usize),
    Remove(usize, usize),
    Move(usize, usize),
    Find(usize, &'static str),
    Click(&'static str, usize),
    Focus(&'static str, usize),
    Filter(Option<usize>),
    Type(&'static str),
    Dialog(&'static str),
    Resize(u16, u16),
    /// A place in the list, by way of a dialog, the palette or a screen.
    Ask(Road, Place, usize),
    /// Every row gets another height, or every second one.
    Heights(f32, usize),
}

const KEYS: [&str; 50] = [
    "j",
    "k",
    "j",
    "k",
    "4 j",
    "4 k",
    "2 0 j",
    "9 9 j",
    "2 0 k",
    "9 9 k",
    "ctrl-d",
    "ctrl-u",
    "w",
    "b",
    "l",
    "h",
    "3 w",
    "0",
    "$",
    "x",
    "v",
    "v j j",
    "v 2 0 j",
    ", c",
    ",",
    "c",
    "escape",
    "enter",
    "o",
    "y y",
    "u",
    "ctrl-r",
    "] m",
    "[ m",
    "] e",
    "[ e",
    "] r",
    "shift-g",
    "g g",
    "g i",
    "g v",
    "z t",
    "z b",
    "z z",
    "tab",
    "shift-tab",
    "n",
    "shift-n",
    "y",
    "/ escape",
];

fn road() -> impl Strategy<Value = Road> {
    prop::sample::select(vec![
        Road::Update,
        Road::Palette,
        Road::Dialog,
        Road::UnderDialog,
        Road::Screen,
    ])
}

fn op() -> impl Strategy<Value = Op> {
    let at = || 0..400usize;
    let control = || prop::sample::select(vec!["doc:row", "link", "note"]);
    prop_oneof![
        14 => prop::sample::select(&KEYS[..]).prop_map(Op::Keys),
        3 => (-300..300i16).prop_map(Op::Wheel),
        2 => (at(), 1..20usize).prop_map(|(at, n)| Op::Insert(at, n)),
        2 => (at(), 1..4usize).prop_map(|(at, n)| Op::Remove(at, n)),
        1 => (at(), at()).prop_map(|(from, to)| Op::Move(from, to)),
        2 => (at(), prop::sample::select(vec!["enter", "escape", "escape n"]))
            .prop_map(|(at, end)| Op::Find(at, end)),
        2 => (control(), 0..20usize).prop_map(|(control, at)| Op::Click(control, at)),
        2 => (control(), at()).prop_map(|(control, at)| Op::Focus(control, at)),
        1 => prop::option::of(1..9usize).prop_map(Op::Filter),
        1 => Just(Op::Type("ab")),
        1 => prop::sample::select(vec!["dialog", "screen"]).prop_map(Op::Dialog),
        1 => (420..900u16, 380..800u16).prop_map(|(w, h)| Op::Resize(w, h)),
        4 => (road(), place(), at()).prop_map(|(road, place, at)| Op::Ask(road, place, at)),
        2 => (prop::sample::select(vec![0., 60., 300., 900.]), 1..3usize)
            .prop_map(|(height, step)| Op::Heights(height, step)),
    ]
}

fn run(h: &mut Harness, op: &Op, next: usize) {
    let seen = h.observe();
    let ids = h.read_app(|app| app.rows.iter().map(|row| row.id).collect::<Vec<_>>());
    let normal = seen.mode_badge == "NORMAL";
    let in_row = ["doc:row:", "link:", "note:"];
    let in_row = in_row.iter().any(|kind| seen.focused_id.starts_with(kind));
    match *op {
        // Outside the rows it starts text mode.
        Op::Keys(keys) if keys.starts_with('v') && !in_row => {}
        Op::Keys(keys) => h.dispatch_key_tokens(keys),
        Op::Wheel(dy) => h.scroll_at(200., 250., 0., f32::from(dy)),
        Op::Insert(at, count) => h.dispatch_app_msg(act(move |app, _| {
            let at = at % (app.rows.len() + 1);
            let mut new = rows(next..next + count);
            for row in new.iter_mut().step_by(5) {
                row.has_field = true;
            }
            app.rows.splice(at..at, new);
        })),
        Op::Remove(at, count) => h.dispatch_app_msg(act(move |app, _| {
            if app.rows.len() > 80 {
                let at = at % app.rows.len();
                let end = (at + count).min(app.rows.len());
                app.rows.drain(at..end);
            }
        })),
        // A new order has no row to hold, so the view stays where the heights
        // of rows not drawn yet were guessed to put it.
        Op::Move(from, to) if normal => {
            // While a key waits for the next one the focus stays, and `zt`
            // would not place the row.
            let row = format!("doc:row:{}", ids[from % ids.len()]);
            h.dispatch_app_msg(focus(&row));
            if h.observe().focused_id != row {
                return;
            }
            h.dispatch_app_msg(act(move |app, _| {
                let row = app.rows.remove(from % app.rows.len());
                let to = to % app.rows.len();
                app.rows.insert(to, row);
            }));
            h.dispatch_key_tokens("z t");
        }
        Op::Find(at, end) if normal => {
            h.dispatch_key_tokens("/");
            // A key before it can take the slash for itself.
            if h.observe().mode_badge.starts_with("SEARCH") {
                h.simulate_input(&format!("Row {}.", ids[at % ids.len()]));
                h.dispatch_key_tokens(end);
            }
        }
        Op::Click(control, at) => {
            let ids = ids.iter().map(|id| format!("{control}:{id}"));
            let shown = |id: &String| seen.target_bounds.get(id).is_some_and(|b| b.fully_visible);
            let shown: Vec<_> = ids.filter(shown).collect();
            if !shown.is_empty() {
                h.click_target(&shown[at % shown.len()]);
            }
        }
        Op::Focus(control, at) => {
            h.dispatch_app_msg(focus(format!("{control}:{}", ids[at % ids.len()])));
        }
        Op::Filter(kind) => {
            let query = kind.map_or(String::new(), |kind| format!("Row {kind}"));
            h.dispatch_app_msg(act(move |_, ctx| {
                ctx.set_table_filter("doc", query.clone())
            }));
        }
        Op::Type(text) if seen.mode_badge == "INSERT" => h.simulate_input(text),
        Op::Dialog(kind) => {
            if kind == "dialog" {
                h.dispatch_app_msg(dialog());
                h.dispatch_app_msg(act(move |app, _| app.rows.extend(rows(next..next + 3))));
                h.dispatch_app_msg(act(|_, ctx| ctx.close_overlay(OverlayId::new("sure"))));
            } else {
                h.dispatch_app_msg(act(|_, ctx| ctx.switch_screen("other")));
                h.dispatch_app_msg(act(|_, ctx| ctx.switch_screen("list")));
            }
            // Keys wait for a pause when the screen changed under the typing.
            h.advance_time(std::time::Duration::from_secs(1));
        }
        Op::Ask(road, place, at) => {
            let go = go(place, ids[at % ids.len()]);
            let close = |ctx: &mut Ctx| ctx.close_overlay(OverlayId::new("sure"));
            match road {
                Road::Update => h.dispatch_app_msg(act(go)),
                Road::Palette => {
                    let once = move |app: &mut App, ctx: &mut Ctx| {
                        app.asks = None;
                        go(app, ctx);
                    };
                    h.dispatch_app_msg(act(move |app, _| app.asks = Some(Rc::new(once.clone()))));
                    h.dispatch_key_tokens("space space");
                    if !h.observe().overlay_stack.is_empty() {
                        h.simulate_input("go there");
                        h.dispatch_key_tokens("enter");
                    }
                }
                Road::Dialog => {
                    h.dispatch_app_msg(dialog());
                    h.dispatch_app_msg(act(move |app, ctx| {
                        close(ctx);
                        go(app, ctx);
                    }));
                }
                Road::UnderDialog => {
                    h.dispatch_app_msg(dialog());
                    h.dispatch_app_msg(act(go));
                    h.dispatch_app_msg(act(move |_, ctx| close(ctx)));
                }
                Road::Screen => {
                    h.dispatch_app_msg(act(|_, ctx| ctx.switch_screen("other")));
                    h.dispatch_app_msg(act(move |app, ctx| {
                        ctx.switch_screen("list");
                        go(app, ctx);
                    }));
                }
            }
            h.advance_time(std::time::Duration::from_secs(1));
        }
        Op::Heights(height, step) => h.dispatch_app_msg(act(move |app, _| {
            let rows = app.rows.iter_mut().step_by(step);
            rows.for_each(|row| row.height = height);
        })),
        Op::Resize(width, height) => h.resize(f32::from(width), f32::from(height)),
        Op::Find(..) | Op::Type(_) | Op::Move(..) => {}
    }
}

fn outcome(h: &mut Harness) -> String {
    let seen = h.observe();
    let (log, follows) = h.read_app(|app| (app.log.clone(), app.follows.get()));
    // The bar names this key only beside a field with an error that is drawn.
    let status = seen.status_msg.replace("]e next error · ", "");
    format!(
        "focus {}\nmode {} {}\nrange {:?}\nmarks {:?}\nlog {log:?}\nclipboard {:?}\nstatus {status:?}\n\
         follows {follows:?}\nerrors {:?}",
        seen.focused_id,
        seen.mode_kind,
        seen.mode_badge,
        seen.visual_range,
        seen.selection_counts,
        h.clipboard_text(),
        seen.invariant_errors,
    )
}

/// The row that has to be in view after this, and with the focus if it is
/// true. The focus goes along when it was in the list.
fn asked(h: &mut Harness, op: &Op) -> Option<(String, bool)> {
    let Op::Ask(_, Place::Row(_), at) = *op else {
        return None;
    };
    let seen = h.observe();
    let ids = h.read_app(|app| app.rows.iter().map(|row| row.id).collect::<Vec<_>>());
    let is_free = seen.mode_badge == "NORMAL" && seen.visual_range.is_empty();
    let is_whole = seen.table_scroll_status["doc"].total_rows == ids.len();
    let in_row = ["doc:row:", "link:", "note:"];
    let in_row = in_row.iter().any(|kind| seen.focused_id.starts_with(kind));
    (is_free && is_whole).then(|| (format!("doc:row:{}", ids[at % ids.len()]), in_row))
}

fn places(h: &mut Harness) -> std::collections::BTreeMap<String, f32> {
    let seen = h.observe().target_bounds.into_iter();
    let shown = seen.filter(|(id, b)| id.starts_with("doc:row:") && b.fully_visible);
    shown.map(|(id, b)| (id, b.bounds.y)).collect()
}

fn compare(kind: Kind, count: usize, ops: &[Op]) -> Result<(), TestCaseError> {
    let list = || {
        let mut rows = rows(0..count);
        for row in rows.iter_mut().skip(2).step_by(7) {
            row.has_field = kind != Kind::Table;
            row.problem = row.id.is_multiple_of(3).then_some("Too long");
            row.is_required = row.id.is_multiple_of(2);
        }
        open(kind, rows)
    };
    draw_all_rows(true);
    let mut whole = list();
    draw_all_rows(false);
    let mut part = list();
    let mut waits = false;
    for (at, op) in ops.iter().enumerate() {
        let next = 1000 + at * 20;
        // Tab goes through a form only while a field of it is drawn. Back to a
        // row that isn't drawn, or past one with a count, the controls in it
        // are left out.
        let has_field = |h: &mut Harness| {
            let mut targets = h.observe().target_bounds.into_keys();
            targets.any(|id| id.starts_with("note:"))
        };
        let differs = match op {
            Op::Keys("tab") => !has_field(&mut part),
            Op::Keys("shift-tab") => true,
            Op::Keys("3 w") => part.read_app(|app| app.rows.iter().any(|row| row.height > 200.)),
            _ => false,
        };
        if differs && kind != Kind::Table {
            continue;
        }
        if let Op::Keys(keys) = op {
            waits = [",", "y"].contains(keys);
        }
        // Someone who has typed the first key of a command keeps the focus.
        let asked = asked(&mut part, op).filter(|_| !waits);
        draw_all_rows(true);
        run(&mut whole, op, next);
        let (wanted, at_whole) = (outcome(&mut whole), places(&mut whole));
        draw_all_rows(false);
        run(&mut part, op, next);
        let (is, at_part) = (outcome(&mut part), places(&mut part));
        prop_assert_eq!(is, wanted, "step {}, {:?}", at, op);
        // A key before it can keep the palette from opening.
        if let Some((row, in_row)) = asked.filter(|_| part.read_app(|app| app.asks.is_none())) {
            let seen = part.observe();
            prop_assert!(
                seen.target_bounds
                    .get(&row)
                    .is_some_and(|at| at.clip.is_some()),
                "step {at}, {op:?}: {row}"
            );
            let of_row = |kind| row.replace("doc:row", kind);
            let focus = [row.clone(), of_row("link"), of_row("note")];
            prop_assert!(
                !in_row || focus.contains(&seen.focused_id),
                "step {at}, {op:?}: {row}, not {}",
                seen.focused_id
            );
        }
        for h in [&mut whole, &mut part] {
            let seen = h.observe();
            let total = seen.table_scroll_status["doc"].total_rows;
            let mut rows = seen.target_bounds.iter();
            let drawn = rows.any(|(id, row)| {
                let view = row.clip.unwrap_or(row.bounds);
                let (top, bottom) = (row.bounds.y, row.bounds.bottom());
                id.starts_with("doc:row:") && bottom > view.y && top < view.bottom()
            });
            prop_assert_eq!(drawn, total > 0, "step {}, {:?}", at, op);
        }
        let near =
            |(id, y): (&String, &f32)| at_part.get(id).is_some_and(|is| (is - y).abs() < 1.5);
        prop_assert!(
            at_whole.len() == at_part.len() && at_whole.iter().all(near),
            "step {at}, {op:?}: {at_part:?}, not {at_whole:?}"
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_long_list_acts_like_one_that_is_drawn_whole(
        ops in prop::collection::vec(op(), 1..30),
        kind in prop::sample::select(vec![Kind::Table, Kind::List, Kind::Live]),
        count in 90..200usize,
    ) {
        compare(kind, count, &ops)?;
    }
}

#[test]
fn a_new_last_row_waits_for_the_key_that_acts_on_the_old_one() {
    for (before, after, wanted) in [
        (",", "c", Some(r#"[] Some("299")"#)),
        ("d", "d", Some("delete 299")),
        ("2", "escape", None),
        ("f", "escape", None),
    ] {
        let mut h = open(Kind::Live, rows(0..300));
        h.dispatch_key_tokens("j");
        h.dispatch_app_msg(focus("doc:row:299"));
        h.dispatch_key_tokens(before);
        for id in 300..303 {
            h.dispatch_app_msg(act(move |app, _| app.rows.extend(rows([id]))));
            assert_eq!(focused(&mut h), "doc:row:299", "{before}");
            assert_eq!(h.read_app(|app| app.follows.get()), Some(true), "{before}");
        }
        h.dispatch_key_tokens(after);
        assert_eq!(log(&mut h).first().map(String::as_str), wanted, "{before}");
        // The list goes on at its end.
        assert_eq!(focused(&mut h), "doc:row:302", "{before}");
        let below = h.observe().table_scroll_status["doc"].remaining_below;
        assert_eq!(below, 0, "{before}");
    }
}

#[test]
fn an_end_and_a_new_control_elsewhere_both_count() {
    let mut h = on_row_20(Kind::List, 300);
    h.dispatch_app_msg(act(|app, ctx| {
        app.rows.extend(rows(300..303));
        app.has_reply = true;
        ctx.scroll_to_end("doc");
        ctx.focus_control("reply:3");
    }));
    assert_eq!(focused(&mut h), "reply:3");
    assert_eq!(h.observe().table_scroll_status["doc"].remaining_below, 0);
}
