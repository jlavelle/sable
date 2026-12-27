#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
enum Msg {
    Follow(&'static str),
    Press,
}

#[derive(Default)]
struct Notice(Vec<&'static str>);

const SECOND: &str = "the replacement bus timetable for every stop between Olten and Basel";

impl ModalApp for Notice {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "notice",
            slug: "notice",
            title: "Notice",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, _: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Follow(link) => self.0.push(link),
            Msg::Press => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let plain = |text: &str| TextSpan::new(SpanStyle::Plain, text).into();
        let above = ui.action_button("above", "Above", None, Msg::Press);
        let paragraph = ui.link_paragraph(
            "notice",
            TypeStyle::new(TextRole::Body),
            vec![
                plain("Trains are late. Read "),
                ParagraphSpan::link("why", "the reason", Msg::Follow("why")),
                plain(" or see "),
                ParagraphSpan::link("bus", SECOND, Msg::Follow("bus")),
                plain(". Staff can help."),
            ],
        );
        let below = ui.action_button("below", "Below", None, Msg::Press);
        El::padded(El::stack(vec![above, paragraph, below]))
    }
}

fn notice() -> ShellTestHarness<Notice> {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "notice:why");
    h
}

fn follow(h: &mut ShellTestHarness<Notice>, steps: &[(&str, &str)]) {
    for (keys, stop) in steps {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, *stop, "{keys}");
        h.assert_invariants(keys);
    }
}

#[test]
fn a_paragraph_with_links_begins_where_its_neighbors_do() {
    let mut h = notice();
    let wrapped = h.target_bounds("notice:bus");
    let button = h.target_bounds("above");
    assert!((wrapped.x - button.x).abs() <= 1., "{wrapped:?} {button:?}");
}

#[test]
fn each_link_takes_focus_and_is_followed_by_itself() {
    let mut h = notice();
    let first = h.observe().focused_bounds.unwrap();
    assert!(first.w < 100., "{first:?}");
    h.dispatch_key_tokens("w");
    assert_eq!(h.observe().focused_id, "notice:bus");
    let second = h.observe().focused_bounds.unwrap();
    assert!(second.h > first.h * 1.5, "{second:?}");
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.0, ["bus"]));
    h.dispatch_key_tokens("b enter");
    h.read_app(|a| assert_eq!(a.0, ["bus", "why"]));
}

#[test]
fn sideways_keys_step_between_links_and_vertical_keys_leave_the_paragraph() {
    let mut h = notice();
    follow(
        &mut h,
        &[
            ("l", "notice:bus"),
            ("h", "notice:why"),
            ("$", "notice:bus"),
            ("w", "notice:bus"),
            ("0", "notice:why"),
            ("j", "below"),
            ("k", "notice:bus"),
            ("k", "above"),
            ("j", "notice:why"),
            ("j", "below"),
        ],
    );
}

#[test]
fn copying_takes_the_text_of_the_link() {
    let mut h = notice();
    h.dispatch_key_tokens("w y y");
    assert_eq!(h.clipboard_text().as_deref(), Some(SECOND));
}

#[test]
fn each_link_has_a_label_that_goes_to_it() {
    for link in ["why", "bus"] {
        let mut h = notice();
        h.dispatch_key_tokens("f");
        assert!(!h.observe().active_hints.contains_key("notice"));
        let keys = h.hint_keys_for(&format!("notice:{link}")).unwrap();
        h.dispatch_key_tokens(&keys);
        assert_eq!(h.observe().focused_id, format!("notice:{link}"));
        h.read_app(|a| assert_eq!(a.0, [link]));
    }
}

#[test]
fn only_the_link_under_the_pointer_is_followed() {
    let mut h = notice();
    let first = h.target_bounds("notice:why");
    h.click_at(first.x - 30., first.y + first.h / 2.);
    h.read_app(|a| assert!(a.0.is_empty()));
    h.click_target("notice:why");
    h.read_app(|a| assert_eq!(a.0, ["why"]));
    let wrapped = h.target_bounds("notice:bus");
    h.click_at(wrapped.x + 20., wrapped.bottom() - 6.);
    assert_eq!(h.observe().focused_id, "notice:bus");
    h.read_app(|a| assert_eq!(a.0, ["why", "bus"]));
}
