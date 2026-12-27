#![cfg(feature = "testkit")]
//! `Ctrl` with plus, minus or zero, wherever the user happens to be.
use SableElement as El;
use gpui::{Keystroke, Modifiers};
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

#[derive(Clone)]
struct City(&'static str);

impl ModalItem for City {
    type Key = &'static str;
    fn item_key(&self) -> &'static str {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.0)
    }
    fn search_haystack(&self) -> String {
        self.0.to_lowercase()
    }
}

#[derive(Default)]
struct Notes {
    draft: String,
}

#[derive(Clone)]
enum Msg {
    Draft(String),
    Ask,
    Stay,
}

impl ModalApp for Notes {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "notes",
            slug: "notes",
            title: "Notes",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("draft")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Draft(text) => self.draft = text,
            Msg::Stay => {}
            Msg::Ask => ctx.open_modal(
                OverlayId::new("ask"),
                CustomModalSpec::new("Leave?", Msg::Stay, |ui| {
                    let reasons = ui.scroll_area("reasons", |ui| {
                        let button = |i| {
                            ui.action_button(
                                format!("reason:{i}"),
                                format!("Reason {i}"),
                                None,
                                Msg::Stay,
                            )
                        };
                        El::stack((1..=30).map(button).collect())
                    });
                    El::fill_stack(vec![reasons, ui.dismiss_button("stay", "Stay")])
                }),
                "stay",
            ),
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let draft = ui.vim_field("draft", "Draft", &self.draft, false, Msg::Draft);
        let ask = ui.action_button("ask", "Leave", None, Msg::Ask);
        let name = TableColumn::new("city", "City", |c: &City| c.0.into());
        let cities = ui.table(
            &TableSpec::new("cities", vec![name]),
            &["Basel", "Bern", "Chur"].map(City),
            |_| Msg::Ask,
        );
        let story = ui.scroll_area("story", |_| {
            El::stack(
                (1..=40)
                    .map(|i| {
                        El::text(format!(
                            "Paragraph {i} tells how the morning train left the station a little late, \
                             passed the river and still reached the coast before noon."
                        ))
                    })
                    .collect(),
            )
        });
        El::padded_fill(El::fill_stack(vec![
            El::row(vec![El::grow(draft), ask]),
            El::limited_height(140., cities),
            story,
        ]))
    }
}

fn notes() -> ShellTestHarness<Notes> {
    ShellTestHarness::with_viewport(Notes::default(), 900., 800.)
}

fn top(h: &mut ShellTestHarness<Notes>) -> std::ops::Range<usize> {
    h.top_line("story")
}

#[test]
fn zoom_changes_the_size_and_nothing_else_in_every_mode() {
    for (keys, mode, open) in [
        ("", "UiNormal", 0),
        ("enter", "VimEdit", 0),
        ("e", "VimEdit", 0),
        ("j j v j", "UiVisual", 0),
        ("f", "Hint", 0),
        ("/ b", "Search", 0),
        (":", "Command", 0),
        ("ctrl-t", "TextCursor", 0),
        ("l enter", "UiNormal", 1),
        ("space space", "UiNormal", 1),
        ("?", "UiNormal", 1),
    ] {
        let mut h = notes();
        h.dispatch_key_tokens(keys);
        let before = h.observe();
        assert_eq!(
            (&*before.mode_kind, before.overlay_stack.len()),
            (mode, open),
            "{keys}"
        );
        for (key, zoom) in [
            ("ctrl-+", 110),
            ("ctrl-=", 120),
            ("ctrl--", 110),
            ("ctrl-0", 100),
        ] {
            h.dispatch_key_tokens(key);
            let seen = h.observe();
            assert_eq!(seen.zoom_percent, zoom, "{keys} {key}");
            assert_eq!(seen.status_msg, format!("Zoom {zoom}%"), "{keys} {key}");
            assert_eq!(seen.viewport[0], 900. * 100. / f32::from(zoom));
            assert_eq!(seen.mode_kind, before.mode_kind, "{keys} {key}");
            assert_eq!(seen.focused_id, before.focused_id, "{keys} {key}");
            assert_eq!(seen.overlay_stack, before.overlay_stack, "{keys} {key}");
            assert_eq!(seen.visual_range, before.visual_range, "{keys} {key}");
            assert_eq!(seen.active_hints, before.active_hints, "{keys} {key}");
            h.assert_invariants(keys);
        }
        assert_eq!(h.observe().focused_bounds, before.focused_bounds, "{keys}");
    }
}

#[test]
fn a_zoom_at_either_end_moves_nothing_and_says_why() {
    let mut h = notes();
    for (key, zoom, end) in [("ctrl-+", 200, "largest"), ("ctrl--", 50, "smallest")] {
        for _ in 0..16 {
            h.dispatch_key_tokens(key);
        }
        let at_end = h.observe();
        assert_eq!(at_end.zoom_percent, zoom);
        assert_eq!(at_end.status_msg, format!("Zoom {zoom}% is the {end}"));
        let bounds = at_end.target_bounds;
        h.dispatch_key_tokens(key);
        assert_eq!(h.observe().target_bounds, bounds);
    }
    h.dispatch_key_tokens("ctrl-0");
    assert_eq!(h.observe().zoom_percent, 100);
    h.dispatch_key_tokens("l");
    assert!(!h.observe().status_msg.contains("Zoom"));
}

#[test]
fn the_number_pad_zooms_and_a_chord_survives() {
    let mut h = notes();
    for (key, zoom) in [("add", 110), ("add", 120), ("subtract", 110), ("0", 100)] {
        h.dispatch_keystroke(Keystroke {
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            key: key.into(),
            key_char: None,
        });
        assert_eq!(h.observe().zoom_percent, zoom, "{key}");
    }
    h.dispatch_key_tokens("j j j");
    assert_eq!(h.observe().focused_id, "cities:row:Chur");
    h.dispatch_key_tokens("g ctrl-+ g");
    assert_eq!(h.observe().focused_id, "cities:row:Basel");
    h.dispatch_key_tokens("ctrl-+");
    h.repeat_key("ctrl-+");
    assert_eq!(h.observe().zoom_percent, 130);
}

#[test]
fn the_command_palette_names_the_zoom_keys() {
    let mut h = notes();
    h.dispatch_key_tokens("space space z o o m");
    for (id, label, keys) in [
        ("zoom-in", "Zoom in", "Ctrl++"),
        ("zoom-out", "Zoom out", "Ctrl+-"),
        ("zoom-normal", "Zoom to 100%", "Ctrl+0"),
    ] {
        assert_eq!(h.target_label(&format!("picker:option:{id}")), label);
        assert_eq!(
            sable_core::core::ShellCmd::from_id(id).unwrap().keys(),
            keys
        );
    }
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().zoom_percent, 110);
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn text_in_a_scroll_area_stays_put_until_the_user_scrolls() {
    let mut h = notes();
    h.scroll_at(300., 600., 0., -300.);
    let line = top(&mut h);
    for key in ["ctrl-+", "ctrl-+", "ctrl-+", "ctrl--", "ctrl--", "ctrl--"] {
        h.dispatch_key_tokens(key);
        let now = top(&mut h);
        assert!(now.contains(&line.start), "{key}: {line:?} became {now:?}");
    }
    assert_eq!(top(&mut h), line);
    h.scroll_at(300., 600., 0., -200.);
    let below = top(&mut h);
    assert!(below.start > line.end);
    h.dispatch_key_tokens("ctrl-+");
    assert!(top(&mut h).contains(&below.start));
}

#[test]
fn a_dialog_over_the_page_keeps_the_reading_position_under_it() {
    let mut h = notes();
    h.scroll_at(300., 600., 0., -300.);
    let line = top(&mut h);
    h.dispatch_key_tokens("l enter ctrl-+ ctrl-+");
    h.assert_target_visible("stay");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "ask");
    assert!(top(&mut h).contains(&line.start));
}

#[test]
fn a_list_of_controls_keeps_its_place_too() {
    let mut h = notes();
    h.dispatch_key_tokens("l enter");
    let (x, y) = h.assert_target_visible("reason:3").center();
    h.scroll_at(x, y, 0., -300.);
    let place = |h: &mut ShellTestHarness<Notes>| h.observe().content_scroll["reasons"].offset_px;
    let before = place(&mut h);
    assert!(before > 200.);
    for key in ["ctrl-+", "ctrl-+", "ctrl--", "ctrl-0"] {
        h.dispatch_key_tokens(key);
        assert!((place(&mut h) - before).abs() < 1., "{key}");
    }
}

#[test]
fn a_line_near_the_end_comes_back_after_smaller_text() {
    let mut h = notes();
    h.scroll_at(300., 600., 0., -100_000.);
    h.scroll_at(300., 600., 0., 30.);
    let line = top(&mut h);
    for keys in ["ctrl-- ctrl--", "ctrl-+ ctrl-+", "ctrl-+", "ctrl--"] {
        h.dispatch_key_tokens(keys);
    }
    assert_eq!(top(&mut h), line);
}

#[test]
fn a_scroll_right_after_a_zoom_wins_over_the_line_held() {
    for zoom in ["ctrl-+", "ctrl--", "ctrl-0"] {
        for (key, at_top) in [("shift-g", false), ("g g", true)] {
            for draws_between in [false, true] {
                let mut h = notes();
                h.dispatch_key_tokens("ctrl-+ ctrl-+ j j j j j");
                assert_eq!(h.observe().focused_id, "scroll:story");
                h.scroll_at(300., 600., 0., -400.);
                let keys = format!("{zoom} {key}");
                if draws_between {
                    // The frame of the zoom is drawn as the next key arrives.
                    let strokes = sable::driver::parse_key_sequence(&keys).unwrap();
                    h.cx.update(|window, cx| {
                        for stroke in strokes {
                            window.dispatch_keystroke(stroke, cx);
                        }
                    });
                    h.run_frame();
                } else {
                    h.dispatch_keys_in_one_frame(&keys);
                }
                let story = h.observe().content_scroll["story"].clone();
                assert!(story.max_offset_px > 500.);
                let end = if at_top { 0. } else { story.max_offset_px };
                assert!(
                    (story.offset_px - end).abs() < 1.,
                    "{keys} {draws_between}: {story:?}"
                );
            }
        }
    }
}

#[test]
fn going_to_an_edge_counts_even_where_the_page_already_is() {
    for (wheel, zoom, key, back) in [
        (30., "ctrl-- ctrl--", "shift-g", "ctrl-+ ctrl-+"),
        (30., "ctrl--", "shift-g", "ctrl-+ ctrl-+ ctrl-+"),
        (30., "ctrl-- ctrl--", "end", "ctrl-0"),
        (100_000., "ctrl--", "shift-g", "ctrl-+"),
    ] {
        let mut h = notes();
        h.dispatch_key_tokens("j j j j j");
        assert_eq!(h.observe().focused_id, "scroll:story");
        h.scroll_at(300., 600., 0., -100_000.);
        h.scroll_at(300., 600., 0., wheel);
        h.dispatch_key_tokens(zoom);
        h.dispatch_key_tokens(key);
        h.dispatch_key_tokens(back);
        let story = h.observe().content_scroll["story"].clone();
        let short = story.max_offset_px - story.offset_px;
        assert!(short.abs() < 1., "{zoom} {key} {back}: {story:?}");
    }
}
