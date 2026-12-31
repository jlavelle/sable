#![cfg(feature = "testkit")]

use sable::{prelude::*, testkit::ShellTestHarness};

struct Gallery {
    image: LocalImage,
    requests: usize,
    height: f32,
}

impl Gallery {
    fn new(height: f32) -> Self {
        Self {
            image: LocalImage::from_rgba(3, 1, vec![255; 12]).unwrap(),
            requests: 0,
            height,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Open,
    Closed,
    Theme,
    Visible,
}

impl ModalApp for Gallery {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "gallery",
            slug: "gallery",
            title: "Gallery",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        let preview = ui.image_preview("photo:1", "Photo", &self.image, self.height, Msg::Open);
        let preview = ui.region("thumbnail", preview);
        ui.on_visible("photo:1", preview, Msg::Visible)
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Open => ctx.push_overlay(
                OverlayId::new("image"),
                OverlaySpec::CustomModal(self.image.enlarged("Photo", Msg::Closed)),
            ),
            Msg::Closed => (),
            Msg::Theme => ctx.toggle_theme(),
            Msg::Visible => self.requests += 1,
        }
    }
}

#[test]
fn preview_enlarges_and_restores_its_target() {
    let gallery = Gallery::new(96.);
    let mut h = ShellTestHarness::with_viewport(gallery, 960., 760.);
    assert_eq!(h.read_app(|gallery| gallery.requests), 1);
    for zoom in [100, 200] {
        h.set_zoom(zoom);
        for _ in 0..2 {
            let caption = h.assert_target_visible("photo:1");
            assert!(h.assert_region_visible("thumbnail").h >= caption.h + 96.);
            h.dispatch_key_tokens("enter");
            assert_eq!(h.overlay_heading(), "Photo");
            assert!(h.assert_overlay_visible().h > 96.);
            h.assert_invariants("enlarged");
            h.dispatch_key_tokens("escape");
            assert_eq!(h.observe().focused_id, "photo:1");
            h.assert_invariants("back at the preview");
            let theme = h.observe().theme;
            h.dispatch_app_msg(Msg::Theme);
            assert_ne!(h.observe().theme, theme);
        }
    }
}

#[test]
fn preview_height_is_bounded_even_for_invalid_measurements() {
    for requested in [f32::INFINITY, f32::MAX, f32::NAN, -1.] {
        let mut h = ShellTestHarness::with_viewport(Gallery::new(requested), 960., 960.);
        let height = h.assert_region_visible("thumbnail").h - h.assert_target_visible("photo:1").h;
        assert!((5. ..=526.).contains(&height), "{requested}: {height}");
    }
}
