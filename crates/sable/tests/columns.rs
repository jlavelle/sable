#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

const LONG: &str = "Brakes bite before the lever reaches the bar";

#[derive(Default)]
struct Bench;

impl ModalApp for Bench {
    type Screen = &'static str;
    type Msg = ();
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        let screen = |id| ScreenSpec {
            id,
            slug: id,
            title: id,
            has_sidebar: false,
            default_bottom_open: false,
        };
        vec![screen("bench"), screen("checks")]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
        LocalKeymap::new()
    }
    fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {}
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<()>) -> El {
        if screen == "checks" {
            return El::padded_fill(El::stack(vec![
                ui.toggle("short", "Brakes", true, ()),
                ui.toggle("long", LONG, true, ()),
                El::row(vec![ui.toggle("row", LONG, true, ())]),
                ui.radio_group("pick", "Pick", "a", &[("a", "Brakes"), ("b", LONG)], |_| ()),
            ]));
        }
        let tickets = ui.focus_column("tickets", |ui| {
            El::stack(vec![ui.action_button("send", "Send", None, ())])
        });
        let log = ui.focus_column("log", |ui| {
            ui.scroll_area("log", |_| {
                El::stack((0..80).map(|n| El::text(format!("Line {n}"))).collect())
            })
        });
        El::padded_fill(El::fill_row(vec![
            El::fill_stack(vec![tickets]),
            El::fill_stack(vec![log]),
        ]))
    }
}

#[test]
fn keys_in_one_column_leave_the_log_beside_it_alone() {
    let mut h = ShellTestHarness::with_viewport(Bench, 900., 630.);
    let offset = |h: &mut ShellTestHarness<Bench>| h.observe().content_scroll["log"].offset_px;
    for keys in ["shift-g", "ctrl-d", "ctrl-f", "shift-j", "g g"] {
        h.click_target("send");
        h.dispatch_key_tokens(keys);
        assert_eq!(offset(&mut h), 0., "{keys}");
        assert_eq!(h.observe().focused_id, "send");
    }
    h.dispatch_key_tokens("l");
    h.dispatch_key_tokens("shift-g");
    assert!(offset(&mut h) > 0.);
}

#[test]
fn a_long_option_wraps_instead_of_losing_its_end() {
    let mut h = ShellTestHarness::with_viewport(Bench, 280., 420.);
    h.dispatch_key_tokens("space 2");
    for (short, long) in [("short", "long"), ("short", "row"), ("pick:a", "pick:b")] {
        let (short, long) = (h.target_bounds(short), h.target_bounds(long));
        assert!(long.right() <= 280., "{long:?}");
        assert!(long.h > short.h * 1.4, "{long:?} {short:?}");
    }
}
