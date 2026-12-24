#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Part(u8);

impl ModalItem for Part {
    type Key = u8;
    fn item_key(&self) -> u8 {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(format!("Part {}", self.0))
    }
    fn search_haystack(&self) -> String {
        format!("part {}", self.0)
    }
}

#[derive(Default)]
struct Parts {
    lines: usize,
    note: String,
    sent: usize,
}

#[derive(Clone)]
enum Msg {
    Open,
    Note(String),
    Ask,
    Send,
    Cancel,
}

impl ModalApp for Parts {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "parts",
            slug: "parts",
            title: "Parts",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Note(note) => self.note = note,
            Msg::Ask => ctx.open_confirmation(
                OverlayId::new("send"),
                ConfirmSpec::new("Send?", "To Maya", "Send", Msg::Send, Msg::Cancel),
            ),
            Msg::Send => self.sent += 1,
            Msg::Open | Msg::Cancel => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let rows: Vec<_> = (1..=9).map(Part).collect();
        let spec = TableSpec::new(
            "parts",
            vec![TableColumn::new("name", "Name", |p: &Part| {
                format!("Part {}", p.0)
            })],
        );
        let table = ui.table(&spec, &rows, |_| Msg::Open);
        let row = ui.current_row("parts").unwrap_or("none").to_owned();
        let mut page = vec![
            ui.vim_field("note", "Note", &self.note, false, Msg::Note),
            ui.keep_editing_button("ask", "Send", Msg::Ask),
            ui.region("current", El::text(format!("Row {row}"))),
        ];
        page.extend((0..self.lines).map(|i| El::text(format!("Line {i}"))));
        page.push(table);
        El::padded_fill(El::fill_stack(page))
    }
}

fn parts(lines: usize, height: f32) -> ShellTestHarness<Parts> {
    let app = Parts {
        lines,
        ..Parts::default()
    };
    ShellTestHarness::with_viewport(app, 320., height)
}

#[test]
fn the_named_row_is_the_focused_row_while_reading() {
    let mut h = parts(0, 520.);
    h.click_target("parts:row:1");
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(h.region_text("current"), "Row 1");
    h.dispatch_key_tokens("escape j j ctrl-t");
    assert_eq!(h.region_text("current"), "Row 3");
}

#[test]
fn scrolling_a_table_leaves_the_text_order_alone() {
    for height in [330., 340., 350., 360., 370., 380.] {
        let mut h = parts(0, height);
        h.click_target("parts:row:1");
        let page = |h: &mut ShellTestHarness<Parts>| {
            let row = h.region_text("current");
            h.screen_text().replacen(&row, "Row", 1)
        };
        let top = page(&mut h);
        for _ in 2..=9 {
            h.dispatch_key_tokens("j");
            assert_eq!(page(&mut h), top, "{height}");
        }
        h.dispatch_key_tokens("ctrl-t ctrl-a");
        assert_eq!(h.observe().mode_badge, "SELECT", "{height}");
        h.dispatch_key_tokens("y");
        assert_eq!(h.clipboard_text(), Some(h.screen_text()));
    }
}

#[test]
fn searching_with_no_room_for_a_row_settles() {
    for lines in 0..9 {
        let mut h = parts(lines, 360.);
        h.dispatch_app_msg(Msg::Open);
        h.dispatch_key_tokens("j j j / p escape : escape");
        assert_eq!(h.observe().mode_kind, "UiNormal", "{lines}");
    }
}

#[test]
fn a_dialog_opened_from_a_field_takes_keys_at_once() {
    let mut h = parts(0, 520.);
    h.click_target("note");
    h.commit_text("Bring a stand");
    h.click_target("ask");
    h.dispatch_key_tokens("l enter");
    h.read_app(|a| {
        assert_eq!(a.note, "Bring a stand");
        assert_eq!(a.sent, 1);
    });
}
