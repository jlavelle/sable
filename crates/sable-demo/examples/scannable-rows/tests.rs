use super::*;
use sable::testkit::ShellTestHarness;
#[test]
fn laws() {
    sable::testkit::verify_app_laws::<Board>();
    sable::testkit::verify_local_commands::<Board>(320., 360.);
    sable::testkit::verify_local_commands::<Board>(1440., 840.);
    sable::testkit::verify_zoomed::<Board>();
}

#[test]
fn all_six_can_be_compared_and_updated_in_place() {
    for (w, h) in [
        (320., 360.),
        (400., 520.),
        (400., 900.),
        (539., 420.),
        (540., 420.),
        (640., 360.),
        (1440., 900.),
        (1918., 1155.),
    ] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), w, h);
        let before =
            timetable().map(|t| h.assert_target_visible(&format!("departures:row:{}", t.id)));
        // Bern Wankdorf takes 81 px in the compact board. The header
        // target spans the same ink area plus the cell's horizontal padding.
        let name = h.assert_target_visible("departures:col:destination");
        assert!(name.w >= 87., "Destination too narrow at {w}: {name:?}");
        let end = h.observe().target_bounds["departures:row:ic109"]
            .clip
            .unwrap()
            .bottom();
        let last = before.last().unwrap();
        assert!(
            end - last.bottom() <= last.h,
            "Footer at {end}, last row {last:?}"
        );
        assert_eq!(h.observe().focused_id, "departures:row:ic3");
        h.dispatch_key_tokens(", u");
        assert_eq!(
            before,
            timetable().map(|t| h.assert_target_visible(&format!("departures:row:{}", t.id)))
        );
        assert_eq!(h.observe().focused_id, "departures:row:ic3");
        h.dispatch_key_tokens("j j enter");
        assert_eq!(h.observe().app["open"], "IR 36");
        assert!(h.region_text("train").contains("Platform 12"));
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "departures:row:ir36");
        h.assert_invariants("departures");
    }
}

// Train is intentionally between Destination and Platform, and is not sortable.
#[test]
fn sort_follows_the_cell_key_through_non_sortable_columns() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 540., 450.);
    h.dispatch_key_tokens("w w w w s");
    assert!(
        h.target_label("departures:col:platform").contains('▲'),
        "{}",
        h.target_label("departures:col:platform")
    );
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "departures:cell:ir15:platform");
    h.dispatch_key_tokens("b s");
    assert_eq!(h.observe().status_msg, "Cannot sort by train");
    assert!(h.target_label("departures:col:platform").contains('▲'));
    h.dispatch_key_tokens(": s o r t space t r a i n enter");
    assert_eq!(h.observe().status_msg, "Cannot sort by train");
    assert!(h.target_label("departures:col:platform").contains('▲'));
}

#[test]
fn the_same_platform_is_copied_on_either_side_of_the_breakpoint() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 540., 450.);
    h.dispatch_key_tokens(", u j w w w w y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("11"));
    h.resize(539., 450.);
    h.dispatch_key_tokens("y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("11"));
    h.resize(540., 450.);
    h.dispatch_key_tokens("b y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("IR 15"));
    h.resize(539., 450.);
    assert_eq!(h.observe().focused_id, "departures:row:ir15");
    h.dispatch_key_tokens("y y");
    assert_eq!(
        h.clipboard_text().unwrap().trim(),
        "07:27  Bern Wankdorf  IR 15  Platform 11  Delayed"
    );
}

#[test]
fn compare_both_basel_trains_and_return_to_the_row_that_opened() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(": f i l t e r space b a s e l enter");
    assert!(h.region_text("filter").contains("3 of 6"));
    for (id, service) in [("ic3", "Cancelled"), ("ir36", "On time")] {
        let row = format!("departures:row:{id}");
        let r = h.assert_target_visible(&row);
        h.double_click_at(r.x + r.w / 2., r.y + r.h / 2.);
        assert_eq!(h.observe().app["status"], service);
        assert_eq!(h.observe().overlay_stack, [format!("details:{id}")]);
        h.click_target("back");
        assert_eq!(h.observe().focused_id, row);
    }
    h.dispatch_key_tokens(": f i l t e r space q q q enter");
    assert!(h.region_text("filter").contains("No matches"));
    h.click_target("clear");
    assert!(h.has_target("departures:row:ir15"));
    h.assert_invariants("filtered train");
}

#[test]
fn filtering_bern_keeps_only_the_bern_train_even_after_a_service_update() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    for change in ["", ", u : f i l t e r space 1 8 9 enter"] {
        if !change.is_empty() {
            h.dispatch_key_tokens(change);
        }
        h.dispatch_key_tokens(": f i l t e r space b e r n enter");
        assert_eq!(h.observe().table_scroll_status[TABLE].total_rows, 1);
        assert_eq!(h.observe().focused_id, "departures:row:ir15");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().app["open"], "IR 15");
        h.dispatch_key_tokens("escape");
    }
}

#[test]
fn clearing_a_filter_that_hid_every_train_restores_the_enter_shortcut() {
    for clear in [
        "",
        "enter",
        ": f i l t e r space c l e a r enter",
        "space s c",
        "space space c l e a r enter",
    ] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
        h.dispatch_key_tokens(": f i l t e r space q q enter");
        assert_eq!(h.observe().focused_id, "clear");
        if clear.is_empty() {
            h.click_target("clear");
        } else {
            h.dispatch_key_tokens(clear);
        }
        assert_eq!(h.observe().focused_id, "departures:row:ic108", "{clear}");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().app["open"], "IC 108");
    }
}

#[test]
fn saved_focus_tracks_the_original_column_through_a_dialog_or_search() {
    for temporary in ["enter", "/ u p d"] {
        for (move_to, expected) in [("w w w w", Some("11")), ("w w w", None)] {
            let mut h = ShellTestHarness::with_viewport(Board::default(), 540., 450.);
            h.dispatch_key_tokens(&format!(", u j {move_to} {temporary}"));
            h.resize(539., 450.);
            h.dispatch_key_tokens("escape y y");
            if expected.is_some() {
                assert_eq!(h.observe().focused_id, "departures:cell:ir15:platform");
                assert_eq!(h.clipboard_text().as_deref(), expected, "{temporary}");
            } else {
                assert_eq!(h.observe().focused_id, "departures:row:ir15");
                assert!(h.clipboard_text().unwrap().contains("IR 15"));
            }
        }
    }
}
#[test]
fn sort_reveals_the_same_key_in_a_short_filtered_table() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens("g g : f i l t e r space 0 7 enter");
    h.click_target("departures:col:time");
    h.click_target("departures:col:time");
    h.assert_target_visible("departures:row:ic108");
    h.assert_invariants("time reversed");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().app["open"], "IC 108");
}

#[test]
fn a_filter_from_the_update_button_directs_enter_to_the_result() {
    for miss in [false, true] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
        h.click_target("update");
        assert_eq!(h.observe().app["updated"], true);
        if miss {
            h.dispatch_key_tokens(": f i l t e r space z z z enter");
            assert_eq!(h.observe().focused_id, "clear");
        }
        h.dispatch_key_tokens(": f i l t e r space b e r n enter enter");
        assert_eq!(h.observe().app["open"], "IR 15");
        assert_eq!(h.observe().app["updated"], true);
        assert!(h.region_text("train").contains("Platform 11"));
    }
}

#[test]
fn clearing_the_filter_retires_the_previous_query() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 640., 360.);
    h.dispatch_key_tokens(": f i l t e r space z z z enter");
    assert!(h.observe().status_msg.contains("zzz"));
    h.click_target("clear");
    assert_eq!(h.observe().focused_id, "departures:row:ic108");
    assert_eq!(h.observe().status_msg, "Cleared :filter on departures");
}

#[test]
fn each_service_explains_whether_it_will_run() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 640., 520.);
    for train in timetable() {
        h.click_target(&format!("departures:row:{}", train.id));
        h.dispatch_key_tokens("enter");
        let expected = match train.service() {
            Service::Cancelled => "will not run",
            Service::Delayed => "delayed by 6 minutes",
            Service::OnTime => "at the scheduled time",
        };
        let shown = h.region_text("train");
        assert!(shown.contains(expected), "{}: {shown}", train.id);
        h.dispatch_key_tokens("escape");
    }
}

#[test]
fn searching_for_a_name_opens_the_train_that_shows_it() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens("/ B e r n enter");
    assert_eq!(h.observe().focused_id, "departures:row:ir15");
    // Update Bern also says the name. The nearest match comes first.
    h.dispatch_key_tokens("n");
    assert_eq!(h.observe().focused_id, "update");
    h.dispatch_key_tokens("shift-n enter");
    assert_eq!(h.observe().app["open"], "IR 15");
}

#[test]
fn repeated_search_counts_matches_without_internal_ids() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens("/ B a s e l enter n");
    let status = h.observe().status_msg;
    assert!(
        status.starts_with("/Basel · ") && status.ends_with(" of 3"),
        "{status}"
    );
    assert!(!status.contains("row:"));
}

#[test]
fn a_second_click_on_a_row_is_requested_without_its_key() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 640., 360.);
    h.dispatch_key_tokens("ctrl-t w v e y");
    h.click_target("departures:row:ir36");
    assert_eq!(h.observe().status_msg, "Click again for this row");
    h.click_target("departures:row:ir36");
    assert_eq!(h.observe().focused_id, "departures:row:ir36");
    assert!(!h.observe().status_msg.contains("Click again"));
}

#[test]
fn every_departure_and_its_details_are_exact() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 1440., 900.);
    h.dispatch_key_tokens("g g enter");
    assert_eq!(
        h.screen_text(),
        "Zürich HB departures\t14 May\n07:18\tBasel SBB\tIC 108\t8\tOn time\n07:20\tLuzern\tIR 26\t4\tOn time\n07:24\tBasel SBB\tIC 3\t6\tCancelled\n07:27\tBern\tIR 15\t7\tDelayed\n07:31\tBasel SBB\tIR 36\t12\tOn time\n07:36\tChur\tIC 109\t3\tOn time\nBasel SBB\nPlatform 8\tOn time\nLeaves at the scheduled time."
    );
    assert_eq!(
        h.overlay_heading(),
        "IC 108   ·   07:18\nZürich HB · 14 May"
    );
}

#[test]
fn platforms_sort_as_numbers() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    h.dispatch_key_tokens(": s o r t space p l a t f o r m enter g g");
    assert_eq!(h.observe().focused_id, "departures:row:ic109");
}

#[test]
fn a_double_click_on_any_cell_opens_the_departure() {
    for (w, height) in [(320., 360.), (400., 520.), (900., 630.)] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), w, height);
        let row = h.assert_target_visible("departures:row:ir26");
        for step in 1..30 {
            let mut h = ShellTestHarness::with_viewport(Board::default(), w, height);
            h.double_click_at(row.x + row.w * step as f32 / 30., row.center().1);
            assert_eq!(h.observe().overlay_stack, ["details:ir26"], "{w} {step}");
        }
    }
}

#[test]
fn a_pane_key_with_nowhere_to_go_keeps_the_row() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    h.dispatch_key_tokens("j j");
    let row = h.observe().focused_id;
    for key in ["ctrl-h", "ctrl-j", "ctrl-l"] {
        h.dispatch_key_tokens(key);
        assert_eq!(h.observe().focused_id, row, "{key}");
    }
    h.dispatch_key_tokens(": f i l t e r space q q enter");
    assert_eq!(h.observe().focused_id, "clear");
    h.dispatch_key_tokens("ctrl-l");
    assert_eq!(h.observe().focused_id, "clear");
}

#[test]
fn destinations_sort_by_name() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    h.click_target("departures:col:destination");
    let text = h.screen_text();
    let bern = text.find("Bern").unwrap();
    assert!(bern < text.find("Chur").unwrap(), "{text}");
}

#[test]
fn an_update_keeps_the_filter_and_renames_its_command() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(": f i l t e r space b e r n enter ,");
    let before = h.observe().local_commands.unwrap()[&'u'].clone();
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().table_scroll_status[TABLE].total_rows, 1);
    h.dispatch_key_tokens(",");
    assert_ne!(h.observe().local_commands.unwrap()[&'u'], before);
}

#[test]
fn a_long_filter_takes_one_line() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    let y = |h: &mut ShellTestHarness<Board>| h.target_bounds("clear").y;
    h.dispatch_key_tokens(": f i l t e r space q enter");
    let short = y(&mut h);
    h.dispatch_app_msg(Msg::Clear);
    let long = "q w e r t y u i o p ".repeat(6);
    h.dispatch_key_tokens(&format!(": f i l t e r space {long} enter"));
    assert_eq!(y(&mut h), short);
}

#[test]
fn times_sort_from_the_earliest_and_back() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    for first in ["ic108", "ic109"] {
        h.click_target("departures:col:time");
        h.click_target("departures:row:ic3");
        h.dispatch_key_tokens("g g");
        assert_eq!(h.observe().focused_id, format!("departures:row:{first}"));
    }
}

#[test]
fn clearing_a_filter_keeps_the_service_update() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    h.dispatch_key_tokens(", u : f i l t e r space b e r n enter");
    h.click_target("clear");
    assert_eq!(h.observe().app["updated"], true);
    assert!(h.screen_text().contains("Bern Wankdorf\tIR 15\t11"));
}

#[test]
fn the_update_button_offers_the_opposite_change() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    for label in ["Update Bern", "Reset Bern", "Update Bern"] {
        assert_eq!(h.target_label("update"), label);
        h.click_target("update");
    }
}

#[test]
fn each_service_has_one_exact_explanation() {
    for (id, note) in [
        ("ic3", "Cancelled\nThis service will not run."),
        ("ir15", "Delayed\nDeparture delayed by 6 minutes."),
        ("ir26", "On time\nLeaves at the scheduled time."),
    ] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
        h.click_target(&format!("departures:row:{id}"));
        h.dispatch_key_tokens("enter");
        let text = h.region_text("train");
        assert!(text.ends_with(note), "{text}");
    }
}

#[test]
fn a_departure_opens_with_o_and_ignores_the_scroll_key() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    let row = h.observe().focused_id;
    assert!(row.starts_with("departures:row:"), "{row}");
    h.dispatch_key_tokens("shift-k");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.observe().focused_id, row);
    h.dispatch_key_tokens("o");
    assert_eq!(h.observe().overlay_stack.len(), 1);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, row);
}
