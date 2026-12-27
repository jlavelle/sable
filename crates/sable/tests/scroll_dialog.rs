use SableElement as El;
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

#[derive(Default)]
struct Delivery {
    tall: bool,
}
fn proof(ui: &mut UiFrame<bool>, name: &str) -> El {
    El::limited_height(
        96.,
        ui.scroll_area(name, |ui| {
            ui.region(
                name,
                El::typeset(TextRole::Body, "A\nB\nC\nD\nE\nF\nG\nH\nI\nJ\nK\nLast"),
            )
        }),
    )
}
impl ModalApp for Delivery {
    type Screen = &'static str;
    type Msg = bool;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "delivery",
            slug: "delivery",
            title: "Delivery",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<bool> {
        LocalKeymap::new()
    }
    fn update(&mut self, show: bool, ctx: &mut ShellCtx<Self::Screen, bool>) {
        if show {
            ctx.open_modal(
                OverlayId::new("review"),
                CustomModalSpec::new("Review", false, |ui| {
                    El::padded_fill(El::fill_stack(vec![
                        proof(ui, "proof"),
                        ui.dismiss_button("cancel", "Cancel"),
                    ]))
                })
                .scroll_height_px(if self.tall { 420. } else { 264. }),
                "cancel",
            );
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<bool>) -> El {
        El::padded_fill(El::fill_stack(vec![
            proof(ui, "ordinary"),
            ui.action_button("start", "Start", None, true),
        ]))
    }
}
#[derive(Default)]
struct Report<const BOUNDED: bool>;
impl<const BOUNDED: bool> ModalApp for Report<BOUNDED> {
    type Screen = &'static str;
    type Msg = bool;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        Delivery::default().screens()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<bool> {
        let mut keys = LocalKeymap::new();
        keys.bind('r', "Report", true).unwrap();
        keys
    }
    fn update(&mut self, show: bool, ctx: &mut ShellCtx<Self::Screen, bool>) {
        if show {
            let spec = CustomModalSpec::new("Report", false, |ui| {
                let lines = |ui: &mut UiFrame<bool>| {
                    El::stack(
                        (0..30)
                            .map(|n| ui.action_button(format!("line{n}"), "Line", None, false))
                            .collect(),
                    )
                };
                let body = ui.scroll_area("lines", lines);
                let close = ui.dismiss_button("cancel", "Cancel");
                if BOUNDED {
                    El::fill_stack(vec![body, close])
                } else {
                    El::stack(vec![body, close])
                }
            });
            ctx.open_modal(OverlayId::new("report"), spec, "cancel");
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<bool>) -> El {
        ui.action_button("start", "Start", None, true)
    }
}
#[test]
fn the_command_sweep_accepts_a_bounded_dialog() {
    sable::testkit::verify_local_commands::<Report<true>>(320., 360.);
}
#[test]
#[should_panic(expected = "command , r, 320x360")]
fn the_command_sweep_finds_an_unbounded_dialog() {
    sable::testkit::verify_local_commands::<Report<false>>(320., 360.);
}
#[test]
fn keyboard_can_read_a_bounded_scroll_area_in_a_custom_modal() {
    let mut h = ShellTestHarness::with_viewport(Delivery::default(), 320., 360.);
    h.assert_target_visible("scroll:ordinary");
    h.click_target("start");
    h.assert_overlay_visible();
    h.assert_target_visible("cancel");
    h.assert_target_visible("scroll:proof");
    let start = h.observe().content_scroll["proof"].max_offset_px;
    assert!(start > 0.);
    h.dispatch_key_tokens("k");
    assert_eq!(h.observe().focused_id, "scroll:proof");
    h.dispatch_key_tokens("j");
    assert!(h.observe().content_scroll["proof"].offset_px > 0.);
    h.dispatch_key_tokens("shift-g");
    assert_eq!(h.observe().content_scroll["proof"].offset_px, start);
    h.assert_target_visible("cancel");
}

#[test]
fn a_scrolling_dialog_can_use_a_tall_window_and_still_fits_a_short_one() {
    let card = |tall, height| {
        let mut h = ShellTestHarness::with_viewport(Delivery { tall }, 900., height);
        h.click_target("start");
        h.assert_target_visible("cancel");
        h.assert_overlay_visible().h
    };
    assert!((card(true, 840.) - card(false, 840.) - 156.).abs() < 1.);
    assert!(card(true, 360.) <= 336.);
}
