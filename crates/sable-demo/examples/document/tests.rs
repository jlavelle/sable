use super::*;

#[test]
fn correction_changes_only_the_json_type() {
    let report = Report::default();
    assert_eq!(report.diagnostic.line(), 4);
    assert_eq!(decode(&report.corrected).unwrap().platform, 8);
    let mut value = serde_json::from_str::<serde_json::Value>(ORIGINAL).unwrap();
    value["platform"] = 8.into();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&report.corrected).unwrap(),
        value
    );
    assert!(report.corrected.ends_with('\n'));
}

use sable::testkit::ShellTestHarness;

type Shell = ShellTestHarness<Report>;

fn article(width: f32, height: f32) -> Shell {
    Shell::with_viewport(Report::default(), width, height)
}

#[test]
fn document_obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Report>();
    sable::testkit::verify_local_commands::<Report>(320., 360.);
    sable::testkit::verify_local_commands::<Report>(1440., 840.);
    sable::testkit::verify_zoomed::<Report>();
}

#[test]
fn disclosure_and_focus_survive_wrap_and_resize() {
    for (w, h) in [(400., 520.), (600., 450.), (1440., 900.)] {
        let mut app = article(w, h);
        assert_eq!(app.observe().app["wrap"], true);
        app.dispatch_key_tokens("j j enter , w");
        assert_eq!(app.observe().focused_id, "diagnosis:output");
        app.assert_target_visible("diagnosis:output");
        app.assert_invariants("diagnosis");
        app.assert_region_visible("decoder");
        app.assert_invariants("decoder");
        app.dispatch_key_tokens("j , w");
        app.assert_target_visible("copy-fix");
        app.assert_invariants("copy-fix");
        for (w, h) in [(820., 600.), (320., 240.), (400., 520.)] {
            app.resize(w, h);
            assert_eq!(app.observe().focused_id, "copy-fix");
            app.assert_target_visible("copy-fix");
            app.assert_invariants("copy-fix");
        }
        app.dispatch_key_tokens("k enter");
        assert_eq!(app.observe().app["expanded"], false);
        app.assert_target_visible("diagnosis:output");
        app.assert_invariants("diagnosis");
    }
}

#[test]
fn actions_and_text_selection_copy_raw_payloads_in_every_view() {
    let report = Report::default();
    let mut h = article(980., 940.);
    h.dispatch_key_tokens("j j enter");
    for keys in ["", ", s", ", w", ", s"] {
        if !keys.is_empty() {
            h.dispatch_key_tokens(keys);
        }
        // Without wrapping, the bar of the source is a stop on the way.
        let past_bar = if h.has_target("scroll-x:update") {
            ("k k enter", "j j j y y")
        } else {
            ("k enter", "j j y y")
        };
        h.dispatch_key_tokens(past_bar.0);
        assert_eq!(h.clipboard_text().as_deref(), Some(ORIGINAL));
        h.dispatch_key_tokens(past_bar.1);
        assert_eq!(
            h.clipboard_text().as_deref(),
            Some(report.corrected.as_str())
        );
        h.dispatch_key_tokens("ctrl-t");
        for (block, text) in [
            ("text:6", ORIGINAL),
            ("text:8", &report.diagnostic.to_string()),
            ("text:10", "-  \"platform\": \"8\",\n+  \"platform\": 8,\n"),
        ] {
            h.dispatch_key_tokens("f");
            let keys = h
                .hint_keys_for(block)
                .unwrap_or_else(|| panic!("missing {block}"));
            h.dispatch_key_tokens(&keys);
            h.dispatch_key_tokens("y");
            assert_eq!(h.clipboard_text().as_deref(), Some(text));
            assert_eq!(h.observe().mode_kind, "TextCursor");
        }
        h.dispatch_key_tokens("ctrl-a y");
        let all = h.clipboard_text().unwrap();
        assert!(all.contains(ORIGINAL));
        assert!(all.contains(&report.diagnostic.to_string()));
        assert!(!all.contains("›"));
        h.dispatch_key_tokens("ctrl-t k");
        assert_eq!(h.observe().focused_id, "diagnosis:output");
    }
}

#[test]
fn wheel_and_pan_respect_their_own_axes() {
    for (dx, dy) in [(0., -75.), (-75., 0.)] {
        let mut h = article(600., 450.);
        h.dispatch_key_tokens(", w");
        let (x, y) = h.read_shell(|s, _| {
            let r = s.bounds_book.get("feedback:update").unwrap();
            (r.center().0, r.y + 66.)
        });
        h.scroll_at(x, y, dx, dy);
        let state = h.observe();
        assert_eq!(state.content_scroll["report"].offset_px > 0., dy < 0.);
        assert_eq!(state.horizontal_scroll["update"].offset_px > 0., dx < 0.);
        h.assert_invariants("update");
        h.dispatch_key_tokens(", w");
        assert!(!h.observe().horizontal_scroll.contains_key("update"));
    }
}

#[test]
fn wheel_never_activates_a_hidden_copy_action() {
    let mut h = article(600., 450.);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "copy-original");
    h.scroll_at(175., 180., 0., -800.);
    let target = h.observe().focused_id;
    assert_ne!(target, "copy-original");
    h.assert_target_visible(&target);
    h.assert_invariants(&target);
    h.dispatch_key_tokens("enter");
    assert_ne!(h.clipboard_text().as_deref(), Some(ORIGINAL));
    h.dispatch_key_tokens("shift-g j");
    assert_eq!(h.observe().focused_id, "copy-fix");
    h.scroll_at(158., 380., 0., 800.);
    assert_eq!(h.observe().focused_id, "copy-original");
    h.assert_target_visible("copy-original");
    h.assert_invariants("copy-original");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.clipboard_text().as_deref(), Some(ORIGINAL));
}

#[test]
fn return_to_a_selection_after_reading_elsewhere() {
    let mut h = article(600., 450.);
    h.dispatch_key_tokens("j ctrl-t g g v e");
    h.scroll_at(108., 137., 0., -750.);
    assert_eq!(h.observe().status_msg, "↑ Caret · Enter returns");
    h.assert_invariants("edge cue");
    h.dispatch_key_tokens("enter");
    let after = h.observe();
    assert_eq!(after.mode_kind, "TextSelection");
    assert!(after.content_scroll["report"].offset_px < 24.);
    h.dispatch_key_tokens("y ctrl-t");
    assert_eq!(h.clipboard_text().as_deref(), Some("IC"));
    assert_eq!(h.observe().focused_id, "copy-original");
    h.assert_target_visible("copy-original");
    h.assert_invariants("copy-original");
}

#[test]
fn the_long_line_scrolls_from_the_ring_on_its_bar() {
    let mut h = article(400., 520.);
    h.dispatch_key_tokens(", w j");
    assert_eq!(h.observe().focused_id, "copy-original");
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "scroll-x:update");
    h.assert_target_visible("scroll-x:update");
    for _ in 0..80 {
        h.repeat_key("l");
    }
    let state = h.observe();
    let across = &state.horizontal_scroll["update"];
    assert_eq!(across.offset_px, across.max_offset_px);
    assert_eq!(state.focused_id, "scroll-x:update");
    h.dispatch_key_tokens("0");
    assert_eq!(h.observe().horizontal_scroll["update"].offset_px, 0.);
    h.dispatch_key_tokens("$");
    assert!(h.observe().horizontal_scroll["update"].offset_px > 100.);
    h.assert_invariants("the end of the announcement");
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "diagnosis:output");
    h.dispatch_key_tokens("k , w");
    let focused = h.observe().focused_id;
    assert!(!h.has_target("scroll-x:update"));
    h.assert_target_visible(&focused);
    h.dispatch_key_tokens(", w");
    assert!(h.has_target("scroll-x:update"));
}

#[test]
fn a_short_window_shows_the_announcement_above_its_bar() {
    let mut h = article(320., 240.);
    h.dispatch_key_tokens(", w j j l l l");
    let state = h.observe();
    assert_eq!(state.focused_id, "scroll-x:update");
    assert!(state.horizontal_scroll["update"].offset_px > 0.);
    let (clip, bar) = h.read_shell(|s, _| {
        let book = &s.bounds_book;
        let clip = book.get_clip("clip:content:report").unwrap();
        (clip, book.get("scroll-x:update").unwrap())
    });
    assert!(bar.bottom() <= clip.bottom() + 1.);
    assert!(bar.y - 60. >= clip.y);
    h.assert_invariants("a bar in a short window");
}

#[test]
fn links_and_buttons_after_an_initial_screen_of_prose_are_reachable() {
    let mut h = article(320., 240.);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "copy-original");
    h.assert_target_visible("copy-original");
    h.assert_invariants("copy-original");
    h.dispatch_key_tokens("j enter");
    for keys in ["", ", w", ", w"] {
        if !keys.is_empty() {
            h.dispatch_key_tokens(keys);
        }
        assert_eq!(h.observe().focused_id, "diagnosis:output");
        h.assert_target_visible("diagnosis:output");
        h.assert_invariants("diagnosis");
        h.assert_region_visible("decoder");
        h.assert_invariants("decoder");
    }
    h.dispatch_key_tokens("j");
    h.assert_target_visible("copy-fix");
    h.assert_invariants("copy-fix");
}

#[test]
fn wheel_refreshes_jump_labels_without_leaving_hint_mode() {
    let mut h = article(600., 450.);
    h.dispatch_key_tokens("j f");
    let first = h.hint_keys_for("copy-original").unwrap();
    h.dispatch_key_tokens(first.split_whitespace().next().unwrap());
    h.scroll_at(210., 195., 0., -800.);
    assert!(h.hint_keys_for("copy-original").is_none());
    let keys = h.hint_keys_for("copy-fix").unwrap();
    h.assert_invariants("scroll with partial hint");
    h.dispatch_key_tokens(&keys);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "copy-fix");
    assert_eq!(h.clipboard_text().unwrap(), Report::default().corrected);
}

#[test]
fn keyboard_actions_reveal_a_parked_control_before_using_it() {
    for keys in ["ctrl-c", "y y", "enter"] {
        let mut h = article(400., 300.);
        h.dispatch_key_tokens("j j");
        let delta = h.read_shell(|shell, _| {
            let clip = shell.bounds_book.get_clip("clip:content:report").unwrap();
            let source = shell.bounds_book.get("feedback:update").unwrap();
            clip.center().1 - source.center().1
        });
        h.scroll_at(210., 180., 0., delta);
        assert_eq!(h.observe().focused_id, "diagnosis:output");
        assert!(
            !h.observe()
                .visible_targets
                .iter()
                .any(|s| s == "diagnosis:output")
        );
        let before = h.clipboard_text();
        h.dispatch_key_tokens(keys);
        assert_eq!(h.clipboard_text(), before);
        assert_eq!(h.observe().app["expanded"], false);
        h.assert_target_visible("diagnosis:output");
        h.assert_invariants("diagnosis");
        h.dispatch_key_tokens(keys);
        if keys == "enter" {
            assert_eq!(h.observe().app["expanded"], true);
        } else {
            assert!(h.clipboard_text().unwrap().contains("Show output"));
        }
    }
}

#[test]
fn expanded_decoder_survives_a_wide_then_narrow_resize() {
    let mut h = article(400., 520.);
    h.dispatch_key_tokens("j j enter");
    for (w, height) in [(1440., 900.), (356., 400.), (600., 450.), (360., 400.)] {
        h.resize(w, height);
        h.assert_target_visible("diagnosis:output");
        h.assert_region_visible("decoder");
        h.assert_invariants("resized disclosure");
    }
}
