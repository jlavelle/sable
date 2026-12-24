use super::*;
use sable::testkit::ShellTestHarness;

#[test]
fn focus_moves_without_changing_the_specimen() {
    let mut shell = ShellTestHarness::new(Typography::default());
    shell.dispatch_key_tokens("l");
    let state = shell.observe();
    assert_eq!(state.focused_id, "view:scale");
    assert_eq!(state.app["show_scale"], false);
    shell.dispatch_key_tokens("enter");
    assert_eq!(shell.observe().app["show_scale"], true);
    shell.dispatch_key_tokens("h x");
    assert_eq!(shell.observe().app["show_scale"], false);
    shell.assert_invariants("article restored");
}

#[test]
fn typography_obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Typography>();
    sable::testkit::verify_local_commands::<Typography>(320., 360.);
    sable::testkit::verify_local_commands::<Typography>(1440., 840.);
    sable::testkit::verify_zoomed::<Typography>();
}

#[test]
fn status_clears_ten_seconds_after_the_latest_action() {
    use std::time::Duration;
    let mut h = ShellTestHarness::new(Typography::default());
    let ready = h.observe().status_msg;
    h.dispatch_key_tokens("y y");
    let notice = h.observe().status_msg;
    assert_ne!(notice, ready);
    h.advance_time(Duration::from_secs(8));
    h.dispatch_key_tokens("y y");
    h.advance_time(Duration::from_secs(9));
    assert_eq!(h.observe().status_msg, notice);
    h.advance_time(Duration::from_secs(1));
    assert_eq!(h.observe().status_msg, ready);
}

fn open(view: &str, w: f32, h: f32) -> ShellTestHarness<Typography> {
    let app = Typography {
        view: VIEWS.iter().position(|(name, _)| *name == view).unwrap(),
        ..Default::default()
    };
    ShellTestHarness::with_viewport(app, w, h)
}

fn hint(h: &mut ShellTestHarness<Typography>, id: &str, activate: bool) {
    h.dispatch_key_tokens(if activate { "f" } else { "shift-f" });
    let keys = h
        .hint_keys_for(id)
        .unwrap_or_else(|| panic!("{id} is outside the viewport"));
    h.dispatch_key_tokens(&keys);
}

#[test]
fn article_focus_follows_overflow_and_recovers_on_resize() {
    let mut h = open("article", 1440., 900.);
    h.dispatch_key_tokens("j");
    let fitted = h.observe();
    assert_eq!(fitted.content_scroll["article"].max_offset_px, 0.);
    assert_eq!(fitted.focused_id, "view:article");
    assert!(
        !fitted
            .visible_targets
            .iter()
            .any(|id| id == "scroll:article")
    );
    h.dispatch_key_tokens("shift-f");
    assert!(h.hint_keys_for("scroll:article").is_none());
    h.dispatch_key_tokens("escape");

    h.resize(820., 520.);
    assert_eq!(h.observe().focused_id, "view:article");
    h.dispatch_key_tokens("j");
    let reading = h.observe();
    assert_eq!(reading.focused_id, "scroll:article");
    assert_eq!(reading.content_scroll["article"].offset_px, 0.);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().content_scroll["article"].offset_px, 48.);
    h.resize(1440., 900.);
    assert_eq!(h.observe().focused_id, "view:article");
    h.assert_invariants("focused article now fits");

    // The toolbar wraps in two rows here. Returning through both rows must
    // use the new position of Article, not a stale column from the old size.
    h.resize(400., 520.);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "view:inline");
    h.dispatch_key_tokens("j j k k k");
    assert_eq!(h.observe().focused_id, "view:article");
    h.resize(820., 520.);
    h.dispatch_key_tokens("shift-f");
    assert!(h.hint_keys_for("scroll:article").is_some());
    h.resize(1440., 900.);
    assert!(h.hint_keys_for("scroll:article").is_none());
    h.dispatch_key_tokens("escape j");
    assert_eq!(h.observe().focused_id, "view:article");
    h.assert_invariants("hints survive resize");
}

#[test]
fn reading_cue_only_appears_while_the_article_has_focus() {
    let mut h = open("article", 820., 680.);
    let toolbar = h.observe().status_msg;
    h.dispatch_key_tokens("ctrl-+ ctrl-+ ctrl-+ j");
    assert_eq!(h.observe().focused_id, "scroll:article");
    assert!(h.observe().status_msg.contains("j/k scroll"));
    h.dispatch_key_tokens("k");
    assert_eq!(h.observe().focused_id, "view:article");
    assert_eq!(h.observe().status_msg, toolbar);
    h.dispatch_key_tokens("j j ? escape");
    let returned = h.observe();
    assert_eq!(returned.focused_id, "scroll:article");
    assert!(returned.status_msg.contains("j/k scroll"));
    assert_eq!(returned.content_scroll["article"].offset_px, 48.);
    h.dispatch_key_tokens("ctrl-0");
    assert_eq!(h.observe().focused_id, "view:article");
    assert_eq!(h.observe().status_msg, "Zoom 100%");
    h.advance_time(std::time::Duration::from_secs(10));
    assert_eq!(h.observe().status_msg, toolbar);
}

#[test]
fn narrow_views_restore_their_own_position_and_reach_the_final_line() {
    for (w, height) in [(400., 520.), (600., 450.)] {
        let mut h = open("article", w, height);
        h.dispatch_key_tokens("shift-g");
        let pos = h.observe().content_scroll["article"].clone();
        assert!(
            pos.offset_px > 0. && (pos.offset_px - pos.max_offset_px).abs() < 1.,
            "{pos:?}"
        );
        h.assert_region_visible("follow-up");
        h.dispatch_key_tokens("l enter");
        assert_eq!(h.observe().content_scroll["scale"].offset_px, 0.);
        h.assert_region_visible("Title");
        h.dispatch_key_tokens("shift-g");
        h.assert_region_visible("Code");
        h.dispatch_key_tokens("h enter");
        assert_eq!(h.observe().content_scroll["article"], pos);
        h.assert_region_visible("follow-up");
        h.dispatch_key_tokens("l enter");
        h.assert_region_visible("Code");
        h.assert_invariants("independent scroll areas");
    }
}

#[test]
fn overflow_shortcuts_reveal_the_sample_they_change() {
    for (w, height) in [(400., 520.), (600., 450.)] {
        let mut h = open("fit", w, height);
        h.dispatch_key_tokens(", w");
        h.assert_region_visible("long-source");
        h.dispatch_key_tokens(", d");
        h.assert_target_visible("file:109");
        h.assert_region_visible("end");
        h.assert_region_visible("middle");
        h.dispatch_key_tokens(", w g g shift-g");
        hint(&mut h, "scroll-x:lookup", false);
        h.dispatch_key_tokens("l");
        assert!(h.observe().horizontal_scroll["lookup"].offset_px > 0.);
        h.dispatch_key_tokens(", r");
        h.assert_target_visible("reveal");
        h.assert_region_visible("full-name");
        h.dispatch_key_tokens("shift-g , r");
        h.assert_target_visible("reveal");
        h.assert_invariants("collapse from the source sample");
    }
}

#[test]
fn a_held_key_reads_to_the_end_of_the_article_and_stops() {
    let mut h = open("article", 400., 520.);
    hint(&mut h, "scroll:article", false);
    h.dispatch_key_tokens("j");
    for _ in 0..200 {
        h.repeat_key("j");
    }
    let state = h.observe();
    let scroll = &state.content_scroll["article"];
    assert_eq!(scroll.offset_px, scroll.max_offset_px);
    assert_eq!(state.focused_id, "scroll:article");
}

#[test]
fn overflow_retains_departure_and_source_through_reflow() {
    let mut h = open("fit", 1440., 900.);
    h.dispatch_key_tokens(", d , r");
    for (w, height, scale) in [(400., 520., 1.), (600., 450., 2.), (1440., 900., 1.)] {
        h.resize(w, height);
        h.set_display_scale(scale);
        let observation = h.observe();
        assert_eq!(observation.display_scale, scale);
        assert_eq!(observation.viewport, [w, height]);
        let state = observation.app;
        assert_eq!(state["file"], 1);
        assert_eq!(state["expanded"], true);
        assert_eq!(h.region_text("full-name"), FILES[1]);
        h.assert_invariants("resized filename");
    }
    h.dispatch_key_tokens("shift-g");
    hint(&mut h, "scroll-x:lookup", false);
    h.dispatch_key_tokens("l l h");
    assert!(h.observe().horizontal_scroll["lookup"].offset_px > 0.);
    h.dispatch_key_tokens(", w shift-g");
    assert_eq!(h.observe().app["wrap"], true);
    assert_eq!(h.region_text("long-source"), LONG_SOURCE);
}

#[test]
fn local_shortcuts_from_elsewhere_in_the_pane_reveal_the_result() {
    let mut h = open("inline", 400., 520.);
    h.dispatch_key_tokens("shift-g , o");
    h.assert_region_visible("platform-details");
    h.assert_invariants("details from the weights sample");

    let mut h = open("layout", 400., 520.);
    for (keys, region) in [("shift-g , u", "proportional"), (", n", "normal-leading")] {
        h.dispatch_key_tokens(keys);
        h.assert_region_visible(region);
        h.assert_invariants(keys);
    }
    h.dispatch_key_tokens("g g , p");
    h.read_shell(|s, _| {
        let area = s.bounds_book.get_clip("clip:content:layout").unwrap();
        let sample = s.bounds_book.get("feedback:spacing-example").unwrap();
        // With narrow text the example can be taller than the pane. Its
        // heading and the current gap measurements must remain readable.
        assert!(sample.y >= area.y);
        assert!(sample.y + sample.h.min(area.h - 12.) <= area.bottom() + 1.);
    });
    h.resize(400., 820.);
    h.dispatch_key_tokens("g g , p");
    h.assert_region_visible("spacing-example");
    h.assert_invariants("spacing");
}

#[test]
fn unicode_keeps_combining_marks_spaces_and_joiners_when_copied() {
    let mut h = open("unicode", 600., 450.);
    h.dispatch_key_tokens(", f ctrl-+ ctrl-+ ctrl-+ , n ctrl-t ctrl-a y");
    assert_eq!(h.observe().app["wrap_scripts"], true);
    let copied = h.clipboard_text().unwrap();
    for (name, sample, _) in SCRIPTS {
        assert!(copied.contains(sample), "{name}");
    }
    assert!(copied.contains("Cafe\u{301}"));
    assert!(copied.contains("IC\u{a0}108"));
    assert!(copied.contains("👩🏽‍💻"));
    h.assert_invariants("Unicode copy");
}

#[test]
fn departure_update_and_measure_are_independent() {
    let mut h = open("layout", 400., 520.);
    assert!(h.region_text("proportional").contains("11:11"));
    h.dispatch_key_tokens(", u , n , p");
    assert!(h.region_text("proportional").contains("20:08"));
    let state = h.observe().app;
    for key in ["compact", "narrow", "updated"] {
        assert_eq!(state[key], true);
    }
    h.dispatch_key_tokens(", p");
    assert_eq!(h.observe().app["compact"], false);
    assert_eq!(h.observe().app["narrow"], true);
    h.dispatch_key_tokens("shift-g");
    h.assert_region_visible("Error");
    h.assert_invariants("updated board and states");
}

#[test]
fn compare_roles_preserves_code_when_returning_to_context() {
    let mut h = open("scale", 600., 450.);
    h.dispatch_key_tokens(", t");
    assert!(h.region_text("Code").contains(COMPARISON));
    h.dispatch_key_tokens(", t , f shift-g");
    assert!(h.region_text("Code").contains(CODE));
    h.assert_region_visible("Code");
}

#[test]
fn help_at_small_sizes_scrolls_independently_and_restores_focus() {
    let mut h = open("fit", 400., 520.);
    h.dispatch_key_tokens("shift-g");
    let previous = h.observe();
    h.dispatch_key_tokens("? shift-g");
    let help = h.observe();
    let pos = &help.content_scroll["help:nav"];
    assert!(pos.offset_px > 0. && (pos.offset_px - pos.max_offset_px).abs() < 1.);
    h.assert_invariants("end of help");
    hint(&mut h, "help:tab:local", true);
    assert_eq!(h.observe().content_scroll["help:local"].offset_px, 0.);
    h.dispatch_key_tokens("escape");
    let restored = h.observe();
    assert_eq!(restored.focused_id, previous.focused_id);
    assert_eq!(restored.content_scroll, previous.content_scroll);
    h.assert_invariants("restored from help");
}

#[test]
fn text_hints_reach_the_semibold_sample_without_changing_navigation() {
    let mut h = open("inline", 1000., 700.);
    let targets = h.observe().visible_targets;
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert!(h.observe().active_hints.is_empty());
    h.dispatch_key_tokens("f");
    assert_eq!(h.observe().mode_kind, "TextHint");
    assert!(h.hint_keys_for("text:8").is_some());
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    hint(&mut h, "text:8", true);
    h.dispatch_key_tokens("v e");
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert_eq!(h.observe().focused_id, "view:inline");
    assert_eq!(h.observe().visible_targets, targets);

    hint(&mut h, "text:7", true);
    h.dispatch_key_tokens("w v $ ctrl-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("Semibold"));
    hint(&mut h, "text:8", true);
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some(COMPARISON));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "view:inline");
    h.assert_invariants("semibold copied");
}

#[test]
fn text_cursor_starts_near_the_link_and_preserves_its_action() {
    for width in [400., 1000.] {
        let mut h = open("inline", width, 700.);
        hint(&mut h, "notice:details", false);
        h.dispatch_key_tokens("v y");
        assert_eq!(h.clipboard_text().unwrap(), notice_text());
        assert_eq!(h.observe().focused_id, "notice:details");
        assert_eq!(h.observe().mode_kind, "TextCursor");
        h.dispatch_key_tokens("v w e y");
        assert_eq!(h.clipboard_text().as_deref(), Some("View platform"));
        h.dispatch_key_tokens("v w escape");
        assert_eq!(h.observe().mode_kind, "TextCursor");
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().mode_kind, "UiNormal");
        assert_eq!(h.observe().focused_id, "notice:details");
        assert_eq!(h.observe().app["details"], false);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().app["details"], true);
        h.assert_invariants("link restored");
    }
}

#[test]
fn text_selection_across_wrapped_lines_follows_the_caret_and_preserves_source() {
    let mut h = open("article", 400., 520.);
    h.dispatch_key_tokens("v v e y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Field"));
    hint(&mut h, "text:3", true);
    h.dispatch_key_tokens("v j $ y");
    let two_rows = h.clipboard_text().unwrap();
    assert!(INTRO.starts_with(&two_rows), "{two_rows:?}");
    assert!(two_rows.len() > 40 && two_rows.len() < INTRO.len());
    h.dispatch_key_tokens("v shift-g");
    assert!(h.observe().content_scroll["article"].offset_px > 0.);
    h.dispatch_key_tokens("g g");
    assert_eq!(h.observe().content_scroll["article"].offset_px, 0.);
    h.dispatch_key_tokens("ctrl-a y");
    let all = h.clipboard_text().unwrap();
    assert!(all.starts_with(&format!("{LABEL}\n{TITLE}\n")), "{all:?}");
    assert!(all.contains(&format!("{INTRO}\n{HEADING}\n{BODY}")));
    assert!(all.ends_with(FOLLOW_UP));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert_eq!(h.observe().content_scroll["article"].offset_px, 0.);
    h.assert_invariants("whole article");
}

#[test]
fn the_link_opens_the_details_and_copies_its_own_text() {
    let mut h = open("inline", 400., 520.);
    hint(&mut h, "notice:details", false);
    h.dispatch_key_tokens("enter y y");
    assert_eq!(h.observe().app["details"], true);
    assert_eq!(h.observe().focused_id, "notice:details");
    assert_eq!(h.clipboard_text().as_deref(), Some(DETAILS));
    h.dispatch_key_tokens(", s");
    assert!(h.observe().status_msg.contains("undefined"));
    h.assert_invariants("link and notice");
}

#[test]
fn a_double_click_on_text_help_preserves_the_selected_phrase() {
    // Over both the end of the announcement and the labels below it.
    for (x, y) in [(170., 296.), (144., 317.), (106., 383.)] {
        let mut h = open("inline", 400., 520.);
        hint(&mut h, "notice:details", false);
        h.dispatch_key_tokens("ctrl-t v w e ?");
        assert_eq!(h.observe().status_msg, "Esc back to text");
        h.double_click_at(x, y);
        assert_eq!(h.observe().mode_kind, "TextSelection");
        assert_ne!(h.observe().status_msg, "Esc back to text");
        h.dispatch_key_tokens("ctrl-c");
        assert_eq!(h.clipboard_text().as_deref(), Some("View platform"));
    }
}

#[test]
fn zoom_keeps_the_line_that_was_at_the_top() {
    for (width, height) in [(800., 700.), (1200., 600.)] {
        let mut h = open("article", width, height);
        h.set_zoom(150);
        hint(&mut h, "scroll:article", false);
        h.dispatch_key_tokens("ctrl-d");
        let line = h.top_line("article");
        for percent in [160, 200, 120, 150] {
            h.set_zoom(percent);
            let now = h.top_line("article");
            assert!(
                now.contains(&line.start),
                "{width}x{height} at {percent}%: {line:?} became {now:?}"
            );
        }
        h.dispatch_key_tokens("shift-g ctrl-+ ctrl-+");
        let scroll = &h.observe().content_scroll["article"];
        assert_eq!(scroll.offset_px, scroll.max_offset_px);
    }
}
