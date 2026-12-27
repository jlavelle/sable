#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

/// A page with one button at each end.
#[derive(Default)]
struct Page {
    log: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    Top,
    End,
    Which,
    Nothing,
}

impl ModalApp for Page {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "page",
            slug: "page",
            title: "Page",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('c', "Which", Msg::Which).unwrap();
        keys.bind('t', "Top", Msg::Top).unwrap();
        keys.bind('e', "End", Msg::End).unwrap();
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Top => ctx.scroll_to_top("page"),
            Msg::End => ctx.scroll_to_end("page"),
            Msg::Which => self.log.push(ctx.focused_id().to_owned()),
            Msg::Nothing => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        ui.scroll_area("page", |ui| {
            let [first, last] = [("first", "First"), ("last", "Last")]
                .map(|(id, label)| ui.action_button(id, label, None, Msg::Nothing));
            El::stack(vec![first, El::text("More\n".repeat(80)), last])
        })
    }
}

#[test]
fn a_page_does_not_move_under_a_key_that_waits() {
    for (from, ask, away) in [("first", Msg::End, "last"), ("last", Msg::Top, "first")] {
        let mut h = ShellTestHarness::with_viewport(Page::default(), 700., 400.);
        h.dispatch_key_tokens(if from == "last" { "shift-g" } else { "g g" });
        assert_eq!(h.observe().focused_id, from);
        h.dispatch_key_tokens(",");
        h.dispatch_app_msg(ask.clone());
        h.dispatch_key_tokens("c");
        assert_eq!(h.read_app(|app| app.log.clone()), [from]);
        // Its own command does move it.
        h.dispatch_key_tokens(if from == "last" { ", t" } else { ", e" });
        assert_eq!(h.observe().focused_id, away);
        h.assert_target_visible(away);
    }
}
