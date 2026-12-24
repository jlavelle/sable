use super::*;
use crate::{
    framework::{BarCommand, LocalKeymap},
    testkit::ShellTestHarness,
};

struct Stops(Vec<&'static str>);

impl ModalApp for Stops {
    type Screen = &'static str;
    type Msg = ();

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "stops",
            slug: "stops",
            title: "Stops",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
        LocalKeymap::new()
    }
    fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {}
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<()>) -> SableElement {
        let commands = ["Print", "Export", "Archive", "Duplicate", "Weigh all"]
            .map(|name| BarCommand::new(name, name, ()));
        let mut rows = vec![ui.command_bar("more", commands)];
        rows.extend(
            self.0
                .iter()
                .map(|name| ui.action_button(*name, *name, None, ())),
        );
        SableElement::stack(rows)
    }
}

#[test]
fn highlights_change_when_the_last_literal_match_disappears() {
    let mut h =
        ShellTestHarness::with_viewport(Stops(vec!["Basel", "Bsl depot", "Chur"]), 400., 520.);
    h.dispatch_key_tokens("/ b s l enter");
    assert_eq!(h.observe().focused_id, "Bsl depot");
    // Losing the focused control would repaint anyway.
    h.click_target("Chur");
    h.update_shell(|s, cx| {
        assert_eq!(s.search_match, SearchMatch::Contains);
        s.app.0.remove(1);
        cx.notify();
    });
    h.update_shell(|s, _| assert_eq!(s.search_match, SearchMatch::Fuzzy));
    h.dispatch_key_tokens("n");
    assert_eq!(h.observe().focused_id, "Basel");
}

#[test]
fn an_empty_search_keeps_the_previous_query_for_n() {
    let mut h = ShellTestHarness::with_viewport(Stops(vec!["Basel", "Chur"]), 400., 520.);
    h.dispatch_key_tokens("/ c h u r enter k / enter n");
    assert_eq!(h.observe().focused_id, "Chur");
}

#[test]
fn a_query_finds_the_same_command_at_every_width() {
    for (width, focus) in [(900., "Weigh all"), (320., "Clover")] {
        let mut h = ShellTestHarness::with_viewport(Stops(vec!["Clover", "Apollo"]), width, 520.);
        h.click_target("Clover");
        h.dispatch_key_tokens("/ a l l");
        assert_eq!(h.observe().focused_id, focus);
        if width < 900. {
            assert_eq!(h.observe().status_msg, "In More · Weigh all");
        }
    }
}

#[test]
fn n_continues_from_the_current_control() {
    let mut h = ShellTestHarness::with_viewport(
        Stops(vec!["Bern 1", "Chur", "Bern 2", "Olten", "Bern 3"]),
        400.,
        520.,
    );
    h.dispatch_key_tokens("/ b e r n enter");
    h.click_target("Chur");
    h.dispatch_key_tokens("n");
    assert_eq!(h.observe().focused_id, "Bern 2");
    h.click_target("Olten");
    h.dispatch_key_tokens("shift-n");
    assert_eq!(h.observe().focused_id, "Bern 2");
}

struct Note(String);

impl ModalApp for Note {
    type Screen = &'static str;
    type Msg = String;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        Stops(Vec::new()).screens()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<String> {
        LocalKeymap::new()
    }
    fn update(&mut self, text: String, _: &mut ShellCtx<Self::Screen, String>) {
        self.0 = text;
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<String>) -> SableElement {
        ui.vim_field("note", "Note", &self.0, true, |text| text)
    }
}

#[test]
fn a_match_far_down_a_message_scrolls_into_its_box() {
    let text: Vec<_> = (0..30)
        .map(|n| match n {
            22 => "the lift is closed".into(),
            _ => format!("line {n}"),
        })
        .collect();
    for (query, near) in [
        ("l i f t enter", 17..=22),
        ("l i f t escape", 0..=0),
        ("l i f t z enter", 0..=0),
        ("n o t e enter", 0..=0),
    ] {
        let mut h = ShellTestHarness::with_viewport(Note(text.join("\n")), 400., 520.);
        h.dispatch_key_tokens(&format!("/ {query}"));
        let field = h.target_bounds("note");
        h.click_at(field.x + 20., field.y + 14.);
        h.dispatch_key_tokens("shift-x escape escape");
        let line = h.read_app(|a| a.0.lines().position(|line| line.contains('X')));
        assert!(near.contains(&line.unwrap()), "/{query} showed {line:?}");
    }
}
