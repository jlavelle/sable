use super::*;
use sable::testkit::ShellTestHarness;

fn shell(view: usize, w: f32, h: f32) -> ShellTestHarness<Colors> {
    ShellTestHarness::with_viewport(
        Colors {
            view,
            ..Colors::default()
        },
        w,
        h,
    )
}

fn focus(h: &mut ShellTestHarness<Colors>, id: &str, activate: bool) {
    h.dispatch_key_tokens(if activate { "f" } else { "shift-f" });
    let label = h
        .hint_keys_for(id)
        .unwrap_or_else(|| panic!("missing hint for {id}"));
    h.dispatch_key_tokens(&label);
}

#[test]
fn colors_obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Colors>();
    sable::testkit::verify_local_commands::<Colors>(400., 520.);
    sable::testkit::verify_local_commands::<Colors>(1440., 840.);
    sable::testkit::verify_zoomed::<Colors>();
}

#[test]
fn status_focus_marks_and_the_open_item_vary_independently() {
    for (w, h) in [(1440., 900.), (600., 450.), (400., 520.)] {
        let mut h = shell(0, w, h);
        let start = h.observe();
        assert_eq!(start.focused_id, "updates:row:ic109");
        assert_eq!(start.app["open"], "ir16");
        h.assert_target_visible(&start.focused_id);
        h.assert_region_visible("detail");
        h.assert_invariants("initial focus visible");
        h.dispatch_key_tokens("k");
        let before_mark = h.observe().focused_bounds;
        h.dispatch_key_tokens("x");
        assert_eq!(h.observe().focused_bounds, before_mark);
        h.dispatch_key_tokens("j");
        let marked = h.observe();
        assert_eq!(marked.app["open"], "ir16");
        assert_eq!(marked.focused_id, start.focused_id);
        assert_eq!(marked.selection_counts["updates"], 1);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().app["open"], "ic109");
        h.dispatch_key_tokens("j enter x");
        let open = h.observe();
        for treatment in [1, 2, 0] {
            h.dispatch_key_tokens(", p");
            let s = h.observe();
            assert_eq!(s.focused_id, "updates:row:ic108");
            assert_eq!(s.focused_bounds, open.focused_bounds);
            assert_eq!(s.selection_counts["updates"], 2);
            assert_eq!(s.app["open"], "ic108");
            assert_eq!(s.app["emphasis"], treatment);
        }
        h.dispatch_key_tokens("v k");
        assert_eq!(h.observe().visual_range, ["ic109", "ic108"]);
        h.dispatch_key_tokens("escape , s space t t");
        let s = h.observe();
        assert_eq!(s.theme, "nebula-light");
        assert_eq!(s.app["open"], "ic108");
        assert_eq!(s.selection_counts["updates"], 2);
        assert!(!s.status_msg.contains("archive"));
        assert!(s.visual_range.is_empty());
        h.dispatch_key_tokens("v j enter");
        assert_eq!(h.observe().selection_counts["updates"], 3);
        assert_eq!(h.observe().app["open"], "ic108");
        h.dispatch_key_tokens("y y");
        let payload = h.clipboard_text().unwrap();
        assert_eq!(payload.lines().count(), 3);
        assert!(!payload.contains("IR 16"));
        h.assert_invariants("marks committed");
    }
}

#[test]
fn wide_windows_keep_the_row_click_inside_the_centered_table() {
    let mut h = shell(0, 2880., 900.);
    h.click_target("updates:row:re37");
    assert_eq!(h.observe().focused_id, "updates:row:re37");
    assert_eq!(h.observe().app["open"], "ir16");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().app["open"], "re37");
    h.assert_region_visible("detail");
}

#[test]
fn responsive_table_tracks_the_column_key_and_returns_to_row_if_it_disappears() {
    let mut h = shell(0, 1000., 690.);
    h.dispatch_key_tokens("w w w w y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Delayed"));
    h.resize(400., 520.);
    assert_eq!(h.observe().focused_id, "updates:cell:ic109:state");
    h.dispatch_key_tokens("y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Delayed"));
    h.resize(1000., 690.);
    assert_eq!(h.observe().focused_id, "updates:cell:ic109:state");
    h.dispatch_key_tokens("b y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Chur"));
    h.resize(400., 520.);
    assert_eq!(h.observe().focused_id, "updates:row:ic109");
    h.dispatch_key_tokens("y y");
    assert!(h.clipboard_text().unwrap().contains("IC 109"));
    h.dispatch_key_tokens("j enter");
    for (w, v) in [(585., 400.), (600., 450.), (400., 520.), (1440., 900.)] {
        h.resize(w, v);
        assert_eq!(h.observe().focused_id, "updates:row:ic108");
        h.assert_invariants("resize focused last row");
    }
}

#[test]
fn headers_remain_visible_while_reading_the_last_sample() {
    let mut h = shell(1, 400., 520.);
    focus(&mut h, "copy-colors", false);
    let start = h.observe().focused_bounds;
    h.dispatch_key_tokens("shift-g enter");
    assert_eq!(h.observe().focused_bounds, start);
    let data = h.clipboard_text().unwrap();
    assert_eq!(data.lines().count(), COLOR_TOKENS.len());
    assert!(data.contains("scrim  #00000073"));
    h.dispatch_key_tokens("space t t enter");
    assert_ne!(h.clipboard_text().unwrap(), data);
    focus(&mut h, "view:contrast", true);
    focus(&mut h, "base:marked", false);
    let start = h.observe().focused_bounds;
    h.dispatch_key_tokens("shift-g enter , f");
    let s = h.observe();
    assert_eq!(s.focused_bounds, start);
    assert!(s.content_scroll["contrast"].offset_px > 0.);
    assert_eq!(s.app["base"], "marked");
    assert_eq!(s.app["focus_fill"], true);
    h.assert_invariants("controls pinned");
}

#[test]
fn every_role_is_present_once_and_its_hex_is_readable() {
    let mut roles: Vec<_> = palette::GROUPS
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .collect();
    let mut keys = COLOR_TOKENS.to_vec();
    roles.sort();
    keys.sort();
    assert_eq!(roles, keys);
    for theme in sable::theme::ThemeSet::builtin().iter() {
        let c = &theme.colors;
        for (role, token) in c.entries() {
            let bg = token.over(c.bg);
            let ink = palette::readable(c, bg);
            assert!(
                ink.contrast_on(bg).unwrap() >= 4.5,
                "{} {role} {ink} {bg}",
                theme.name
            );
        }
    }
}

#[test]
fn a_filter_without_results_can_be_cleared_by_either_route() {
    for command in [false, true] {
        let mut h = shell(0, 600., 450.);
        h.dispatch_key_tokens(": f i l t e r space z z z enter");
        assert_eq!(h.observe().table_scroll_status["updates"].total_rows, 0);
        if command {
            h.dispatch_key_tokens(": f i l t e r space c l e a r enter");
        } else {
            focus(&mut h, "clear-filter", true);
        }
        assert_eq!(h.observe().table_scroll_status["updates"].total_rows, 4);
        assert_eq!(h.observe().app["open"], "ir16");
        h.assert_invariants("clear filter");
    }
}

#[test]
fn visual_ranges_stop_at_table_edges_and_pointer_navigation_cancels_the_proposal() {
    for (step, edge) in [
        ("k", "ir16"),
        ("ctrl-u", "ir16"),
        ("j", "ic108"),
        ("ctrl-d", "ic108"),
    ] {
        let mut h = shell(0, 400., 520.);
        h.dispatch_key_tokens(&format!("v {step} {step} {step}"));
        let obs = h.observe();
        assert_eq!(obs.focused_id, format!("updates:row:{edge}"));
        let expected = if edge == "ir16" { 3 } else { 2 };
        assert_eq!(obs.visual_range.len(), expected);
        h.dispatch_key_tokens("y");
        assert_eq!(h.clipboard_text().unwrap().lines().count(), expected);
    }
    let mut h = shell(0, 400., 520.);
    h.dispatch_key_tokens("v k");
    h.click_target("view:roles");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().visual_range.is_empty());
    h.dispatch_key_tokens("j enter");
    assert_eq!(h.clipboard_text().unwrap().lines().count(), 29);
    h.click_target("view:updates");
    assert_eq!(h.observe().selection_counts["updates"], 0);
}

#[test]
fn filter_keeps_marks_but_copies_only_matches_and_clear_restores_all_rows() {
    for (w, height) in [(400., 520.), (640., 360.), (1440., 900.)] {
        let mut h = shell(0, w, height);
        h.dispatch_key_tokens("k x j : f i l t e r space 1 0 9 enter v enter");
        h.assert_region_visible("filter");
        assert!(h.region_text("filter").contains("109"));
        h.assert_target_visible("clear-filter");
        let obs = h.observe();
        assert_eq!(obs.selection_counts["updates"], 2);
        assert!(obs.status_msg.contains("2 marked in total · 1 in filter"));
        h.dispatch_key_tokens("y y");
        let data = h.clipboard_text().unwrap();
        assert!(data.contains("IC 109"));
        assert_eq!(data.lines().count(), 1);
        h.click_target("clear-filter");
        let obs = h.observe();
        assert_eq!(obs.table_scroll_status["updates"].total_rows, 4);
        assert!(!obs.regions.contains_key("filter"));
        assert_eq!(obs.selection_counts["updates"], 2);
        h.dispatch_key_tokens("X");
        assert_eq!(h.observe().selection_counts["updates"], 0);
    }
}

#[test]
fn filtering_away_the_row_keeps_copy_on_the_first_match() {
    for (w, height) in [(400., 520.), (640., 360.)] {
        let mut h = shell(0, w, height);
        h.dispatch_key_tokens("x : f i l t e r space b a s e l enter");
        assert_eq!(h.observe().focused_id, "updates:row:ic108");
        h.assert_target_visible("updates:row:ic108");
        h.dispatch_key_tokens("y y");
        assert!(h.clipboard_text().unwrap().contains("IC 108"));
        assert_eq!(h.observe().selection_counts["updates"], 1);
        assert_eq!(h.observe().app["open"], "ir16");
        h.assert_invariants("hidden mark");
    }

    let mut h = shell(0, 400., 520.);
    h.dispatch_key_tokens("k x j : f i l t e r space 1 0 9 enter x w w y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Delayed"));
    h.dispatch_key_tokens("escape y y");
    assert!(h.clipboard_text().unwrap().contains("IC 109"));
    assert_eq!(h.observe().selection_counts["updates"], 2);
    h.dispatch_key_tokens("X");
    assert_eq!(h.observe().selection_counts["updates"], 0);
}

#[test]
fn a_range_keeps_the_detail_and_retires_the_open_shortcut() {
    let mut h = shell(0, 400., 520.);
    let row = h.assert_target_visible("updates:row:ic109");
    for keys in ["v k", "w", "f", "y", "/"] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.assert_target_visible("updates:row:ic109"), row, "{keys}");
        if keys == "v k" {
            h.dispatch_key_tokens("enter");
            assert_eq!(h.observe().app["open"], "ir16");
            assert_eq!(h.observe().selection_counts["updates"], 2);
        } else {
            h.dispatch_key_tokens("escape");
        }
    }
}

#[test]
fn an_empty_filter_changes_only_the_rows() {
    for (w, height) in [(640., 360.), (900., 630.), (400., 520.)] {
        let mut h = shell(0, w, height);
        h.dispatch_key_tokens("g g");
        let above = h.assert_region_visible("detail");
        let table = h.assert_target_visible("updates:row:ir16").y;
        h.dispatch_key_tokens(": f i l t e r space 0 enter");
        assert_eq!(h.assert_region_visible("detail"), above, "{w}");
        assert_eq!(h.assert_target_visible("updates:row:ir16").y, table, "{w}");
        h.dispatch_key_tokens(": f i l t e r space 1 0 9 enter");
        let clear = h.assert_target_visible("clear-filter");
        let detail = h.assert_region_visible("detail");
        h.dispatch_key_tokens(": f i l t e r space z z z enter");
        assert_eq!(h.assert_target_visible("clear-filter"), clear, "{w}");
        assert_eq!(h.assert_region_visible("detail"), detail, "{w}");
        assert!(h.region_text("filter").contains("No trains match “zzz”"));
    }
}
