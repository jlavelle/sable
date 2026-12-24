#![cfg(feature = "testkit")]

use SableElement as El;
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

const WIDE: &str = "Platform 8 for the 07:18 to Basel SBB. Boarding closes two minutes before departure. \
Use the lift by the ticket hall when the escalator is stopped, and keep the doors clear.\nLast line";

#[derive(Clone)]
struct Train(usize);
impl ModalItem for Train {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("IC {}", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Default)]
enum Shown {
    #[default]
    Page,
    Prose,
    Trains,
}

#[derive(Default)]
struct Board {
    shown: Shown,
    wrap: bool,
    above: bool,
}

#[derive(Clone)]
enum Msg {
    Wrap,
    Dialog,
    Nothing,
}

fn source(id: &str, view: SourceView) -> El {
    El::source(id, WIDE, view, 1.)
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
        let mut keys = LocalKeymap::new();
        keys.bind_shared(SharedAction::Wrap, Msg::Wrap).unwrap();
        keys.bind('d', "Open the dialog", Msg::Dialog).unwrap();
        keys
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Wrap => self.wrap = !self.wrap,
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("notice"),
                CustomModalSpec::new("Notice", Msg::Nothing, |ui| {
                    El::stack(vec![
                        ui.action_button("first", "First", None, Msg::Nothing),
                        source("dialog", SourceView::Pan(0)),
                        ui.dismiss_button("cancel", "Cancel"),
                    ])
                }),
                "first",
            ),
            Msg::Nothing => {}
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let view = if self.wrap {
            SourceView::Wrap
        } else {
            SourceView::Pan(0)
        };
        let body = match self.shown {
            Shown::Page => ui.scroll_area("page", |ui| {
                let mut parts = Vec::new();
                if self.above {
                    parts.push(source("first", view));
                }
                parts.push(ui.action_button("above", "Above", None, Msg::Nothing));
                parts.push(source("notice", view));
                parts.push(ui.action_button("below", "Below", None, Msg::Nothing));
                El::stack(parts)
            }),
            Shown::Prose => {
                let text = "Boarding closes two minutes before departure.\n".repeat(60);
                let prose = ui.scroll_area("prose", |_| {
                    El::stack(vec![
                        El::typeset(TextRole::Body, text),
                        source("inside", SourceView::Pan(0)),
                    ])
                });
                let after = ui.action_button("after", "After", None, Msg::Nothing);
                El::fill_stack(vec![prose, after])
            }
            Shown::Trains => {
                let trains: Vec<_> = (1..=40).map(Train).collect();
                let name = TableColumn::new("train", "Train", Train::search_haystack);
                ui.table(&TableSpec::new("trains", vec![name]), &trains, |_| {
                    Msg::Nothing
                })
            }
        };
        El::padded_fill(body)
    }
}

type Shell = ShellTestHarness<Board>;

fn at(shown: Shown, width: f32, height: f32) -> Shell {
    let app = Board {
        shown,
        ..Board::default()
    };
    Shell::with_viewport(app, width, height)
}

fn across(h: &mut Shell, id: &str) -> f32 {
    h.observe().horizontal_scroll[id].offset_px
}

fn furthest(h: &mut Shell, id: &str) -> f32 {
    h.observe().horizontal_scroll[id].max_offset_px
}

#[test]
fn the_ring_stops_on_a_sideways_bar_and_its_keys_scroll_the_text() {
    let mut h = at(Shown::Page, 400., 520.);
    assert_eq!(h.observe().focused_id, "above");
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "scroll-x:notice");
    h.assert_target_visible("scroll-x:notice");
    let end = furthest(&mut h, "notice");
    h.dispatch_key_tokens("l");
    let step = across(&mut h, "notice");
    assert!(step > 0. && step < end);
    h.dispatch_key_tokens("3 l");
    assert!((across(&mut h, "notice") - 4. * step).abs() < 1.);
    for _ in 0..60 {
        h.repeat_key("l");
    }
    assert_eq!(across(&mut h, "notice"), end);
    h.dispatch_key_tokens("l");
    assert_eq!(h.observe().focused_id, "scroll-x:notice");
    h.dispatch_key_tokens("0");
    assert_eq!(across(&mut h, "notice"), 0.);
    h.dispatch_key_tokens("h $");
    assert_eq!(across(&mut h, "notice"), end);
    assert_eq!(h.observe().focused_id, "scroll-x:notice");
    h.assert_invariants("focus on a sideways bar");
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "below");
    h.dispatch_key_tokens("k k");
    assert_eq!(h.observe().focused_id, "above");
}

#[test]
fn wrapping_the_text_hands_focus_to_a_control_in_view() {
    let mut h = at(Shown::Page, 400., 520.);
    h.dispatch_key_tokens("j , w");
    assert!(!h.has_target("scroll-x:notice"));
    let focused = h.observe().focused_id;
    h.assert_target_visible(&focused);
    h.assert_invariants("the bar went away");
    h.dispatch_key_tokens(", w");
    assert!(h.has_target("scroll-x:notice"));
}

#[test]
fn a_bar_comes_and_goes_with_the_width() {
    let mut h = at(Shown::Page, 400., 520.);
    h.dispatch_key_tokens("j");
    h.resize(2400., 520.);
    assert!(!h.has_target("scroll-x:notice"));
    let focused = h.observe().focused_id;
    h.assert_target_visible(&focused);
    h.resize(400., 520.);
    assert!(h.has_target("scroll-x:notice"));
}

#[test]
fn a_bar_above_every_control_comes_first() {
    let app = Board {
        above: true,
        ..Board::default()
    };
    let mut h = Shell::with_viewport(app, 400., 520.);
    let focused = h.observe().focused_id;
    h.click_target("above");
    h.dispatch_key_tokens("k");
    assert_eq!(h.observe().focused_id, "scroll-x:first", "from {focused}");
}

#[test]
fn coming_back_up_to_a_bar_shows_the_text_it_moves() {
    let mut h = at(Shown::Page, 400., 180.);
    h.dispatch_key_tokens("shift-g");
    h.click_target("below");
    h.dispatch_key_tokens("k");
    assert_eq!(h.observe().focused_id, "scroll-x:notice");
    let (clip, bar) = h.read_shell(|s, _| {
        let book = &s.bounds_book;
        let clip = book.get_clip("clip:content:page").unwrap();
        (clip, book.get("scroll-x:notice").unwrap())
    });
    assert!(bar.y - clip.y > 30., "{bar:?} in {clip:?}");
}

#[test]
fn a_dialog_reaches_its_bar_but_tab_skips_it() {
    let mut h = at(Shown::Page, 400., 520.);
    h.dispatch_key_tokens(", d j");
    assert_eq!(h.observe().focused_id, "scroll-x:dialog");
    h.dispatch_key_tokens("$");
    assert!(across(&mut h, "dialog") > 0.);
    h.assert_invariants("a bar in a dialog");
    h.dispatch_key_tokens("j k k tab");
    assert_eq!(h.observe().focused_id, "cancel");
    for _ in 0..4 {
        h.dispatch_key_tokens("tab");
        assert_ne!(h.observe().focused_id, "scroll-x:dialog");
    }
}

#[test]
fn a_held_key_stops_with_the_text_and_a_new_press_goes_on() {
    let mut h = at(Shown::Prose, 400., 520.);
    assert_eq!(h.observe().focused_id, "scroll:prose");
    for _ in 0..200 {
        h.repeat_key("j");
    }
    let scroll = &h.observe().content_scroll["prose"];
    assert_eq!(scroll.offset_px, scroll.max_offset_px);
    assert_eq!(h.observe().focused_id, "scroll:prose");
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "scroll-x:inside");
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "after");
}

#[test]
fn every_bar_follows_the_pointer_and_stops_at_both_ends() {
    let mut h = at(Shown::Page, 400., 520.);
    let bar = h.target_bounds("scroll-x:notice");
    let end = furthest(&mut h, "notice");
    h.press_at(bar.x + 4., bar.center().1);
    h.drag_to(bar.center().0, bar.center().1 + 90.);
    let middle = across(&mut h, "notice");
    assert!(middle > 0. && middle < end);
    h.drag_to(bar.right() + 500., bar.y);
    assert_eq!(across(&mut h, "notice"), end);
    h.drag_to(-500., bar.y);
    assert_eq!(across(&mut h, "notice"), 0.);
    h.release_at(-500., bar.y);
    h.drag_to(bar.right(), bar.y);
    assert_eq!(across(&mut h, "notice"), 0.);
    assert_eq!(h.observe().focused_id, "above");

    let mut h = at(Shown::Prose, 400., 520.);
    let focused = h.observe().focused_id;
    let area = h.read_shell(|s, _| s.bounds_book.get_clip("clip:content:prose").unwrap());
    let offset = |h: &mut Shell| h.observe().content_scroll["prose"].offset_px;
    let end = h.observe().content_scroll["prose"].max_offset_px;
    let x = h.read_shell(|s, _| s.bounds_book.get("scroll:prose").unwrap().right()) - 3.;
    h.press_at(x, area.y + 4.);
    h.drag_to(x - 90., area.center().1);
    assert!((0.0..end).contains(&offset(&mut h)) && offset(&mut h) > 0.);
    h.drag_to(x, area.bottom() + 500.);
    assert_eq!(offset(&mut h), end);
    h.drag_to(x, -500.);
    assert_eq!(offset(&mut h), 0.);
    h.release_at(x, -500.);
    assert_eq!(h.observe().focused_id, focused);
}

#[test]
fn dragging_a_table_bar_to_the_end_leaves_the_ring_on_a_row_in_view() {
    let mut h = at(Shown::Trains, 400., 360.);
    let rows = h.read_shell(|s, _| s.bounds_book.get_clip("clip:table:trains").unwrap());
    let x = rows.right() + 3.;
    h.press_at(x, rows.y + 4.);
    h.drag_to(x, rows.bottom() + 500.);
    h.release_at(x, rows.bottom() + 500.);
    h.assert_target_visible("trains:row:40");
    h.dispatch_key_tokens("j");
    let focused = h.observe().focused_id;
    h.assert_target_visible(&focused);
    h.assert_invariants("after dragging the bar of a table");
}
