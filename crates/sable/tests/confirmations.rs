#![cfg(feature = "testkit")]

use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Default)]
struct Send {
    to: &'static str,
    copy: bool,
    format: Option<&'static str>,
    twin: bool,
    sent: Vec<&'static str>,
}

#[derive(Clone)]
enum Msg {
    Ask,
    Redirect,
    Copy,
    Format(&'static str),
    Twin,
    Confirm(&'static str),
    Interrupt,
    Cancel,
}

impl Send {
    fn review(&self) -> OverlaySpec<Msg> {
        let mut spec = ConfirmSpec::new(
            format!("Send to {}?", self.to),
            "The luggage office will call them today.",
            "Send this message to the traveler",
            Msg::Confirm(self.to),
            Msg::Cancel,
        )
        .with_option(ConfirmOption::Toggle {
            id: "copy".into(),
            label: "Keep a copy".into(),
            checked: self.copy,
            on_toggle: Msg::Copy,
        });
        if let Some(selected) = self.format {
            spec = spec.with_option(ConfirmOption::Choice {
                id: "format".into(),
                label: "Format".into(),
                selected: selected.into(),
                choices: vec![("PDF".into(), Msg::Copy), ("Paper".into(), Msg::Copy)],
            });
        }
        if self.twin {
            spec = spec.with_option(ConfirmOption::Toggle {
                id: "copy".into(),
                label: "Tell Maya".into(),
                checked: false,
                on_toggle: Msg::Interrupt,
            });
        }
        OverlaySpec::Confirm(spec)
    }
}

impl ModalApp for Send {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "send",
            slug: "send",
            title: "Send",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        let id = OverlayId::new("review");
        match msg {
            Msg::Ask => {
                self.to = "Maya";
                ctx.push_overlay(id, self.review());
            }
            Msg::Redirect => {
                self.to = "Eli";
                ctx.replace_overlay(id, self.review());
            }
            Msg::Copy => {
                self.copy = !self.copy;
                ctx.replace_overlay(id, self.review());
            }
            Msg::Twin => {
                self.twin = true;
                ctx.replace_overlay(id, self.review());
            }
            Msg::Format(selected) => {
                self.format = Some(selected);
                ctx.replace_overlay(id, self.review());
            }
            Msg::Confirm(to) => self.sent.push(to),
            Msg::Cancel => {}
            Msg::Interrupt => ctx.open_confirmation(
                OverlayId::new("lost"),
                ConfirmSpec::new(
                    "Close the counter?",
                    "It is 22:00.",
                    "Close",
                    Msg::Cancel,
                    Msg::Cancel,
                ),
            ),
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        ui.action_button("ask", "Review", None, Msg::Ask)
    }
}

fn review(width: f32) -> ShellTestHarness<Send> {
    let mut h = ShellTestHarness::with_viewport(Send::default(), width, 520.);
    h.dispatch_app_msg(Msg::Ask);
    h.dispatch_app_msg(Msg::Redirect);
    h
}

#[test]
fn l_reaches_the_confirm_button_at_every_width() {
    let mut stacked = 0;
    for width in [320., 900.] {
        let mut h = review(width);
        let (cancel, accept) = (
            h.target_bounds("confirm:cancel"),
            h.target_bounds("confirm:accept"),
        );
        stacked += usize::from((cancel.y - accept.y).abs() > 1.);
        h.dispatch_key_tokens("l");
        assert_eq!(h.observe().focused_id, "confirm:accept", "{width}");
        h.dispatch_key_tokens("h");
        assert_eq!(h.observe().focused_id, "confirm:cancel", "{width}");
        h.dispatch_key_tokens("l enter");
        h.read_app(|a| assert_eq!(a.sent, ["Eli"], "{width}"));
    }
    assert_eq!(stacked, 1, "the narrow case must wrap the buttons");
}

#[test]
fn a_new_recipient_takes_focus_off_send_but_an_option_does_not() {
    let mut h = ShellTestHarness::with_viewport(Send::default(), 900., 520.);
    h.dispatch_app_msg(Msg::Ask);
    assert_eq!(h.observe().focused_id, "confirm:accept");
    h.dispatch_app_msg(Msg::Copy);
    assert_eq!(h.observe().focused_id, "confirm:accept");
    h.dispatch_app_msg(Msg::Redirect);
    assert_eq!(h.observe().focused_id, "confirm:cancel");
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert!(a.sent.is_empty()));
}

#[test]
fn a_recipient_changed_under_another_dialog_also_returns_to_cancel() {
    for (change, expected) in [
        (Msg::Redirect, "confirm:cancel"),
        (Msg::Copy, "confirm:accept"),
    ] {
        let mut h = ShellTestHarness::with_viewport(Send::default(), 900., 520.);
        h.dispatch_app_msg(Msg::Ask);
        assert_eq!(h.observe().focused_id, "confirm:accept");
        h.dispatch_app_msg(Msg::Interrupt);
        h.dispatch_app_msg(change);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().overlay_stack, ["review"]);
        assert_eq!(h.observe().focused_id, expected);
    }
}

#[test]
fn enter_after_clicking_a_switch_flips_it_back() {
    let mut h = review(400.);
    h.dispatch_key_tokens("l");
    h.click_target("copy");
    h.read_app(|a| assert!(a.copy));
    assert_eq!(h.observe().focused_id, "copy");
    h.dispatch_key_tokens("enter");
    h.read_app(|a| {
        assert!(!a.copy);
        assert_eq!(a.sent, Vec::<&str>::new());
    });
}

#[test]
fn a_selected_value_that_matches_no_choice_is_reported() {
    let errors = |selected: &'static str| {
        let mut h = review(400.);
        h.dispatch_app_msg(Msg::Format(selected));
        h.observe().frame_errors.join(" ")
    };
    assert!(errors("pdf").contains("[FRAME-CHOICE]"));
    assert_eq!(errors("PDF"), "");
    assert_eq!(errors(""), "");
}

#[test]
fn two_options_with_one_id_are_reported() {
    let mut h = review(400.);
    assert_eq!(h.observe().frame_errors, Vec::<String>::new());
    h.dispatch_app_msg(Msg::Twin);
    let errors = h.observe().frame_errors.join(" ");
    assert!(errors.contains("[FRAME-DUP-ID]"), "{errors}");
    assert!(errors.contains("`copy`"), "{errors}");
}

#[test]
fn enter_after_clicking_a_choice_repeats_the_choice() {
    let mut h = review(400.);
    h.dispatch_app_msg(Msg::Format("PDF"));
    h.click_target("format:Paper");
    assert_eq!(h.observe().focused_id, "format:Paper");
    h.read_app(|a| assert!(a.copy));
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert!(!a.copy));
    assert_eq!(h.observe().overlay_stack, ["review"]);
}
