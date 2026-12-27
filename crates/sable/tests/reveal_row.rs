#![cfg(feature = "testkit")]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

const TEXT: &str = "text";

#[derive(Clone)]
struct Line {
    page: usize,
    id: usize,
    lines: usize,
}

impl ModalItem for Line {
    type Key = String;
    fn item_key(&self) -> String {
        format!("{}-{}", self.page, self.id)
    }
    fn search_haystack(&self) -> String {
        format!("Page {} line {}.", self.page, self.id)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

fn page(page: usize, lines: std::ops::Range<usize>) -> Vec<Line> {
    let lines = lines.map(|id| Line {
        page,
        id,
        lines: 1 + id * 7 % 5,
    });
    lines.collect()
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    #[default]
    List,
    Live,
    Table,
    Grouped,
    /// Beside the results in a pane of its own.
    Pane,
    /// Below a tall text, in an area that also scrolls.
    Nested,
}

/// Results on the left, and the page of one of them beside it.
#[derive(Default)]
struct Reader {
    kind: Kind,
    lines: Vec<Line>,
    query: String,
    hides_query: bool,
    drawn: Cell<usize>,
    following: Cell<bool>,
    named: RefCell<Option<String>>,
    asked: Option<String>,
}

type Ctx = ShellCtx<&'static str, Msg>;

type Change = dyn Fn(&mut Reader, &mut Ctx);

#[derive(Clone)]
enum Msg {
    Do(Rc<Change>),
    Show(&'static str, ScrollAlign),
    Turn(Vec<Line>, &'static str, ScrollAlign),
    Lines(Vec<Line>),
    Filter(&'static str, &'static str),
    End(&'static str),
    ShowFromTop(&'static str),
    ShowFromEnd(&'static str),
    Query(String),
    Ask,
    Nothing,
}

#[derive(Clone)]
struct Hit(usize);

impl ModalItem for Hit {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("Hit {}", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

impl ModalApp for Reader {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "reader",
            slug: "reader",
            title: "Reader",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('c', "Which row", Msg::Ask).unwrap();
        for (key, name, row) in [('a', "Show 700", "1-700"), ('b', "Show 300", "1-300")] {
            keys.bind(key, name, Msg::Show(row, ScrollAlign::Top))
                .unwrap();
        }
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Do(change) => change(self, ctx),
            Msg::Show(row, align) => ctx.reveal_row(TEXT, row, align),
            Msg::Turn(lines, row, align) => {
                self.lines = lines;
                ctx.reveal_row(TEXT, row, align);
            }
            Msg::Lines(lines) => self.lines = lines,
            Msg::Filter(filter, row) => {
                ctx.set_table_filter(TEXT, filter);
                ctx.reveal_row(TEXT, row, ScrollAlign::Top);
            }
            Msg::End(row) => {
                ctx.reveal_row(TEXT, row, ScrollAlign::Top);
                ctx.scroll_to_end(TEXT);
            }
            Msg::ShowFromTop(row) => {
                ctx.reveal_row(TEXT, row, ScrollAlign::Top);
                ctx.scroll_to_top(TEXT);
            }
            Msg::ShowFromEnd(row) => {
                ctx.scroll_to_end(TEXT);
                ctx.reveal_row(TEXT, row, ScrollAlign::Top);
            }
            Msg::Query(query) => self.query = query,
            Msg::Ask => self.asked = ctx.current_row(TEXT).map(str::to_owned),
            Msg::Nothing => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let hits: Vec<_> = (1..=9).map(Hit).collect();
        // A form next to a list makes every row a stop for Tab.
        let field = (!self.hides_query)
            .then(|| ui.vim_field("query", "Query", &self.query, false, Msg::Query));
        let hits = ui.list_with(
            &TableSpec::new("hits", vec![]),
            &hits,
            TableOptions::default(),
            |hit, _| El::text(hit.search_haystack()),
            |_| Msg::Nothing,
        );
        let mut parts = vec![hits];
        parts.splice(0..0, field);
        let mut columns = vec![El::column(240., El::fill_stack(parts))];
        if !self.lines.is_empty() && self.kind != Kind::Pane {
            columns.push(El::grow(El::fill_stack(vec![self.text(ui)])));
        }
        self.named.replace(ui.current_row(TEXT).map(str::to_owned));
        El::padded_fill(El::fill_row(columns))
    }
    fn view_pane(&self, screen: Self::Screen, pane: PaneId, ui: &mut UiFrame<Msg>) -> Option<El> {
        match pane {
            PaneId::Main => Some(self.view(screen, ui)),
            PaneId::Inspector if self.kind == Kind::Pane => Some(self.text(ui)),
            _ => None,
        }
    }
}

impl Reader {
    fn text(&self, ui: &mut UiFrame<Msg>) -> El {
        let mut spec = TableSpec::new(TEXT, vec![]);
        let options = TableOptions::default();
        let open = |_: &Line| Msg::Nothing;
        let draw = |line: &Line, ui: &mut UiFrame<'_, Msg>| {
            self.drawn.set(self.drawn.get() + 1);
            let lines = if line.id == 650 { 40 } else { line.lines };
            let text = line.search_haystack() + &"\nmore".repeat(lines - 1);
            let text = text + &" and so on".repeat(line.id / 100 * 13 % 40);
            if line.id % 100 != 5 {
                return El::text(text);
            }
            let id = format!("note:{}", line.item_key());
            let note = ui.vim_field(&id, "Note", "", false, |_| Msg::Nothing);
            El::stack(vec![El::text(text), note])
        };
        match self.kind {
            Kind::List | Kind::Pane => ui.list_with(&spec, &self.lines, options, draw, open),
            Kind::Live => {
                let log = ui.live_list_with(&spec, &self.lines, options, draw, open);
                self.following.set(log.following);
                log.body
            }
            Kind::Table => {
                let name = TableColumn::new("name", "Name", Line::search_haystack);
                ui.table(&TableSpec::new(TEXT, vec![name]), &self.lines, open)
            }
            Kind::Grouped => {
                spec = spec.grouped_by(|line: &Line| format!("Part {}", line.id / 100));
                ui.list_with(&spec, &self.lines, options, draw, open)
            }
            Kind::Nested => ui.scroll_area("around", |ui| {
                let list = ui.list_with(&spec, &self.lines, options, draw, open);
                El::stack(vec![
                    El::text("Above\n".repeat(40)),
                    El::limited_height(300., El::fill_stack(vec![list])),
                ])
            }),
        }
    }
}

type Harness = ShellTestHarness<Reader>;

fn reader(kind: Kind) -> Harness {
    let app = Reader {
        kind,
        lines: page(1, 0..1000),
        ..Reader::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 900., 600.);
    h.click_target("hits:row:4");
    h
}

/// Where the row starts and ends in the view, and how tall the view is.
fn place(h: &mut Harness, row: &str) -> (f32, f32, f32) {
    let seen = h.observe();
    let row = seen
        .target_bounds
        .get(&format!("{TEXT}:row:{row}"))
        .unwrap_or_else(|| panic!("{row} is not drawn"));
    let view = row.clip.unwrap();
    let top = row.bounds.y - view.y;
    (top, top + row.bounds.h, view.h)
}

fn assert_at(h: &mut Harness, row: &str, align: ScrollAlign) {
    let (top, bottom, page) = place(h, row);
    let off = match align {
        ScrollAlign::Top => top - 6.,
        ScrollAlign::Center => (top + bottom - page) / 2.,
        ScrollAlign::Bottom => page - 6. - bottom,
    };
    assert!(
        off.abs() < 1.,
        "{row} from {top} to {bottom} of {page}, {align:?}"
    );
    h.assert_invariants(row);
}

fn focused(h: &mut Harness) -> String {
    h.observe().focused_id
}

const ALIGNS: [ScrollAlign; 3] = [ScrollAlign::Top, ScrollAlign::Center, ScrollAlign::Bottom];

#[test]
fn an_undrawn_row_comes_to_its_place_and_the_focus_stays() {
    for kind in [Kind::List, Kind::Live, Kind::Table, Kind::Grouped] {
        for align in ALIGNS {
            let mut h = reader(kind);
            for row in ["1-700", "1-60", "1-506", "1-204", "1-900", "1-897", "1-400"] {
                h.dispatch_app_msg(Msg::Show(row, align));
                assert_at(&mut h, row, align);
                assert_eq!(focused(&mut h), "hits:row:4");
            }
            h.dispatch_key_tokens("j");
            assert_eq!(focused(&mut h), "hits:row:5");
            assert_at(&mut h, "1-400", align);
        }
    }
}

#[test]
fn a_page_opens_at_a_row_that_comes_with_it() {
    for align in ALIGNS {
        let mut h = reader(Kind::List);
        h.dispatch_app_msg(Msg::Show("1-700", align));
        h.dispatch_app_msg(Msg::Turn(page(2, 0..3000), "2-2000", align));
        assert_at(&mut h, "2-2000", align);
        // The list goes away and is mounted again.
        h.dispatch_app_msg(Msg::Lines(Vec::new()));
        h.dispatch_app_msg(Msg::Turn(page(3, 0..800), "3-333", align));
        assert_at(&mut h, "3-333", align);
        h.dispatch_app_msg(Msg::Turn(page(4, 0..40), "4-20", align));
        assert_at(&mut h, "4-20", align);
        assert_eq!(focused(&mut h), "hits:row:4");
    }
}

#[test]
fn a_reveal_lays_out_few_rows() {
    let app = Reader {
        lines: page(1, 0..5000),
        hides_query: true,
        ..Reader::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 900., 600.);
    h.read_app(|app| app.drawn.set(0));
    h.dispatch_app_msg(Msg::Show("1-4000", ScrollAlign::Center));
    let drawn = h.read_app(|app| app.drawn.get());
    assert!(drawn < 600, "{drawn}");
}

#[test]
fn a_revealed_row_is_where_the_reader_comes_in() {
    for kind in [Kind::List, Kind::Live, Kind::Table] {
        let mut h = reader(kind);
        h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
        assert_eq!(
            h.read_app(|app| app.named.borrow().clone()).unwrap(),
            "1-700"
        );
        h.dispatch_app_msg(Msg::Ask);
        assert_eq!(h.read_app(|app| app.asked.clone()).unwrap(), "1-700");
        h.dispatch_key_tokens("l");
        assert_eq!(focused(&mut h), "text:row:1-700");
        assert_at(&mut h, "1-700", ScrollAlign::Center);
        h.dispatch_key_tokens("k h");
        assert_eq!(focused(&mut h).split(':').next(), Some("hits"));
        // From here on the row beside it is the way in, as before.
        h.dispatch_key_tokens("l");
        assert_ne!(focused(&mut h), "text:row:1-700");
    }
}

#[test]
fn the_current_row_changes_before_the_next_frame() {
    let mut h = reader(Kind::List);
    h.dispatch_keys_in_one_frame(", a , c");
    assert_eq!(h.read_app(|app| app.asked.clone()).unwrap(), "1-700");
}

#[test]
fn a_move_to_the_pane_goes_to_the_revealed_row() {
    let app = Reader {
        kind: Kind::Pane,
        lines: page(1, 0..1000),
        ..Reader::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 1300., 600.);
    h.click_target("text:row:1-3");
    h.click_target("hits:row:4");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
    h.dispatch_key_tokens("ctrl-l");
    assert_eq!(focused(&mut h), "text:row:1-700");
}

#[test]
fn tab_goes_from_a_form_to_the_revealed_row() {
    let mut h = reader(Kind::List);
    h.click_target("hits:row:9");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
    h.dispatch_key_tokens("tab");
    assert_eq!(focused(&mut h), "text:row:1-700");
}

#[test]
fn a_reader_who_scrolled_comes_in_beside_the_focus() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
    h.scroll_at(600., 300., 0., -3000.);
    h.dispatch_key_tokens("l");
    let focus = focused(&mut h);
    assert!(focus.starts_with("text:row:"), "{focus}");
    assert_ne!(focus, "text:row:1-700");
    h.assert_target_visible(&focus);
}

#[test]
fn a_reveal_leaves_the_editor_and_the_register_alone() {
    let mut h = reader(Kind::List);
    h.dispatch_key_tokens("y y");
    let copied = h.clipboard_text();
    h.click_target("query");
    h.simulate_input("ab");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
    assert_at(&mut h, "1-700", ScrollAlign::Center);
    assert_eq!(h.observe().mode_kind, "VimEdit");
    h.simulate_input("c");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.read_app(|app| app.query.clone()), "abc");
    assert_eq!(h.clipboard_text(), copied);
}

#[test]
fn with_the_focus_in_the_table_the_row_gets_it() {
    for align in ALIGNS {
        let mut h = reader(Kind::List);
        h.click_target("text:row:1-2");
        h.dispatch_app_msg(Msg::Show("1-700", align));
        assert_eq!(focused(&mut h), "text:row:1-700");
        assert_at(&mut h, "1-700", align);
        h.dispatch_app_msg(Msg::Turn(page(2, 0..2000), "2-1500", align));
        assert_eq!(focused(&mut h), "text:row:2-1500");
        assert_at(&mut h, "2-1500", align);
        h.dispatch_app_msg(Msg::Show("2-650", align));
        assert_eq!(focused(&mut h), "text:row:2-650");
        assert_at(&mut h, "2-650", align);
    }
}

#[test]
fn someone_busy_in_the_table_is_not_moved() {
    let mut h = reader(Kind::List);
    h.click_target("text:row:1-2");
    h.dispatch_key_tokens("v j");
    let before = place(&mut h, "1-2");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Top));
    assert_eq!(h.observe().visual_range, ["1-2", "1-3"]);
    assert_eq!(place(&mut h, "1-2"), before);
    h.dispatch_key_tokens("escape");
    h.dispatch_key_tokens("ctrl-t");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Top));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert_eq!(place(&mut h, "1-2"), before);
    h.dispatch_key_tokens("escape");
    h.click_target("note:1-5");
    h.simulate_input("ab");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Top));
    assert_eq!(h.observe().mode_kind, "VimEdit");
    assert_eq!(place(&mut h, "1-2"), before);
}

#[test]
fn text_that_someone_selects_with_the_pointer_stays() {
    let mut h = reader(Kind::List);
    let before = place(&mut h, "1-2");
    let line = h.observe().target_bounds["text:row:1-2"].bounds;
    h.press_at(line.x + 20., line.y + 14.);
    h.drag_to(line.x + 90., line.y + 14.);
    assert_eq!(focused(&mut h), "hits:row:4");
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Top));
    assert_eq!(place(&mut h, "1-2"), before);
}

#[test]
fn an_absent_row_is_forgotten() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Top));
    h.dispatch_app_msg(Msg::Show("1-1200", ScrollAlign::Top));
    assert_at(&mut h, "1-700", ScrollAlign::Top);
    h.dispatch_app_msg(Msg::Ask);
    assert_eq!(h.read_app(|app| app.asked.clone()).unwrap(), "1-700");
    h.dispatch_app_msg(Msg::Lines(page(1, 0..1500)));
    assert_at(&mut h, "1-700", ScrollAlign::Top);
    // Nor does a list that is mounted later go there.
    let mut h = ShellTestHarness::with_viewport(Reader::default(), 900., 600.);
    h.dispatch_app_msg(Msg::Show("5-300", ScrollAlign::Top));
    h.dispatch_app_msg(Msg::Lines(page(5, 0..500)));
    assert_eq!(h.observe().table_scroll_status[TEXT].remaining_above, 0);
}

#[test]
fn rows_that_arrive_later_do_not_scroll_again() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(Msg::Lines(page(1, 500..1000)));
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Top));
    h.scroll_at(600., 300., 0., -150.);
    let before = place(&mut h, "1-702");
    h.dispatch_app_msg(Msg::Lines(page(1, 100..1400)));
    let after = place(&mut h, "1-702");
    assert!((before.0 - after.0).abs() < 1., "{before:?} {after:?}");
}

#[test]
fn a_later_request_or_key_in_the_table_wins() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(Msg::ShowFromTop("1-700"));
    assert_eq!(h.observe().table_scroll_status[TEXT].remaining_above, 0);
    h.dispatch_keys_in_one_frame(", a , b");
    assert_at(&mut h, "1-300", ScrollAlign::Top);
    assert_eq!(focused(&mut h), "hits:row:4");
    h.dispatch_app_msg(Msg::End("1-300"));
    h.assert_target_visible("text:row:1-999");
    h.dispatch_app_msg(Msg::ShowFromEnd("1-300"));
    assert_at(&mut h, "1-300", ScrollAlign::Top);
    h.dispatch_app_msg(Msg::ShowFromTop("1-700"));
    assert_eq!(h.observe().table_scroll_status[TEXT].remaining_above, 0);
    h.dispatch_app_msg(Msg::ShowFromEnd("1-990"));
    h.click_target("text:row:1-992");
    h.dispatch_keys_in_one_frame(", a g g");
    assert_eq!(focused(&mut h), "text:row:1-0");
    h.assert_target_visible("text:row:1-0");
}

#[test]
fn a_reveal_works_on_a_list_that_is_filtered_at_the_same_time() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(Msg::Filter("line 7", "1-755"));
    assert_at(&mut h, "1-755", ScrollAlign::Top);
    assert_eq!(focused(&mut h), "hits:row:4");
}

#[test]
fn a_live_list_stops_following_at_a_revealed_row() {
    let mut h = reader(Kind::Live);
    assert!(h.read_app(|app| app.following.get()));
    h.dispatch_app_msg(Msg::Show("1-400", ScrollAlign::Center));
    assert!(!h.read_app(|app| app.following.get()));
    h.dispatch_app_msg(Msg::Lines(page(1, 0..1010)));
    assert_at(&mut h, "1-400", ScrollAlign::Center);
    // The end is in view here, but the app chose the row.
    h.dispatch_app_msg(Msg::Show("1-1007", ScrollAlign::Top));
    assert!(!h.read_app(|app| app.following.get()));
    h.dispatch_app_msg(Msg::Show("1-1009", ScrollAlign::Top));
    assert!(h.read_app(|app| app.following.get()));
    h.dispatch_app_msg(Msg::Lines(page(1, 0..1020)));
    h.assert_target_visible("text:row:1-1019");
    assert_eq!(focused(&mut h), "hits:row:4");
}

#[test]
fn the_area_around_the_table_scrolls_too() {
    let mut h = reader(Kind::Nested);
    h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
    h.assert_target_visible("text:row:1-700");
    assert_eq!(focused(&mut h), "hits:row:4");
}

fn act(change: impl Fn(&mut Reader, &mut Ctx) + 'static) -> Msg {
    Msg::Do(Rc::new(change))
}

#[test]
fn the_row_that_had_the_focus_before_gets_it_again() {
    for (id, line) in [("text:row:1-2", "1-2"), ("note:1-5", "1-5")] {
        for kind in [Kind::List, Kind::Live] {
            let mut h = reader(kind);
            h.dispatch_app_msg(act(move |_, ctx| ctx.focus_control(id)));
            h.click_target("hits:row:4");
            h.scroll_at(600., 300., 0., -9000.);
            assert!(h.observe().table_scroll_status[TEXT].remaining_above > 20);
            h.dispatch_app_msg(act(move |_, ctx| ctx.focus_control(id)));
            assert_eq!(focused(&mut h), id);
            h.assert_target_visible(&format!("text:row:{line}"));
            h.assert_invariants(id);
        }
    }
}

#[test]
fn a_list_at_its_end_forgets_the_revealed_row() {
    for kind in [Kind::List, Kind::Live] {
        for keys in ["l", "tab"] {
            let mut h = reader(kind);
            h.click_target("hits:row:9");
            h.dispatch_app_msg(Msg::Show("1-300", ScrollAlign::Top));
            h.dispatch_app_msg(act(|_, ctx| ctx.scroll_to_end(TEXT)));
            h.dispatch_key_tokens(keys);
            assert_ne!(focused(&mut h), "text:row:1-300", "{keys}");
            // Tab starts a list like that at its first row.
            if kind == Kind::Live || keys == "l" {
                assert_eq!(h.observe().table_scroll_status[TEXT].remaining_below, 0);
            }
        }
    }
    // A live list also goes there when the rows above the end leave.
    let mut h = reader(Kind::Live);
    h.dispatch_app_msg(Msg::Show("1-300", ScrollAlign::Top));
    h.scroll_at(600., 300., 0., -90_000.);
    h.dispatch_app_msg(Msg::Lines(page(1, 0..1010)));
    h.dispatch_key_tokens("l");
    assert_ne!(focused(&mut h), "text:row:1-300");
}

#[test]
fn a_list_at_its_top_forgets_the_revealed_row() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(Msg::Show("1-0", ScrollAlign::Top));
    h.dispatch_app_msg(act(|_, ctx| ctx.scroll_to_top(TEXT)));
    h.dispatch_key_tokens("l");
    assert_ne!(focused(&mut h), "text:row:1-0");
}

#[test]
fn the_revealed_last_row_of_a_live_list_is_the_way_in() {
    for kind in [Kind::List, Kind::Live] {
        let mut h = reader(kind);
        h.click_target("hits:row:1");
        h.dispatch_app_msg(Msg::Show("1-999", ScrollAlign::Bottom));
        h.dispatch_key_tokens("l");
        assert_eq!(focused(&mut h), "text:row:1-999");
    }
}

#[test]
fn a_move_by_section_goes_to_the_revealed_row() {
    for kind in [Kind::List, Kind::Live, Kind::Table] {
        let mut h = reader(kind);
        h.dispatch_app_msg(Msg::Show("1-700", ScrollAlign::Center));
        h.dispatch_key_tokens("}");
        assert_eq!(focused(&mut h), "text:row:1-700");
        assert_at(&mut h, "1-700", ScrollAlign::Center);
        h.dispatch_key_tokens("{ }");
        assert_eq!(focused(&mut h), "text:row:1-0");
    }
}

#[test]
fn a_new_list_opens_at_the_end_that_was_asked_for() {
    let mut h = ShellTestHarness::with_viewport(Reader::default(), 900., 600.);
    h.click_target("hits:row:4");
    h.dispatch_app_msg(act(|app, ctx| {
        app.lines = page(1, 0..500);
        ctx.scroll_to_end(TEXT);
    }));
    assert_eq!(h.observe().table_scroll_status[TEXT].remaining_below, 0);
    assert_eq!(focused(&mut h), "hits:row:4");
    // Without a list there, nothing is left for one that comes later.
    let mut h = ShellTestHarness::with_viewport(Reader::default(), 900., 600.);
    h.dispatch_app_msg(act(|_, ctx| ctx.scroll_to_end(TEXT)));
    h.dispatch_app_msg(Msg::Lines(page(1, 0..500)));
    assert_eq!(h.observe().table_scroll_status[TEXT].remaining_above, 0);
}

#[test]
fn a_place_and_a_control_in_one_update_both_count() {
    for align in ALIGNS {
        for drawn in [false, true] {
            for first in [false, true] {
                for control in ["note:1-505", "text:row:1-505"] {
                    let mut h = reader(Kind::List);
                    if drawn {
                        h.dispatch_app_msg(Msg::Show("1-503", ScrollAlign::Top));
                    }
                    h.dispatch_app_msg(act(move |_, ctx| {
                        if first {
                            ctx.focus_control(control);
                        }
                        ctx.reveal_row(TEXT, "1-505", align);
                        if !first {
                            ctx.focus_control(control);
                        }
                    }));
                    assert_eq!(focused(&mut h), control, "{drawn} {first}");
                    assert_at(&mut h, "1-505", align);
                }
            }
        }
    }
}

#[test]
fn a_control_low_in_a_tall_row_is_visible_after_a_reveal() {
    let mut h = reader(Kind::List);
    h.dispatch_app_msg(act(|app, ctx| {
        app.lines[505].lines = 60;
        ctx.reveal_row(TEXT, "1-505", ScrollAlign::Top);
        ctx.focus_control("note:1-505");
    }));
    assert_eq!(focused(&mut h), "note:1-505");
    h.assert_target_visible("note:1-505");
}

#[test]
fn the_end_comes_into_view_for_someone_who_types_in_a_row() {
    for kind in [Kind::List, Kind::Live] {
        let mut h = reader(kind);
        h.dispatch_app_msg(act(|_, ctx| ctx.type_in_field("note:1-5")));
        h.simulate_input("ab");
        h.dispatch_app_msg(act(|_, ctx| ctx.scroll_to_end(TEXT)));
        assert_eq!(h.observe().table_scroll_status[TEXT].remaining_below, 0);
        assert_eq!(h.observe().mode_kind, "VimEdit");
        assert_eq!(focused(&mut h), "note:1-5");
    }
}

#[test]
fn a_key_before_the_next_frame_keeps_the_focus_on_the_revealed_row() {
    for count in [60, 1000] {
        for (keys, marks) in [(", a x", 1), (", a enter", 0)] {
            let mut h = reader(Kind::List);
            h.dispatch_app_msg(Msg::Lines(page(1, 700 - count / 2..700 + count / 2)));
            h.dispatch_app_msg(act(|_, ctx| ctx.scroll_to_top(TEXT)));
            let first = format!("text:row:1-{}", 700 - count / 2);
            h.click_target(&first);
            h.dispatch_keys_in_one_frame(keys);
            assert_eq!(focused(&mut h), "text:row:1-700", "{count} {keys}");
            h.assert_target_visible("text:row:1-700");
            assert_eq!(h.observe().selection_counts[TEXT], marks);
        }
    }
}
