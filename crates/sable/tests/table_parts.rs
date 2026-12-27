#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone, PartialEq)]
struct Trip {
    id: &'static str,
    gate: String,
}

impl ModalItem for Trip {
    type Key = &'static str;
    fn item_key(&self) -> Self::Key {
        self.id
    }
    fn search_haystack(&self) -> String {
        self.id.into()
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::inline(format!("{} at {}", self.id, self.gate))
    }
}

#[derive(Clone)]
enum Msg {
    Open(&'static str),
    Gate(&'static str, String),
    Drop(&'static str),
    Rows(Vec<Trip>),
    Dialog,
    Focus(&'static str),
    Close,
}

struct Trips {
    rows: Vec<Trip>,
    boxes: bool,
    dialog: bool,
    opened: Vec<&'static str>,
}

impl Trips {
    fn table(&self, ui: &mut UiFrame<Msg>) -> El {
        let spec = TableSpec::new(
            "trips",
            vec![
                TableColumn::new("id", "Trip", |t: &Trip| t.id.into()).width(80.),
                TableColumn::new("gate", "Gate", |t: &Trip| t.gate.clone())
                    .sortable(|a, b| a.gate.cmp(&b.gate))
                    .editable(|t| t.gate.clone(), |t, next| Msg::Gate(t.id, next)),
            ],
        );
        let options = TableOptions {
            checkboxes: self.boxes,
            ..Default::default()
        };
        let table = ui.table_with_options(&spec, &self.rows, options, |t| Msg::Open(t.id));
        El::row(vec![
            El::limited_height(200., table),
            ui.action_button("beside", "Beside", None, Msg::Close),
        ])
    }
}

impl ModalApp for Trips {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "trips",
            slug: "trips",
            title: "Trips",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Open(id) => self.opened.push(id),
            Msg::Gate(id, gate) => {
                self.rows.iter_mut().find(|t| t.id == id).unwrap().gate = gate;
            }
            Msg::Rows(rows) => self.rows = rows,
            Msg::Drop(id) => self.rows.retain(|t| t.id != id),
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("trips"),
                CustomModalSpec::live("Trips", Msg::Close, |app: &Self, ui| app.table(ui)),
                "trips:check:a",
            ),
            Msg::Focus(id) => ctx.focus_control(id),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if self.dialog {
            ui.action_button("open", "Open", None, Msg::Dialog)
        } else {
            self.table(ui)
        }
    }
}

fn trips(boxes: bool, dialog: bool) -> ShellTestHarness<Trips> {
    let rows = [("a", "3"), ("b", "1"), ("c", "2")];
    let app = Trips {
        rows: rows
            .map(|(id, gate)| Trip {
                id,
                gate: gate.into(),
            })
            .into(),
        boxes,
        dialog,
        opened: Vec::new(),
    };
    let mut h = ShellTestHarness::with_viewport(app, 640., 480.);
    if dialog {
        h.click_target("open");
    }
    h
}

fn walk(h: &mut ShellTestHarness<Trips>, steps: &[(&str, &str)]) {
    for (keys, stop) in steps {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, *stop, "{keys}");
        h.assert_invariants(keys);
    }
}

#[test]
fn a_page_and_a_dialog_step_through_the_same_parts() {
    for dialog in [false, true] {
        let mut h = trips(true, dialog);
        walk(
            &mut h,
            &[
                ("0", "trips:check:a"),
                ("w", "trips:row:a"),
                ("w", "trips:cell:a:id"),
                ("j", "trips:cell:b:id"),
                ("2 w", "trips:check:c"),
                ("b", "trips:cell:b:gate"),
                ("k", "trips:cell:a:gate"),
                ("escape", "trips:check:a"),
                ("shift-g", "trips:check:c"),
                ("$", "trips:cell:c:gate"),
                ("w", "trips:cell:c:gate"),
                ("g g", "trips:cell:a:gate"),
                ("9 9 b", "trips:check:a"),
            ],
        );
    }
}

#[test]
fn a_long_table_keeps_its_parts_and_its_editor() {
    for dialog in [false, true] {
        let mut h = trips(true, dialog);
        let rows = (0..300).map(|n| Trip {
            id: Box::leak(format!("t{n}").into_boxed_str()),
            gate: (n % 7).to_string(),
        });
        h.dispatch_app_msg(Msg::Rows(rows.collect()));
        walk(
            &mut h,
            &[
                ("g g 0", "trips:check:t0"),
                ("2 w", "trips:cell:t0:id"),
                ("9 0 j", "trips:cell:t90:id"),
                ("w", "trips:cell:t90:gate"),
                ("shift-g", "trips:cell:t299:gate"),
                ("w", "trips:cell:t299:gate"),
                ("g g", "trips:cell:t0:gate"),
                ("ctrl-d", "trips:cell:t6:gate"),
            ],
        );
        h.dispatch_app_msg(Msg::Focus("trips:cell:t200:gate"));
        assert_eq!(h.observe().focused_id, "trips:cell:t200:gate");
        h.assert_target_visible("trips:cell:t200:gate");
        h.dispatch_key_tokens("y y");
        assert_eq!(h.clipboard_text().as_deref(), Some("4"));

        h.dispatch_key_tokens("enter");
        h.simulate_input("9");
        let at = h.target_bounds("trips:row:t200");
        (0..30).for_each(|_| h.scroll_at(at.x + 50., at.y, 0., 90.));
        h.dispatch_key_tokens("enter");
        let gate = h.read_app(|app| app.rows[200].gate.clone());
        assert!(gate.contains('9'), "{gate}");

        h.click_target("trips:col:gate");
        h.click_target("trips:row:t291");
        walk(
            &mut h,
            &[
                ("g g 0", "trips:check:t0"),
                ("4 2 j", "trips:check:t294"),
                ("j", "trips:check:t1"),
                ("k", "trips:check:t294"),
            ],
        );
    }
}

#[test]
fn a_table_without_boxes_starts_on_the_row() {
    let mut h = trips(false, false);
    walk(
        &mut h,
        &[
            ("g g", "trips:row:a"),
            ("w", "trips:cell:a:id"),
            ("escape", "trips:row:a"),
            ("b", "trips:row:a"),
        ],
    );
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.opened, ["a"]));
}

#[test]
fn moving_sideways_leaves_the_table_from_any_part() {
    for start in ["trips:check:a", "trips:row:a", "trips:cell:a:id"] {
        let mut h = trips(true, false);
        h.dispatch_app_msg(Msg::Focus(start));
        walk(&mut h, &[("l", "beside"), ("h", "trips:check:b")]);
    }
}

#[test]
fn a_cell_opens_the_row_unless_it_can_be_edited() {
    let mut h = trips(true, false);
    h.dispatch_app_msg(Msg::Focus("trips:cell:b:id"));
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.opened, ["b"]));
    for (keys, text) in [("w enter", "1x"), ("a", "1xx"), ("i", "1xxx")] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().mode_badge, "CELL·INSERT", "{keys}");
        assert!(h.observe().focused_bounds.is_some(), "{keys}");
        h.assert_invariants(keys);
        h.dispatch_key_tokens("x enter");
        assert_eq!(h.observe().focused_id, "trips:cell:b:gate");
        h.read_app(|a| assert_eq!(a.rows[1].gate, text));
    }
    h.dispatch_key_tokens("o");
    h.read_app(|a| assert_eq!(a.opened, ["b", "b"]));
}

#[test]
fn a_finished_edit_returns_to_the_cell_and_then_the_row() {
    let mut h = trips(true, false);
    h.dispatch_app_msg(Msg::Focus("trips:cell:b:gate"));
    walk(
        &mut h,
        &[
            ("e shift-a !", "trips:cell:b:gate"),
            ("escape enter", "trips:cell:b:gate"),
            ("escape", "trips:check:b"),
        ],
    );
    h.read_app(|a| assert_eq!(a.rows[1].gate, "1!"));
    h.dispatch_key_tokens("f");
    assert!(h.observe().active_hints.contains_key("trips:check:b"));
}

#[test]
fn copy_and_sort_follow_the_focused_cell() {
    let mut h = trips(true, false);
    h.dispatch_app_msg(Msg::Focus("trips:cell:c:gate"));
    h.dispatch_key_tokens("y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("2"));
    walk(
        &mut h,
        &[("s", "trips:cell:c:gate"), ("k", "trips:cell:b:gate")],
    );
    h.dispatch_key_tokens("escape y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("b at 1"));
}

#[test]
fn c_does_nothing_on_a_row() {
    let mut h = trips(true, false);
    walk(&mut h, &[("g g", "trips:check:a"), ("c", "trips:check:a")]);
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn a_removed_row_leaves_the_ring_on_the_same_part_of_its_neighbor() {
    for (from, to) in [
        ("trips:check:b", "trips:check:c"),
        ("trips:row:b", "trips:row:c"),
        ("trips:cell:b:gate", "trips:cell:c:gate"),
    ] {
        let mut h = trips(true, false);
        h.dispatch_app_msg(Msg::Focus(from));
        h.dispatch_app_msg(Msg::Drop("b"));
        assert_eq!(h.observe().focused_id, to);
        h.assert_invariants(from);
    }
}
