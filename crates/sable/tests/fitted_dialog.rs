#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Default)]
struct Terms {
    lines: usize,
    fits: bool,
    scrolls: bool,
    draft: String,
}

#[derive(Clone)]
enum Msg {
    Open,
    Lines(usize),
    Whole,
    Draft(String),
    Close,
}

impl Terms {
    fn body(&self, ui: &mut UiFrame<'_, Msg>) -> El {
        let lines = (0..self.lines).map(|n| El::text(format!("Line {n}")));
        let text = El::stack(lines.collect());
        let text = if self.scrolls {
            ui.fitted_scroll_area("text", |ui| ui.region("lines", text))
        } else {
            ui.region("lines", text)
        };
        let reply = ui.vim_field("reply", "Reply", &self.draft, false, Msg::Draft);
        let close = ui.dismiss_button("close", "Close");
        El::fill_stack(vec![text, reply, close])
    }
}

impl ModalApp for Terms {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "terms",
            slug: "terms",
            title: "Terms",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Open => {
                let spec = CustomModalSpec::live("Terms", Msg::Close, Self::body);
                let spec = if self.fits { spec.fits_content() } else { spec };
                ctx.open_modal(OverlayId::new("terms"), spec, "close");
            }
            Msg::Lines(lines) => self.lines = lines,
            Msg::Whole => self.scrolls = false,
            Msg::Draft(text) => self.draft = text,
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        ui.action_button("open", "Open", None, Msg::Open)
    }
}

fn dialog(lines: usize, w: f32, h: f32) -> ShellTestHarness<Terms> {
    let app = Terms {
        lines,
        fits: true,
        scrolls: true,
        ..Terms::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, w, h);
    h.dispatch_app_msg(Msg::Open);
    h
}

fn overflow(h: &mut ShellTestHarness<Terms>) -> f32 {
    h.observe().content_scroll["text"].max_offset_px
}

/// All of the text shows, and the card ends right below the last button.
#[track_caller]
fn assert_fits(h: &mut ShellTestHarness<Terms>, why: &str) {
    assert!(overflow(h) < 0.6, "{why}: scrolls by {}", overflow(h));
    let (card, close) = (h.assert_overlay_visible(), h.assert_target_visible("close"));
    let below = card.bottom() - close.bottom();
    assert!((10. ..24.).contains(&below), "{why}: {below} below Close");
    let lines = h.assert_region_visible("lines");
    let reply = h.assert_target_visible("reply");
    let gap = reply.y - lines.bottom();
    assert!((0. ..16.).contains(&gap), "{why}: {gap} above Reply");
    h.assert_invariants(why);
}

/// The card takes 85% of the window, and only the text scrolls.
#[track_caller]
fn assert_full(h: &mut ShellTestHarness<Terms>, why: &str) {
    let window = h.observe().viewport[1];
    let part = h.assert_overlay_visible().h / window;
    assert!((0.84..0.86).contains(&part), "{why}: {part} of the window");
    assert!(overflow(h) > 20., "{why}: {}", overflow(h));
    let (card, close) = (h.assert_overlay_visible(), h.assert_target_visible("close"));
    let below = card.bottom() - close.bottom();
    assert!((10. ..24.).contains(&below), "{why}: {below} below Close");
    h.assert_target_visible("reply");
    h.assert_invariants(why);
}

#[test]
fn a_fitted_dialog_is_as_tall_as_its_content() {
    for (w, height) in [(320., 360.), (400., 520.), (1440., 1100.)] {
        let mut h = dialog(3, w, height);
        assert_fits(&mut h, "three lines");
        h.dispatch_app_msg(Msg::Lines(200));
        assert_full(&mut h, "two hundred lines");
        h.dispatch_app_msg(Msg::Lines(4));
        assert_fits(&mut h, "four lines again");
    }
}

#[test]
fn a_fitted_dialog_grows_past_the_old_limit() {
    let mut h = dialog(30, 900., 1200.);
    assert_fits(&mut h, "thirty lines");
    assert!(
        h.assert_overlay_visible().h > 660.,
        "{:?}",
        h.assert_overlay_visible()
    );
}

#[test]
fn a_fitted_dialog_follows_the_window() {
    let mut h = dialog(16, 900., 1100.);
    assert_fits(&mut h, "tall window");
    h.resize(320., 360.);
    assert_full(&mut h, "small window");
    h.resize(900., 1100.);
    assert_fits(&mut h, "tall window again");
}

#[test]
fn a_fitted_dialog_fits_at_twice_the_size() {
    let mut h = dialog(16, 1000., 1100.);
    for _ in 0..10 {
        h.dispatch_key_tokens("ctrl-+");
    }
    assert_eq!(h.observe().zoom_percent, 200);
    assert_full(&mut h, "zoomed");
    h.dispatch_app_msg(Msg::Lines(2));
    assert_fits(&mut h, "two lines");
}

#[test]
fn a_fitted_dialog_without_a_scroll_area_scrolls_as_a_whole() {
    let mut h = dialog(3, 500., 500.);
    h.dispatch_app_msg(Msg::Whole);
    h.dispatch_app_msg(Msg::Lines(100));
    let part = h.assert_overlay_visible().h / 500.;
    assert!((0.84..0.86).contains(&part), "{part}");
    h.assert_target_visible("close");
    h.dispatch_app_msg(Msg::Lines(1));
    assert!(h.assert_overlay_visible().h < 250.);
}

#[test]
fn other_dialogs_keep_their_height() {
    let app = Terms {
        lines: 3,
        scrolls: true,
        ..Terms::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 900., 1100.);
    h.dispatch_app_msg(Msg::Open);
    let short = h.assert_overlay_visible().h;
    h.dispatch_app_msg(Msg::Lines(200));
    assert_eq!(h.assert_overlay_visible().h, short);
    assert!(short < 340., "{short}");
}
