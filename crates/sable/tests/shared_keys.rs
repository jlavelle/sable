#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Crate(usize);
impl ModalItem for Crate {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
    fn search_haystack(&self) -> String {
        format!("Crate {}", self.0)
    }
}

#[derive(Default)]
struct Depot {
    dialog: bool,
    gone: Vec<usize>,
    undone: usize,
    fragile: bool,
    sent: Vec<&'static str>,
}

#[derive(Clone)]
enum Msg {
    Show,
    Open,
    Fragile,
    Remove(Vec<usize>),
    Undo,
    Ask,
    Send(&'static str),
    Focus(&'static str),
    Close,
}

impl Depot {
    fn content(&self, ui: &mut UiFrame<Msg>) -> El {
        let rows: Vec<_> = (1..=20)
            .filter(|n| !self.gone.contains(n))
            .map(Crate)
            .collect();
        let name = TableColumn::new("name", "Name", Crate::search_haystack);
        let table = ui.table(&TableSpec::new("crates", vec![name]), &rows, |_| Msg::Open);
        let fragile = ui.toggle("fragile", "Fragile", self.fragile, Msg::Fragile);
        let send = ui.action_button("send", "Send", None, Msg::Send("van"));
        El::fill_stack(vec![
            El::limited_height(180., table),
            ui.region("options", El::row(vec![fragile])),
            El::card("Carrier", send, None),
        ])
    }
}

impl ModalApp for Depot {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        ["depot", "yard"]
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
        keys.bind('v', "Send by van", Msg::Send("shortcut"))
            .unwrap();
        keys
    }
    fn on_delete_selected(&self, _: &str, keys: &[String]) -> Option<Msg> {
        Some(Msg::Remove(
            keys.iter().map(|k| k.parse().unwrap()).collect(),
        ))
    }
    fn on_undo(&self) -> Option<Msg> {
        Some(Msg::Undo)
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Show => ctx.open_modal(
                OverlayId::new("depot"),
                CustomModalSpec::live("Depot", Msg::Close, Self::content),
                "crates:row:1",
            ),
            Msg::Open => self.sent.push("open"),
            Msg::Fragile => self.fragile = !self.fragile,
            Msg::Remove(keys) => self.gone.extend(keys),
            Msg::Undo => {
                self.gone.pop();
                self.undone += 1;
            }
            Msg::Ask => ctx.open_confirmation(
                OverlayId::new("ask"),
                ConfirmSpec::new(
                    "Send it?",
                    "One crate",
                    "Send",
                    Msg::Send("asked"),
                    Msg::Close,
                ),
            ),
            Msg::Send(by) => self.sent.push(by),
            Msg::Focus(id) => ctx.focus_control(id),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if self.dialog {
            ui.action_button("show", "Show", None, Msg::Show)
        } else {
            El::padded_fill(self.content(ui))
        }
    }
}

fn depot(dialog: bool) -> ShellTestHarness<Depot> {
    let app = Depot {
        dialog,
        ..Depot::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 640., 480.);
    if dialog {
        h.click_target("show");
    } else {
        h.dispatch_app_msg(Msg::Focus("crates:row:1"));
    }
    assert_eq!(h.observe().focused_id, "crates:row:1");
    h
}

#[test]
fn a_page_and_a_dialog_answer_the_same_keys_the_same_way() {
    let (mut page, mut dialog) = (depot(false), depot(true));
    for keys in [
        "shift-g",
        "g g",
        "3 j",
        "2 k",
        "ctrl-d",
        "ctrl-u",
        "end",
        "home",
        "x",
        "4 j x",
        "shift-j",
        "shift-k",
        "z t",
        "v 2 j enter",
        "y y",
        "}",
        "x",
        "enter",
        "}",
        "}",
        "{",
        "{",
        "{",
        "/ 1 7 enter",
        "n",
        "X",
        "u",
        "ctrl-r",
        "] m",
        "d d",
        "u",
        "g g",
        "o",
        "2 escape",
        "h",
        "l",
        "q",
    ] {
        if keys == "q" {
            dialog.dispatch_key_tokens(keys);
            assert!(dialog.observe().overlay_stack.is_empty());
            break;
        }
        page.dispatch_key_tokens(keys);
        dialog.dispatch_key_tokens(keys);
        let (a, b) = (page.observe(), dialog.observe());
        assert_eq!(a.focused_id, b.focused_id, "{keys}");
        assert_eq!(a.selection_counts, b.selection_counts, "{keys}");
        assert_eq!(a.table_scroll_status, b.table_scroll_status, "{keys}");
        assert_eq!(b.overlay_stack, ["depot"], "{keys}");
        let read = |h: &mut ShellTestHarness<Depot>| {
            h.read_app(|a| (a.gone.clone(), a.undone, a.fragile, a.sent.clone()))
        };
        assert_eq!(read(&mut page), read(&mut dialog), "{keys}");
        page.assert_invariants(keys);
        dialog.assert_invariants(keys);
    }
}

#[test]
fn chords_and_counts_reach_the_rows_of_a_dialog() {
    let mut h = depot(true);
    for (keys, row) in [("shift-g", 20), ("g", 20), ("g", 1), ("3 j", 4)] {
        h.dispatch_key_tokens(keys);
        assert_eq!(
            h.observe().focused_id,
            format!("crates:row:{row}"),
            "{keys}"
        );
        h.assert_target_visible(&format!("crates:row:{row}"));
    }
}

#[test]
fn sections_stop_at_both_ends() {
    let mut h = depot(false);
    h.dispatch_key_tokens("3 j");
    for (keys, target) in [
        ("}", "fragile"),
        ("}", "send"),
        ("}", "send"),
        ("{", "fragile"),
        ("{", "crates:row:1"),
        ("{", "crates:row:1"),
        ("2 }", "send"),
        ("9 {", "crates:row:1"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, target, "{keys}");
    }
}

#[test]
fn a_dialog_menu_leaves_out_what_the_dialog_covers() {
    for keys in [
        "space 2",
        "space tab",
        "space w m",
        "space m v",
        ", v",
        "g t",
    ] {
        let mut h = depot(true);
        h.dispatch_app_msg(Msg::Focus("fragile"));
        h.dispatch_key_tokens(keys);
        let o = h.observe();
        assert_eq!(o.overlay_stack, ["depot"], "{keys}");
        assert_eq!(
            (o.screen_id.as_str(), o.focused_id.as_str()),
            ("depot", "fragile")
        );
        h.read_app(|a| assert!(a.sent.is_empty(), "{keys}"));
    }
}

#[test]
fn undo_in_a_dialog_never_reaches_the_page_below() {
    let mut h = depot(true);
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.undone), 0);
    h.dispatch_key_tokens("d d u");
    assert_eq!(h.read_app(|a| a.undone), 1);
    h.dispatch_key_tokens("d d");
    h.dispatch_app_msg(Msg::Ask);
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.undone), 1);
}

#[test]
fn space_over_a_decision_opens_the_menu_and_decides_nothing() {
    let mut h = depot(false);
    h.dispatch_app_msg(Msg::Ask);
    h.dispatch_app_msg(Msg::Focus("confirm:accept"));
    h.dispatch_key_tokens("space");
    assert_eq!(h.observe().overlay_stack, ["ask"]);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().overlay_stack, ["ask"]);
    assert_eq!(h.observe().focused_id, "confirm:accept");
    h.read_app(|a| assert!(a.sent.is_empty()));
    let theme = h.observe().theme;
    h.dispatch_key_tokens("space t t");
    assert_ne!(h.observe().theme, theme);
    assert_eq!(h.observe().overlay_stack, ["ask"]);
}

#[test]
fn the_bar_names_the_keys_of_the_focused_control() {
    for dialog in [false, true] {
        let mut h = depot(dialog);
        for (target, keys) in [
            ("crates:row:1", "Enter or o open"),
            ("fragile", "Enter or x switch"),
            ("send", "Enter press"),
        ] {
            h.dispatch_app_msg(Msg::Focus(target));
            let status = h.observe().status_msg;
            assert!(status.starts_with(keys), "{target}: {status}");
            assert_eq!(status.contains("Esc close"), dialog, "{status}");
        }
    }
}

struct Sheet(bool);
impl ModalApp for Sheet {
    type Screen = &'static str;
    type Msg = bool;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![Depot::default().screens().remove(0)]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<bool> {
        LocalKeymap::new()
    }
    fn update(&mut self, show: bool, ctx: &mut ShellCtx<Self::Screen, bool>) {
        if !show {
            return ctx.focus_control("middle");
        }
        ctx.open_modal(
            OverlayId::new("sheet"),
            CustomModalSpec::new("Sheet", false, |ui| {
                El::fill_stack(vec![ui.scroll_area("sheet", Self::lines)])
            }),
            "middle",
        );
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<bool>) -> El {
        if self.0 {
            ui.action_button("show", "Show", None, true)
        } else {
            El::padded_fill(El::fill_stack(vec![ui.scroll_area("sheet", Self::lines)]))
        }
    }
}

impl Sheet {
    fn lines(ui: &mut UiFrame<bool>) -> El {
        let long = || El::text("Keep this side up. ".repeat(80));
        El::stack(vec![
            long(),
            ui.action_button("middle", "Middle", None, false),
            long(),
        ])
    }
}

#[test]
fn scrolling_keeps_the_focus_while_it_stays_in_view() {
    for dialog in [false, true] {
        let mut h = ShellTestHarness::with_viewport(Sheet(dialog), 640., 400.);
        if dialog {
            h.click_target("show");
        }
        h.dispatch_app_msg(false);
        let at = |h: &mut ShellTestHarness<Sheet>| h.observe().content_scroll["sheet"].offset_px;
        let start = at(&mut h);
        for (keys, down) in [("shift-j", true), ("shift-k", false)] {
            let before = at(&mut h);
            h.dispatch_key_tokens(keys);
            assert_eq!(at(&mut h) > before, down, "{keys} dialog={dialog}");
            assert_eq!(h.observe().focused_id, "middle");
            h.assert_target_visible("middle");
        }
        assert_eq!(at(&mut h), start);
    }
}
