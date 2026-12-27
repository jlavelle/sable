use std::fmt;

use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Screen {
    Main,
}

impl fmt::Display for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Main")
    }
}

#[derive(Clone, Debug)]
enum Msg {
    Open,
    CheckFocus,
    Raise,
    ReadImage,
    GotImage(Option<ClipboardImage>),
}

#[derive(Default)]
struct HostApiApp {
    last_active: Option<bool>,
    last_image: Option<Option<ClipboardImage>>,
}

impl ModalApp for HostApiApp {
    type Screen = Screen;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: Screen::Main,
            slug: "main",
            title: "Main",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn local_keymap(&self, _screen: Self::Screen) -> LocalKeymap<Self::Msg> {
        let mut km = LocalKeymap::new();
        km.bind('o', "Open URL", Msg::Open).expect("valid bind");
        km.bind('a', "Check window active", Msg::CheckFocus)
            .expect("valid bind");
        km.bind('p', "Paste clipboard image", Msg::ReadImage)
            .expect("valid bind");
        km
    }

    fn update(&mut self, msg: Self::Msg, ctx: &mut ShellCtx<Self::Screen, Self::Msg>) {
        match msg {
            Msg::Open => ctx.open_url("https://example.invalid/item/42"),
            Msg::CheckFocus => self.last_active = Some(ctx.is_window_active()),
            Msg::Raise => ctx.activate_window(),
            Msg::ReadImage => ctx.read_clipboard_image(Msg::GotImage),
            Msg::GotImage(img) => self.last_image = Some(img),
        }
    }

    fn view(&self, _screen: Self::Screen, _ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
        SableElement::stack(vec![SableElement::badge(
            "Host API test",
            SableTone::Neutral,
        )])
    }
}

#[test]
fn host_apis_open_url_window_active_and_clipboard_image() {
    let mut h = ShellTestHarness::new(HostApiApp::default());

    h.keystrokes(", o");
    assert_eq!(h.opened_urls(), vec!["https://example.invalid/item/42"]);

    h.set_window_active(true);
    h.keystrokes(", a");
    assert_eq!(h.read_shell(|s, _| s.app().last_active), Some(true));

    h.set_window_active(false);
    h.keystrokes(", a");
    assert_eq!(h.read_shell(|s, _| s.app().last_active), Some(false));

    h.keystrokes(", p");
    assert_eq!(h.read_shell(|s, _| s.app().last_image.clone()), Some(None));

    h.write_clipboard_image("image/png", vec![0x89, b'P', b'N', b'G']);
    h.keystrokes(", p");
    assert_eq!(
        h.read_shell(|s, _| s.app().last_image.clone()),
        Some(Some(ClipboardImage {
            mime: "image/png".to_owned(),
            bytes: vec![0x89, b'P', b'N', b'G'],
        }))
    );
}

#[test]
fn an_app_can_bring_its_window_to_the_front() {
    let mut h = ShellTestHarness::new(HostApiApp::default());
    for (active, msg, after) in [
        (false, Msg::Open, false),
        (false, Msg::Raise, true),
        (true, Msg::Raise, true),
    ] {
        h.set_window_active(active);
        h.dispatch_app_msg(msg);
        h.dispatch_app_msg(Msg::CheckFocus);
        assert_eq!(h.read_shell(|s, _| s.app().last_active), Some(after));
    }
}
