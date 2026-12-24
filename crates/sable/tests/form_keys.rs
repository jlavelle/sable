#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone, Default)]
struct Label {
    to: String,
    weight: String,
    note: String,
    fragile: bool,
    sent: Vec<String>,
    second: bool,
}

#[derive(Clone)]
enum Msg {
    To(String),
    Weight(String),
    Note(String),
    Fragile,
    Send,
    Dialog,
    Ask,
    Asked,
    Focus(&'static str),
    Close,
}

fn weight_error(text: &str) -> Option<&'static str> {
    (!text.is_empty() && text.parse::<u32>().is_err()).then_some("Use whole grams")
}

impl Label {
    fn form(&self, ui: &mut UiFrame<Msg>) -> El {
        let to = ui.vim_editor("to", &self.to).required();
        let wrong = to.value().chars().any(|c| c.is_ascii_digit());
        let to = to.error(wrong.then_some("No digits in a name"));
        let weight = ui.vim_editor("weight", &self.weight).required();
        let wrong = weight_error(weight.value());
        let weight = weight.error(wrong);
        let note = ui.vim_editor("note", &self.note);
        let mut rows = vec![
            to.single_line(ui, "To", Msg::To),
            ui.toggle("fragile", "Fragile", self.fragile, Msg::Fragile),
            weight.single_line(ui, "Weight", Msg::Weight),
            note.multiline(ui, "Note", Msg::Note),
            ui.action_button("later", "Later", None, Msg::Close),
            ui.submit_button("send", "Send", Msg::Send),
        ];
        if self.second {
            rows.push(ui.submit_button("again", "Send twice", Msg::Send));
        }
        El::stack(rows)
    }
}

struct Post {
    label: Label,
    dialog: bool,
}

impl ModalApp for Post {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "post",
            slug: "post",
            title: "Post",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        let label = &mut self.label;
        match msg {
            Msg::To(to) => label.to = to,
            Msg::Weight(weight) => label.weight = weight,
            Msg::Note(note) => label.note = note,
            Msg::Fragile => label.fragile = !label.fragile,
            Msg::Send if weight_error(&label.weight).is_some() => ctx.enter_vim_field("weight"),
            Msg::Send => label.sent.push(format!("{} {}", label.to, label.weight)),
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("label"),
                CustomModalSpec::live("Label", Msg::Close, |app: &Self, ui| app.label.form(ui)),
                "to",
            ),
            Msg::Ask => ctx.push_overlay(
                OverlayId::new("ask"),
                OverlaySpec::Confirm(ConfirmSpec::new(
                    "Burn it?",
                    "",
                    "Burn",
                    Msg::Asked,
                    Msg::Close,
                )),
            ),
            Msg::Asked => label.sent.push("burned".into()),
            Msg::Focus(id) => ctx.focus_control(id),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if self.dialog {
            ui.action_button("open", "Open", None, Msg::Dialog)
        } else {
            self.label.form(ui)
        }
    }
}

fn each_place(check: impl Fn(&mut ShellTestHarness<Post>, &str)) {
    for (dialog, place) in [(false, "page"), (true, "dialog")] {
        let app = Post {
            label: Label::default(),
            dialog,
        };
        let mut h = ShellTestHarness::with_viewport(app, 480., 520.);
        if dialog {
            h.click_target("open");
        }
        h.dispatch_app_msg(Msg::Focus("to"));
        check(&mut h, place);
        h.assert_invariants(place);
    }
}

fn at(h: &mut ShellTestHarness<Post>) -> (String, String) {
    let o = h.observe();
    let idle = o.mode_kind == "UiNormal";
    (
        o.focused_id,
        if idle { "idle".into() } else { o.mode_badge },
    )
}

#[test]
fn one_enter_types_and_one_enter_leaves() {
    each_place(|h, place| {
        h.dispatch_key_tokens("enter");
        assert_eq!(at(h), ("to".into(), "INSERT".into()), "{place}");
        h.dispatch_key_tokens("a n n enter");
        h.repeat_key("enter");
        assert_eq!(at(h), ("to".into(), "idle".into()), "{place}");
        h.read_app(|a| assert_eq!(a.label.to, "ann"));
        h.dispatch_key_tokens("i left x enter i y enter");
        h.read_app(|a| assert_eq!(a.label.to, "anxyn", "{place}"));
    });
}

#[test]
fn escape_passes_through_vim_normal_and_keeps_the_text() {
    each_place(|h, place| {
        h.dispatch_key_tokens("enter 9 0 escape");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL", "{place}");
        h.dispatch_key_tokens("0 r 1 escape");
        assert_eq!(at(h), ("to".into(), "idle".into()), "{place}");
        h.read_app(|a| assert_eq!(a.label.to, "10"));
    });
}

#[test]
fn enter_breaks_a_line_only_in_a_multiline_field() {
    each_place(|h, place| {
        h.dispatch_app_msg(Msg::Focus("note"));
        h.dispatch_key_tokens("enter a enter b");
        assert_eq!(h.observe().mode_badge, "INSERT", "{place}");
        h.dispatch_key_tokens("escape escape");
        h.read_app(|a| assert_eq!(a.label.note, "a\nb"));
    });
}

#[test]
fn ctrl_enter_submits_once_from_anywhere_in_the_form() {
    for keys in [
        "enter a n n ctrl-enter",
        "enter a n n escape ctrl-enter",
        "enter a n n enter j ctrl-enter",
        "enter a n n tab tab tab x ctrl-enter",
    ] {
        each_place(|h, place| {
            h.dispatch_key_tokens(keys);
            h.repeat_key("ctrl-enter");
            h.read_app(|a| assert_eq!(a.label.sent, ["ann "], "{place}: {keys}"));
            h.dispatch_key_tokens("ctrl-enter");
            h.read_app(|a| assert_eq!(a.label.sent.len(), 2, "{place}: {keys}"));
        });
    }
}

#[test]
fn ctrl_enter_reads_the_text_still_being_typed() {
    each_place(|h, place| {
        h.dispatch_app_msg(Msg::Focus("weight"));
        h.dispatch_key_tokens("enter x ctrl-enter");
        h.read_app(|a| assert!(a.label.sent.is_empty(), "{place}"));
        assert_eq!(at(h), ("weight".into(), "VIM·NORMAL".into()), "{place}");
        h.dispatch_key_tokens("c c 7 ctrl-enter");
        h.read_app(|a| assert_eq!(a.label.sent, [" 7"], "{place}"));
    });
}

#[test]
fn ctrl_enter_never_answers_a_confirmation_or_reaches_the_page_below() {
    each_place(|h, place| {
        h.dispatch_app_msg(Msg::Ask);
        h.dispatch_key_tokens("ctrl-enter");
        h.repeat_key("ctrl-enter");
        assert_eq!(h.observe().overlay_stack.last().unwrap(), "ask", "{place}");
        h.read_app(|a| assert!(a.label.sent.is_empty(), "{place}"));
        h.dispatch_key_tokens("escape");
    });
}

#[test]
fn a_second_submit_button_is_a_frame_error() {
    let app = Post {
        label: Label {
            second: true,
            ..Label::default()
        },
        dialog: false,
    };
    let mut h = ShellTestHarness::with_viewport(app, 480., 520.);
    let errors = h.observe().frame_errors;
    assert!(
        errors.iter().any(|e| e.contains("[FRAME-SUBMIT] `again`")),
        "{errors:?}"
    );
}

#[test]
fn gi_returns_to_the_last_field_and_its_caret() {
    each_place(|h, place| {
        h.dispatch_app_msg(Msg::Focus("later"));
        h.dispatch_key_tokens("g i");
        assert_eq!(at(h), ("to".into(), "INSERT".into()), "{place}");
        h.dispatch_key_tokens("escape escape");
        h.dispatch_app_msg(Msg::Focus("note"));
        h.dispatch_key_tokens("enter a c left enter");
        h.dispatch_key_tokens("escape escape");
        h.dispatch_app_msg(Msg::Focus("later"));
        h.dispatch_key_tokens("g i b escape escape");
        h.read_app(|a| assert_eq!(a.label.note, "a\nbc", "{place}"));
    });
}

#[test]
fn bracket_keys_visit_problem_fields_and_wrap() {
    each_place(|h, place| {
        h.dispatch_key_tokens("] e");
        assert_eq!(h.observe().status_msg, "No errors", "{place}");
        h.dispatch_app_msg(Msg::Focus("send"));
        for (keys, field) in [
            ("] r", "to"),
            ("] r", "weight"),
            ("] r", "to"),
            ("[ r", "weight"),
        ] {
            h.dispatch_key_tokens(keys);
            assert_eq!(at(h), (field.into(), "idle".into()), "{place}: {keys}");
        }
        h.dispatch_app_msg(Msg::Focus("to"));
        h.dispatch_key_tokens("enter 4 tab tab x enter");
        h.dispatch_app_msg(Msg::Focus("send"));
        for (keys, field, why) in [
            ("] e", "to", "No digits in a name"),
            ("] e", "weight", "Use whole grams"),
            ("[ e", "to", "No digits in a name"),
        ] {
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().focused_id, field, "{place}: {keys}");
            assert_eq!(h.observe().status_msg, why, "{place}");
        }
        h.dispatch_key_tokens("] r");
        assert_eq!(h.observe().status_msg, "No required field is empty");
    });
}

#[test]
fn the_bar_teaches_the_keys_of_each_editing_state() {
    each_place(|h, place| {
        for (keys, shown) in [
            ("", "Enter to type · e Vim Normal · Ctrl+Enter submit"),
            ("enter", "Enter done · Esc Vim Normal · Ctrl+Enter submit"),
            (
                "escape",
                "i to type · Enter or Esc done · Ctrl+Enter submit",
            ),
        ] {
            h.dispatch_key_tokens(keys);
            let status = h.observe().status_msg;
            assert!(status.starts_with(shown), "{place}: {status}");
        }
    });
}
