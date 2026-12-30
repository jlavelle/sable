#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Print(usize);
impl ModalItem for Print {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
    fn search_haystack(&self) -> String {
        format!("Print {}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Default)]
enum Place {
    #[default]
    Dialog,
    Short,
    Filled,
    Area,
    Below,
    Page,
    /// A long table without its position line, above another one.
    Long,
}

#[derive(Default)]
struct Desk {
    place: Place,
    opened: Option<usize>,
}

#[derive(Clone)]
enum Msg {
    List(Place),
    Open(usize),
    Close,
}

fn long_list(ui: &mut UiFrame<Msg>, id: &'static str) -> El {
    let rows: Vec<_> = (1..=300).map(Print).collect();
    let options = TableOptions {
        hide_position: true,
        ..TableOptions::default()
    };
    let before = ui.open_range(id);
    let list = ui.list_with(
        &TableSpec::new(id, vec![]),
        &rows,
        options,
        |print, _| El::text(print.search_haystack()),
        |print| Msg::Open(print.0),
    );
    let range = ui.open_range(id);
    assert_eq!(range, before);
    let range = format!("{id}: {}.", range.unwrap_or_default().join(" "));
    El::fill_stack(vec![list, ui.region(id, El::text(range))])
}

fn prints(ui: &mut UiFrame<Msg>, place: Place) -> El {
    let rows: Vec<_> = (1..=20).map(Print).collect();
    let name = TableColumn::new("name", "Name", Print::search_haystack);
    let table = ui.table(&TableSpec::new("held", vec![name]), &rows, |p| {
        Msg::Open(p.0)
    });
    let done = ui.action_button("done", "Done", None, Msg::Close);
    match place {
        Place::Dialog | Place::Page | Place::Area => El::stack(vec![table, done]),
        Place::Short => El::stack(vec![El::limited_height(150., table), done]),
        Place::Filled | Place::Long => El::fill_stack(vec![table, done]),
        Place::Below => El::stack(vec![
            ui.action_button("first", "First", None, Msg::Close),
            El::text("Read this first. ".repeat(60)),
            El::limited_height(150., table),
            done,
        ]),
    }
}

impl ModalApp for Desk {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "desk",
            slug: "desk",
            title: "Desk",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::List(place) => ctx.open_modal(
                OverlayId::new("held"),
                CustomModalSpec::new("Held", Msg::Close, move |ui| match place {
                    Place::Area => {
                        El::fill_stack(vec![ui.scroll_area("sheet", |ui| prints(ui, place))])
                    }
                    Place::Long => long_list(ui, "held"),
                    _ => prints(ui, place),
                }),
                "done",
            ),
            Msg::Open(print) => self.opened = Some(print),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        match self.place {
            Place::Dialog | Place::Short | Place::Filled | Place::Area | Place::Below => {
                ui.action_button("list", "List", None, Msg::List(self.place))
            }
            Place::Long => {
                let open = ui.action_button("list", "List", None, Msg::List(self.place));
                El::fill_stack(vec![open, long_list(ui, "under")])
            }
            Place::Page => El::padded_fill(El::fill_stack(vec![
                ui.scroll_area("page", |ui| prints(ui, Place::Page)),
            ])),
        }
    }
}

#[test]
fn a_dialog_or_page_follows_focus_through_the_rows_of_its_table() {
    for place in [
        Place::Dialog,
        Place::Short,
        Place::Filled,
        Place::Area,
        Place::Page,
    ] {
        for (width, height) in [(320., 360.), (640., 360.), (900., 630.)] {
            let app = Desk {
                place,
                opened: None,
            };
            let mut h = ShellTestHarness::with_viewport(app, width, height);
            if matches!(place, Place::Page) {
                h.click_target("held:row:1");
                h.dispatch_key_tokens("shift-g");
            } else {
                h.click_target("list");
            }
            for key in ["k", "j"] {
                for _ in 0..19 {
                    h.dispatch_key_tokens(key);
                    let id = h.observe().focused_id;
                    h.assert_target_visible(&id);
                    h.assert_invariants(&id);
                }
            }
            for keys in ["g g", "shift-g"] {
                h.dispatch_key_tokens(keys);
                let id = h.observe().focused_id;
                h.assert_target_visible(&id);
                h.assert_invariants(keys);
            }
        }
    }
}

struct Widths;
#[derive(Clone)]
struct Showing(&'static str);
impl ModalItem for Showing {
    type Key = &'static str;
    fn item_key(&self) -> &'static str {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.0)
    }
    fn search_haystack(&self) -> String {
        self.0.into()
    }
}
impl ModalApp for Widths {
    type Screen = &'static str;
    type Msg = ();
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        Desk::default().screens()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
        LocalKeymap::new()
    }
    fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {}
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<()>) -> El {
        let compare = |a: &Showing, b: &Showing| a.0.cmp(b.0);
        let spec = TableSpec::new(
            "showings",
            vec![
                TableColumn::new("no", "No.", |_: &Showing| "1".into())
                    .width(60.)
                    .sortable(compare),
                TableColumn::new("name", "Name", |s: &Showing| s.0.into()).sortable(compare),
                TableColumn::new("hall", "Hall", |_: &Showing| "Old Palace".into())
                    .width(160.)
                    .sortable(compare),
                TableColumn::new("slot", "Slot", |_: &Showing| "19:00".into())
                    .width(120.)
                    .sortable(compare),
            ],
        );
        let table = ui.table(&spec, &[Showing("Salt Road")], |_| ());
        El::padded_fill(El::fill_stack(vec![table]))
    }
}

#[test]
fn a_column_without_a_width_keeps_room_for_its_text() {
    for width in [320., 400., 480., 900.] {
        let mut h = ShellTestHarness::with_viewport(Widths, width, 360.);
        h.assert_invariants("columns");
        let row = h.target_bounds("showings:row:Salt Road");
        for column in ["no", "name", "hall", "slot"] {
            let bounds = h.target_bounds(&format!("showings:col:{column}"));
            assert!(bounds.right() <= row.right() + 1., "{column} at {width}");
        }
        assert!(h.target_bounds("showings:col:name").w >= 60., "{width}");
        assert!(h.screen_text().contains("Salt"), "{}", h.screen_text());
    }
    let mut h = ShellTestHarness::with_viewport(Widths, 900., 360.);
    assert!((h.target_bounds("showings:col:hall").w - 160.).abs() < 3.);
}

#[test]
fn scrolling_a_dialog_preserves_focus_on_wheel_and_moves_on_page() {
    let places = [Place::Dialog, Place::Short, Place::Filled, Place::Area];
    for (place, width) in places.into_iter().flat_map(|p| [(p, 320.), (p, 640.)]) {
        let app = Desk {
            place,
            opened: None,
        };
        let mut h = ShellTestHarness::with_viewport(app, width, 360.);
        h.click_target("list");
        h.dispatch_key_tokens("k");
        assert!(h.observe().focused_id.starts_with("held:row:"));
        let (x, y) = h.assert_overlay_visible().center();
        for step in ["g g", "wheel down", "ctrl-d", "wheel up", "ctrl-u"] {
            let before = h.observe().focused_id;
            match step {
                "wheel down" => {
                    h.scroll_at(x, y, 0., -300.);
                    assert_eq!(h.observe().focused_id, before, "{place:?} {width} {step}");
                    assert_eq!(
                        h.observe().status_msg,
                        "↑ Focus above · zz to return",
                        "{place:?} {width} {step}"
                    );
                }
                "wheel up" => {
                    h.scroll_at(x, y, 0., 300.);
                    assert_eq!(h.observe().focused_id, before, "{place:?} {width} {step}");
                }
                keys => {
                    h.dispatch_key_tokens(keys);
                    let id = h.observe().focused_id;
                    h.assert_target_visible(&id);
                }
            }
            let id = h.observe().focused_id;
            h.assert_invariants(step);
            h.dispatch_key_tokens("enter");
            let opened = h.read_app(|a| a.opened);
            assert_eq!(opened.map(|row| format!("held:row:{row}")), Some(id));
        }
    }
}

#[test]
fn a_key_past_either_end_of_a_table_reaches_what_is_beside_it() {
    for place in [
        Place::Dialog,
        Place::Short,
        Place::Filled,
        Place::Area,
        Place::Page,
    ] {
        for (width, height) in [(320., 360.), (400., 520.), (640., 360.), (900., 630.)] {
            let app = Desk {
                place,
                opened: None,
            };
            let mut h = ShellTestHarness::with_viewport(app, width, height);
            if !matches!(place, Place::Page) {
                h.click_target("list");
            }
            while h.observe().focused_id != "held:row:1" {
                h.dispatch_key_tokens("k");
            }
            for _ in 0..19 {
                h.dispatch_key_tokens("j");
            }
            assert_eq!(h.observe().focused_id, "held:row:20");
            h.dispatch_key_tokens("j");
            assert_eq!(h.observe().focused_id, "done", "{width}x{height}");
            h.assert_target_visible("done");
            h.dispatch_key_tokens("k");
            let row = h.observe().focused_id;
            assert!(row.starts_with("held:row:"), "{row} at {width}x{height}");
            h.assert_target_visible(&row);
        }
    }
}

#[test]
fn a_row_scrolled_out_of_a_dialog_is_shown_before_a_key_acts_on_it() {
    for (keys, action) in [("enter", "activate"), ("x", "mark")] {
        let app = Desk {
            place: Place::Below,
            opened: None,
        };
        let mut h = ShellTestHarness::with_viewport(app, 320., 360.);
        h.click_target("list");
        h.dispatch_key_tokens("k");
        let row = h.observe().focused_id;
        assert!(row.starts_with("held:row:"), "{row}");
        let (x, y) = h.assert_overlay_visible().center();
        h.scroll_at(x, y, 0., 260.);
        assert_eq!(h.observe().focused_id, row);
        h.dispatch_key_tokens(keys);
        assert_eq!(
            h.observe().status_msg,
            format!("Press again to {action} · Focus restored")
        );
        assert_eq!(h.read_app(|a| a.opened), None);
        assert_eq!(
            h.observe()
                .selection_counts
                .get("held")
                .copied()
                .unwrap_or(0),
            0
        );
        h.assert_target_visible(&row);
        h.dispatch_key_tokens("enter");
        let opened = h.read_app(|a| a.opened);
        assert_eq!(opened.map(|row| format!("held:row:{row}")), Some(row));
    }
}

#[test]
fn keys_from_a_button_above_a_dialog_table_enter_the_table() {
    for width in [320., 640., 900.] {
        let app = Desk {
            place: Place::Below,
            opened: None,
        };
        let mut h = ShellTestHarness::with_viewport(app, width, 360.);
        h.click_target("list");
        h.dispatch_key_tokens("tab");
        while h.observe().focused_id != "first" {
            h.dispatch_key_tokens("tab");
        }
        h.dispatch_key_tokens("j");
        let id = h.observe().focused_id;
        assert_eq!(id, "held:row:1", "{width}");
        h.assert_target_visible(&id);
        h.dispatch_key_tokens("k");
        assert_eq!(h.observe().focused_id, "first");
    }
}

#[test]
fn a_dialog_shows_the_open_range_of_its_long_table() {
    let app = Desk {
        place: Place::Long,
        opened: None,
    };
    let mut h = ShellTestHarness::with_viewport(app, 700., 630.);
    h.click_target("list");
    h.click_target("held:row:2");
    let range = |h: &mut ShellTestHarness<Desk>| h.region_text("held");
    let first = |h: &mut ShellTestHarness<Desk>| h.target_bounds("held:row:1").y;
    let top = first(&mut h);
    h.dispatch_key_tokens("x v j j");
    assert_eq!(range(&mut h), "held: 2 3 4.");
    let status = h.observe().status_msg;
    let wanted = "Range 3 \u{b7} 1 marked \u{b7} Enter mark \u{b7} Esc cancel";
    assert!(status.starts_with(wanted), "{status}");
    assert_eq!(first(&mut h), top);
    h.dispatch_key_tokens("shift-g");
    assert!(range(&mut h).ends_with(" 300."));
    h.dispatch_key_tokens("escape");
    assert_eq!(range(&mut h), "held: .");
    assert!(!h.observe().status_msg.contains("Range"));
    h.dispatch_key_tokens("v k escape escape");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.region_text("under"), "under: .");
    h.click_target("under:row:3");
    h.dispatch_key_tokens("v j");
    assert_eq!(h.region_text("under"), "under: 3 4.");
}
