#![cfg(feature = "testkit")]

use sable::{prelude::*, testkit::ShellTestHarness};

const GONE: &str = "The field you were typing in is gone. Press Esc to go on.";

#[derive(Default)]
struct Thread {
    draft: String,
    open: bool,
    news: usize,
    log: Vec<String>,
    closes_on_send: bool,
    title: Option<String>,
}

#[derive(Clone)]
enum Msg {
    Draft(String),
    Send,
    Close,
    Reopen,
    OpenTitle,
    CloseForTitle,
    Title(String),
    Later,
    News,
    Hide,
    Row,
    Dialog,
    CloseDialog,
}

impl ModalApp for Thread {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        ["thread", "other"]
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
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Draft(text) => {
                self.log.push(format!("draft {text}"));
                self.draft = text;
            }
            Msg::Send => {
                self.log.push("send".into());
                self.open = !self.closes_on_send;
            }
            Msg::Close | Msg::Hide => self.open = false,
            Msg::Reopen => {
                self.open = true;
                ctx.type_in_field("reply");
            }
            Msg::OpenTitle | Msg::CloseForTitle => {
                self.open &= matches!(msg, Msg::OpenTitle);
                self.title = Some(String::new());
                ctx.type_in_field("title");
            }
            Msg::Title(text) => self.title = Some(text),
            Msg::Later => ctx.switch_screen("other"),
            Msg::News => self.news += 1,
            Msg::Row => self.log.push("row".into()),
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("edit"),
                CustomModalSpec::live("Edit", Msg::CloseDialog, |app: &Self, ui| {
                    ui.vim_field("detail", "Note", &app.draft, true, Msg::Draft)
                }),
                "detail",
            ),
            Msg::CloseDialog => ctx.close_overlay(OverlayId::new("edit")),
        }
    }
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        let mut parts = vec![ui.action_button("row", format!("Row {}", self.news), None, Msg::Row)];
        if self.open && screen == "thread" {
            parts.push(ui.vim_field("reply", "Reply", &self.draft, true, Msg::Draft));
            parts.push(ui.submit_button("send", "Send", Msg::Send));
            parts.push(ui.keep_editing_button("news", "Show news", Msg::News));
            parts.push(ui.keep_editing_button("hide", "Hide", Msg::Hide));
        }
        if let Some(title) = &self.title {
            parts.push(ui.vim_field("title", "Title", title, false, Msg::Title));
        }
        SableElement::stack(parts)
    }
}

fn typing(text: &str) -> ShellTestHarness<Thread> {
    typing_in(text, false)
}

fn typing_in(text: &str, closes_on_send: bool) -> ShellTestHarness<Thread> {
    let app = Thread {
        open: true,
        closes_on_send,
        ..Thread::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 640., 480.);
    h.click_target("reply");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.simulate_input(text);
    h
}

fn log(h: &mut ShellTestHarness<Thread>) -> Vec<String> {
    h.read_app(|app| app.log.clone())
}

fn acts(h: &mut ShellTestHarness<Thread>) {
    h.click_target("row");
    assert_ne!(h.observe().status_msg, GONE);
    let before = log(h).len();
    h.dispatch_key_tokens("enter");
    assert_eq!(log(h).len(), before + 1);
}

#[test]
fn keys_wait_for_esc_when_the_field_goes_away() {
    for leave in [Msg::Close, Msg::Later] {
        let mut h = typing("hello");
        h.dispatch_app_msg(leave);
        assert_eq!(h.observe().status_msg, GONE);
        assert_eq!(log(&mut h), ["draft hello"]);
        h.advance_time(std::time::Duration::from_secs(20));
        h.dispatch_key_tokens("enter space f ctrl-k : x enter");
        assert_eq!(h.observe().status_msg, GONE);
        assert_eq!(h.observe().mode_kind, "UiNormal");
        assert_eq!(log(&mut h), ["draft hello"]);
        h.dispatch_key_tokens("escape");
        assert_ne!(h.observe().status_msg, GONE);
        h.dispatch_key_tokens("enter");
        assert_eq!(log(&mut h), ["draft hello", "row"]);
    }
}

#[test]
fn a_dialog_that_closes_itself_takes_no_letters_along() {
    let mut h = typing("");
    h.dispatch_key_tokens("escape escape");
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i h i");
    h.dispatch_app_msg(Msg::CloseDialog);
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().status_msg, GONE);
    assert_eq!(log(&mut h).last().unwrap(), "draft hi");
    h.dispatch_key_tokens("escape");
    acts(&mut h);
}

#[test]
fn a_click_goes_on_too() {
    let mut h = typing("hello");
    h.dispatch_app_msg(Msg::Close);
    acts(&mut h);
}

#[test]
fn letters_never_go_to_a_field_that_opens_instead() {
    let mut h = typing("hello");
    h.dispatch_app_msg(Msg::Close);
    h.dispatch_app_msg(Msg::Reopen);
    h.simulate_input(" there");
    h.dispatch_key_tokens("escape");
    h.simulate_input("!");
    h.dispatch_key_tokens("escape escape");
    h.read_app(|app| assert_eq!(app.draft, "hello!"));
}

#[test]
fn a_field_that_the_user_left_or_sent_holds_nothing() {
    let ways: [fn(&mut ShellTestHarness<Thread>); 5] = [
        |h| h.dispatch_key_tokens("ctrl-enter"),
        |h| {
            h.click_target("send");
        },
        |h| h.dispatch_key_tokens("escape escape"),
        |h| {
            h.click_target("row");
        },
        |h| {
            h.click_target("hide");
        },
    ];
    for (way, leave) in ways.into_iter().enumerate() {
        for closes_on_send in [false, true] {
            let mut h = typing_in("hello", closes_on_send);
            leave(&mut h);
            assert_ne!(h.observe().status_msg, GONE, "way {way}");
            h.dispatch_app_msg(Msg::Close);
            assert_eq!(log(&mut h)[0], "draft hello", "way {way}");
            acts(&mut h);
        }
    }
}

#[test]
fn a_command_beside_the_text_is_no_reason_for_a_later_loss() {
    let mut h = typing("hello");
    h.click_target("news");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.dispatch_app_msg(Msg::Close);
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().status_msg, GONE);
}

#[test]
fn nothing_typed_is_nothing_lost() {
    let mut h = typing("");
    h.dispatch_app_msg(Msg::Close);
    h.advance_time(std::time::Duration::from_secs(1));
    acts(&mut h);
}

#[test]
fn an_input_method_waits_for_esc_too() {
    for at_once in [false, true] {
        let mut h = typing("hello");
        h.compose_text("ni", None);
        if at_once {
            h.dispatch_app_msg(Msg::CloseForTitle);
        } else {
            h.dispatch_app_msg(Msg::Close);
            h.dispatch_app_msg(Msg::OpenTitle);
        }
        assert_eq!(h.observe().focused_id, "title");
        assert_eq!(h.observe().status_msg, GONE);
        h.compose_text("nih", None);
        h.commit_text("\u{4f60}");
        h.simulate_input(" there");
        h.dispatch_key_tokens("escape");
        h.compose_text("ha", None);
        h.commit_text("\u{597d}");
        h.dispatch_key_tokens("escape escape");
        let title = h.read_app(|app| app.title.clone());
        assert_eq!(title.as_deref(), Some("\u{597d}"), "at once {at_once}");
        assert_eq!(log(&mut h), ["draft helloni"]);
    }
}

#[test]
fn an_app_can_move_the_typing_to_another_field() {
    let mut h = typing("hello");
    h.dispatch_app_msg(Msg::OpenTitle);
    assert_eq!(h.observe().focused_id, "title");
    h.compose_text("ni", None);
    h.commit_text("\u{4f60}");
    h.simulate_input("!");
    h.dispatch_key_tokens("escape escape");
    let title = h.read_app(|app| app.title.clone());
    assert_eq!(title.as_deref(), Some("\u{4f60}!"));
    assert_eq!(log(&mut h), ["draft hello"]);
}
