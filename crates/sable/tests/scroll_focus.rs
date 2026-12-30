#![cfg(feature = "testkit")]

use sable::prelude::*;
use sable::testkit::ShellTestHarness;

#[derive(Clone)]
struct Row {
    id: usize,
    name: String,
}

impl ModalItem for Row {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.id
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.name.clone())
    }
    fn search_haystack(&self) -> String {
        self.name.clone()
    }
}

#[derive(Clone, Copy)]
enum Mode {
    List,
    Table,
    Empty,
    Short,
    Nested,
}

struct ScrollApp {
    mode: Mode,
    rows: Vec<Row>,
}

impl ScrollApp {
    fn new(mode: Mode, count: usize) -> Self {
        let rows = (0..count)
            .map(|id| Row {
                id,
                name: format!("Row {id:02}"),
            })
            .collect();
        Self { mode, rows }
    }
}

impl ModalApp for ScrollApp {
    type Screen = &'static str;
    type Msg = ();

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "scroll",
            slug: "scroll",
            title: "Scroll",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
        LocalKeymap::new()
    }

    fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {}

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<'_, ()>) -> SableElement {
        match self.mode {
            Mode::List | Mode::Empty | Mode::Short => {
                let list = ui.scroll_area("items", |ui| {
                    let buttons: Vec<_> = self
                        .rows
                        .iter()
                        .map(|r| {
                            ui.action_button(format!("item:{:02}", r.id), r.name.clone(), None, ())
                        })
                        .collect();
                    if buttons.is_empty() {
                        SableElement::text("No items")
                    } else {
                        SableElement::stack(buttons)
                    }
                });
                SableElement::padded_fill(SableElement::fill_stack(vec![list]))
            }
            Mode::Table => {
                let cols = vec![TableColumn::new("name", "Name", |r: &Row| r.name.clone())];
                let table = ui.table(&TableSpec::new("rows", cols), &self.rows, |_| ());
                SableElement::padded_fill(SableElement::fill_stack(vec![table]))
            }
            Mode::Nested => {
                let outer = ui.scroll_area("outer", |ui| {
                    let inner = ui.scroll_area("inner", |ui| {
                        let buttons = self
                            .rows
                            .iter()
                            .map(|r| {
                                ui.action_button(
                                    format!("item:{:02}", r.id),
                                    r.name.clone(),
                                    None,
                                    (),
                                )
                            })
                            .collect();
                        SableElement::stack(buttons)
                    });
                    SableElement::stack(vec![
                        SableElement::limited_height(140., inner),
                        SableElement::text("Below inner list"),
                        SableElement::limited_height(240., SableElement::text("Tail padding")),
                    ])
                });
                SableElement::padded_fill(SableElement::fill_stack(vec![outer]))
            }
        }
    }
}

#[test]
fn wheel_ctrl_ey_and_jk_preserve_focus_and_surface_edge_pill() {
    for (mode, expected_first, expected_last) in [
        (Mode::List, "item:00", "item:24"),
        (Mode::Table, "rows:row:0", "rows:row:24"),
    ] {
        let mut h = ShellTestHarness::with_viewport(ScrollApp::new(mode, 25), 480., 240.);
        assert_eq!(h.observe().focused_id, expected_first);

        let r = h.target_bounds(expected_first);
        let (x, y) = (r.x + 20., r.y + 40.);

        for step in ["wheel", "ctrl-e", "shift-j"] {
            match step {
                "wheel" => h.scroll_at(x, y, 0., -300.),
                key => h.dispatch_key_tokens(key),
            }
            let obs = h.observe();
            assert_eq!(obs.focused_id, expected_first, "{step} must preserve focus");
            assert_eq!(
                obs.status_msg, "↑ Focus above · zz to return",
                "{step} must show above edge pill"
            );
            h.assert_invariants(step);
        }

        h.dispatch_key_tokens("shift-g");
        assert_eq!(h.observe().focused_id, expected_last);
        assert_ne!(h.observe().status_msg, "↑ Focus above · zz to return");

        for step in ["wheel", "ctrl-y", "shift-k"] {
            match step {
                "wheel" => h.scroll_at(x, y, 0., 300.),
                key => h.dispatch_key_tokens(key),
            }
            let obs = h.observe();
            assert_eq!(obs.focused_id, expected_last, "{step} must preserve focus");
            assert_eq!(
                obs.status_msg, "↓ Focus below · zz to return",
                "{step} must show below edge pill"
            );
            h.assert_invariants(step);
        }
    }
}

#[test]
fn offscreen_focus_jk_steps_from_actual_focus_and_zz_returns() {
    for (mode, first, second) in [
        (Mode::List, "item:00", "item:01"),
        (Mode::Table, "rows:row:0", "rows:row:1"),
    ] {
        let mut h = ShellTestHarness::with_viewport(ScrollApp::new(mode, 25), 480., 240.);
        assert_eq!(h.observe().focused_id, first);

        // Scroll far below so the focused item is hidden above.
        h.dispatch_key_tokens("shift-j shift-j shift-j shift-j shift-j");
        assert_eq!(h.observe().focused_id, first);
        assert_eq!(h.observe().status_msg, "↑ Focus above · zz to return");

        // zz returns viewport to the original focused item without moving focus.
        h.dispatch_key_tokens("z z");
        assert_eq!(h.observe().focused_id, first);
        h.assert_target_visible(first);
        assert_ne!(h.observe().status_msg, "↑ Focus above · zz to return");
        h.assert_invariants("after-zz");

        // Scroll away again, then press j: must step one row from actual focus and reveal it.
        h.dispatch_key_tokens("shift-j shift-j shift-j shift-j shift-j");
        assert_eq!(h.observe().focused_id, first);
        h.dispatch_key_tokens("j");
        assert_eq!(h.observe().focused_id, second);
        h.assert_target_visible(second);
        assert_ne!(h.observe().status_msg, "↑ Focus above · zz to return");
        h.assert_invariants("after-j-reveal");
    }
}

#[test]
fn page_scroll_keys_still_move_focus() {
    for (mode, first) in [(Mode::List, "item:00"), (Mode::Table, "rows:row:0")] {
        let mut h = ShellTestHarness::with_viewport(ScrollApp::new(mode, 30), 480., 240.);
        assert_eq!(h.observe().focused_id, first);

        h.dispatch_key_tokens("ctrl-d ctrl-d");
        let after_d = h.observe().focused_id;
        assert_ne!(after_d, first, "ctrl-d must move focus");
        h.assert_target_visible(&after_d);
        h.assert_invariants("ctrl-d");

        h.dispatch_key_tokens("ctrl-u ctrl-u");
        let after_u = h.observe().focused_id;
        assert_ne!(after_u, after_d, "ctrl-u must move focus");
        h.assert_target_visible(&after_u);
        h.assert_invariants("ctrl-u");

        h.dispatch_key_tokens("ctrl-f ctrl-f");
        let after_f = h.observe().focused_id;
        assert_ne!(after_f, after_u, "ctrl-f must move focus");
        h.assert_target_visible(&after_f);
        h.assert_invariants("ctrl-f");

        h.dispatch_key_tokens("ctrl-b ctrl-b");
        let after_b = h.observe().focused_id;
        assert_ne!(after_b, after_f, "ctrl-b must move focus");
        h.assert_target_visible(&after_b);
        h.assert_invariants("ctrl-b");

        h.dispatch_key_tokens("pagedown pagedown");
        let after_pd = h.observe().focused_id;
        assert_ne!(after_pd, after_b, "pagedown must move focus");
        h.assert_target_visible(&after_pd);
        h.assert_invariants("pagedown");

        h.dispatch_key_tokens("pageup pageup");
        let after_pu = h.observe().focused_id;
        assert_ne!(after_pu, after_pd, "pageup must move focus");
        h.assert_target_visible(&after_pu);
        h.assert_invariants("pageup");
    }
}

#[test]
fn empty_short_nested_and_resize_keep_scroll_focus_clean() {
    let mut empty = ShellTestHarness::with_viewport(ScrollApp::new(Mode::Empty, 0), 480., 240.);
    empty.dispatch_key_tokens("shift-j ctrl-e");
    assert!(!empty.observe().status_msg.contains("Focus above"));
    assert!(!empty.observe().status_msg.contains("Focus below"));
    empty.assert_invariants("empty");

    let mut short = ShellTestHarness::with_viewport(ScrollApp::new(Mode::Short, 2), 480., 240.);
    short.dispatch_key_tokens("shift-j ctrl-e");
    assert_eq!(short.observe().focused_id, "item:00");
    assert!(!short.observe().status_msg.contains("Focus above"));
    short.assert_invariants("short");

    let mut nested = ShellTestHarness::with_viewport(ScrollApp::new(Mode::Nested, 25), 480., 360.);
    assert_eq!(nested.observe().focused_id, "item:00");
    nested.dispatch_key_tokens("shift-j shift-j shift-j shift-j shift-j");
    assert_eq!(nested.observe().focused_id, "item:00");
    assert_eq!(nested.observe().status_msg, "↑ Focus above · zz to return");
    nested.assert_invariants("nested-scrolled");

    // Resizing a viewport-filling list taller until focused item fits clears the edge pill.
    let mut resizable = ShellTestHarness::with_viewport(ScrollApp::new(Mode::List, 20), 480., 240.);
    assert_eq!(resizable.observe().focused_id, "item:00");
    resizable.dispatch_key_tokens("shift-j shift-j shift-j shift-j shift-j");
    assert_eq!(
        resizable.observe().status_msg,
        "↑ Focus above · zz to return"
    );
    resizable.resize(480., 1200.);
    assert_eq!(resizable.observe().focused_id, "item:00");
    assert_ne!(
        resizable.observe().status_msg,
        "↑ Focus above · zz to return"
    );
    resizable.assert_invariants("resized-tall");

    // Virtualized table (>64 rows) keeps focus mounted, surfaces the edge pill,
    // and returns on zz or steps cleanly on j from the actual focused row.
    let mut virt = ShellTestHarness::with_viewport(ScrollApp::new(Mode::Table, 100), 480., 240.);
    assert_eq!(virt.observe().focused_id, "rows:row:0");
    let r = virt.target_bounds("rows:row:0");
    virt.scroll_at(r.x + 20., r.y + 40., 0., -800.);
    assert_eq!(virt.observe().focused_id, "rows:row:0");
    assert_eq!(virt.observe().status_msg, "↑ Focus above · zz to return");
    virt.assert_invariants("virt-scrolled");
    virt.dispatch_key_tokens("z z");
    assert_eq!(virt.observe().focused_id, "rows:row:0");
    virt.assert_target_visible("rows:row:0");
    virt.scroll_at(r.x + 20., r.y + 40., 0., -800.);
    virt.dispatch_key_tokens("j");
    assert_eq!(virt.observe().focused_id, "rows:row:1");
    virt.assert_target_visible("rows:row:1");
    virt.assert_invariants("virt-stepped");
}
