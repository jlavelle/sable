use super::*;
use sable::testkit::ShellTestHarness;
#[test]
fn laws() {
    sable::testkit::verify_app_laws::<Desk>();
    sable::testkit::verify_local_commands::<Desk>(320., 360.);
    sable::testkit::verify_local_commands::<Desk>(1440., 840.);
    sable::testkit::verify_zoomed::<Desk>();
}

fn marked() -> ShellTestHarness<Desk> {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("x j x j j x g g { l enter }");
    assert_eq!(h.observe().selection_counts[TABLE], 3);
    assert!(h.region_text("scope").contains("#182"));
    assert!(!h.has_target("reports:row:182"));
    h
}
#[test]
fn filtering_by_eli_excludes_a_marked_blue_notebook_for_jules_martin() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("x j j x : f i l t e r space e l i enter , r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185]));
    h.dispatch_key_tokens("l enter");
    h.read_app(|a| assert_eq!(a.calls, [vec![185]]));
    assert_eq!(h.observe().selection_counts[TABLE], 1);
}

#[test]
fn correcting_a_missing_id_restores_the_mark_shortcut() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens(": f i l t e r space # 1 8 9 enter");
    assert_eq!(h.observe().focused_id, "clear");
    h.dispatch_key_tokens(": f i l t e r space # 1 8 4 enter");
    assert_eq!(h.observe().focused_id, "reports:check:184");
    h.dispatch_key_tokens("x , r");
    assert_eq!(h.observe().app["review"], serde_json::json!([184]));
}

#[test]
fn failed_and_hidden_marks_are_not_cleared_with_the_success() {
    let mut h = marked();
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185, 184]));
    assert_eq!(h.observe().focused_id, "confirm:cancel");
    h.dispatch_key_tokens("l enter");
    h.read_app(|app| assert_eq!(app.calls, vec![vec![185, 184]]));
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    assert_eq!(h.target_label("review"), "Retry #184");
    h.click_target("review");
    h.click_target("confirm:accept");
    h.read_app(|app| assert_eq!(app.calls, vec![vec![185, 184], vec![184]]));
    assert_eq!(h.observe().selection_counts[TABLE], 1);
    h.click_target("hidden");
    assert_eq!(h.observe().focused_id, "reports:check:182");
    h.dispatch_key_tokens("y y");
    let clip = h.clipboard_text().unwrap();
    assert!(clip.contains("Bike keys") && !clip.contains("backpack"));
    h.assert_invariants("hidden mark survived");
}

#[test]
fn a_reorder_does_not_replace_the_reports_in_an_open_review() {
    let mut h = marked();
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185, 184]));
    h.dispatch_app_msg(Msg::Reorder);
    assert_eq!(h.observe().app["first"], 180);
    assert_eq!(h.observe().app["review"], serde_json::json!([185, 184]));
    h.dispatch_key_tokens("l enter");
    h.dispatch_app_msg(Msg::Submit(1));
    h.read_app(|a| assert_eq!(a.calls, vec![vec![185, 184]]));
    h.dispatch_key_tokens("space s c");
    h.dispatch_key_tokens("y y");
    let clip = h.clipboard_text().unwrap();
    assert!(
        clip.contains("#182")
            && clip.contains("#184")
            && !clip.contains("#185")
            && !clip.contains("#181")
    );
}

#[test]
fn a_claim_retires_the_decision_even_if_the_old_confirm_message_arrives_late() {
    let mut h = marked();
    h.dispatch_key_tokens(", r l");
    h.dispatch_app_msg(Msg::Taken);
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_app_msg(Msg::Submit(1));
    h.repeat_key("enter");
    h.read_app(|a| assert!(a.calls.is_empty()));
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    h.dispatch_key_tokens(", r");
    h.dispatch_app_msg(Msg::Submit(1));
    h.read_app(|a| assert!(a.calls.is_empty()));
    h.dispatch_key_tokens("l enter");
    h.read_app(|a| assert_eq!(a.calls, vec![vec![185]]));
}

#[test]
fn a_claim_mid_tag_leaves_the_next_enter_on_the_original_report() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("x j x , r f");
    h.dispatch_app_msg(Msg::Reorder);
    let tag = h.hint_keys_for("confirm:accept").unwrap();
    let (start, end) = tag.split_once(' ').unwrap();
    h.dispatch_key_tokens(start);
    h.dispatch_app_msg(Msg::Taken);
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_key_tokens(end);
    assert_eq!(h.observe().focused_id, "reports:check:184");
    h.dispatch_key_tokens("o");
    assert_eq!(h.observe().overlay_stack, ["report:184"]);
    h.read_app(|a| assert!(a.calls.is_empty()));
}

#[test]
fn changing_marks_before_retry_never_adds_a_new_recipient_to_it() {
    let mut h = marked();
    h.dispatch_key_tokens(", r l enter");
    h.click_target("reports:row:181");
    h.dispatch_key_tokens("x , r");
    assert_eq!(h.observe().app["review"], serde_json::json!([184]));
    h.dispatch_key_tokens("l enter");
    h.read_app(|a| assert_eq!(a.calls, vec![vec![185, 184], vec![184]]));
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([181]));
}

#[test]
fn a_click_on_the_check_and_a_key_toggle_the_same_row() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    let row = h.assert_target_visible("reports:row:184");
    let click = (row.x + 15., row.center().1);
    h.click_at(click.0, click.1);
    assert_eq!(h.observe().focused_id, "reports:check:184");
    assert!(h.region_text("scope").contains("#184"));
    h.dispatch_key_tokens("x");
    assert_eq!(h.observe().selection_counts[TABLE], 0);
    assert_eq!(h.assert_target_visible("reports:row:184"), row);
    h.click_at(click.0, click.1);
    h.click_target("review");
    assert_eq!(h.observe().app["review"], serde_json::json!([184]));
    h.click_target("confirm:cancel");
    assert_eq!(h.observe().selection_counts[TABLE], 1);
    h.read_app(|a| assert!(a.calls.is_empty()));
}

#[test]
fn a_visual_range_is_only_an_offer_until_enter_and_zero_matches_are_recoverable() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("v j escape");
    assert!(!h.has_target("review"));
    h.dispatch_key_tokens("v k enter");
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    h.dispatch_key_tokens(": f i l t e r space z z z enter , r");
    assert!(h.observe().overlay_stack.is_empty());
    assert!(!h.has_target("review"));
    h.click_target("hidden");
    assert_eq!(h.observe().focused_id, "reports:check:184");
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185, 184]));
}

#[test]
fn reversing_the_queue_keeps_the_range_on_the_two_backpacks() {
    for filter in ["", "g g { l enter }"] {
        let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
        h.dispatch_key_tokens(&format!("{filter} v j"));
        assert_eq!(h.observe().visual_range, ["185", "184"]);
        h.dispatch_app_msg(Msg::Reorder);
        assert_eq!(h.observe().visual_range, ["184", "185"]);
        h.dispatch_key_tokens("enter , r");
        assert_eq!(h.observe().app["review"], serde_json::json!([184, 185]));
    }
}

#[test]
fn after_a_sort_or_an_update_the_focused_backpack_stays_on_screen() {
    for sort in [true, false] {
        let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
        if sort {
            h.click_target("reports:col:id");
        } else {
            h.dispatch_app_msg(Msg::Reorder);
        }
        h.assert_target_visible("reports:row:185");
        h.assert_invariants("reversed queue");
        h.dispatch_key_tokens("x , r");
        assert_eq!(h.observe().app["review"], serde_json::json!([185]));
    }
}

#[test]
fn a_taken_report_is_explained_even_outside_the_filter() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("x j x j j x : f i l t e r space e l i enter , r");
    h.dispatch_app_msg(Msg::Taken);
    assert!(h.observe().overlay_stack.is_empty());
    assert!(h.region_text("scope").contains("Another desk took #184"));
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185]));
}

#[test]
fn a_report_number_cannot_be_assembled_from_other_numbers() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("x j x : f i l t e r space # 1 8 9 enter , r");
    assert!(h.observe().overlay_stack.is_empty());
    assert!(!h.has_target("reports:row:185"));
    assert!(h.region_text("query").contains("0 results"));
    h.dispatch_key_tokens(": f i l t e r space # 1 8 4 enter");
    assert!(h.region_text("query").contains("1 result ·"));
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([184]));
}

#[test]
fn a_claim_outside_the_selection_cannot_replace_the_success_receipt() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("x : f i l t e r space # 1 8 5 enter , r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185]));
    h.dispatch_app_msg(Msg::Reorder);
    h.dispatch_app_msg(Msg::Taken);
    assert_eq!(h.observe().app["review"], serde_json::json!([185]));
    h.dispatch_key_tokens("l enter");
    assert!(h.region_text("scope").contains("#185 assigned to Bags"));
    h.dispatch_key_tokens("space s c");
    h.click_target("reports:row:182");
    h.dispatch_key_tokens("x");
    assert!(h.region_text("scope").contains("#182"));
}

#[test]
fn a_range_started_in_a_cell_keeps_the_cell_copy_and_escape_hints() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 570., 360.);
    h.dispatch_key_tokens("w w v j enter");
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    assert_eq!(h.observe().status_msg, "2 selected");
    h.dispatch_key_tokens("y y escape");
    assert_eq!(h.clipboard_text().as_deref(), Some("#184"));
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185, 184]));
}

#[test]
fn a_wheel_gesture_cannot_leave_the_next_mark_offscreen() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    let item = h.assert_target_visible("reports:row:184");
    h.scroll_at(item.center().0, item.center().1, 0., -500.);
    let frame = h.observe();
    let first = MORNING
        .iter()
        .map(|report| report.number)
        .find(|number| {
            frame
                .target_bounds
                .get(&format!("reports:row:{number}"))
                .is_some_and(|t| t.fully_visible)
        })
        .unwrap();
    assert_ne!(first, 185);
    assert_eq!(frame.focused_id, format!("reports:check:{first}"));
    h.assert_target_visible(&frame.focused_id);
    h.assert_invariants("after wheel");
    h.dispatch_key_tokens("x , r");
    assert_eq!(h.observe().app["review"], serde_json::json!([first]));
}

#[test]
fn a_hint_names_the_same_report_when_the_worker_reverses_the_queue() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("f");
    let label = h.observe().active_hints["reports:check:184"].clone();
    h.dispatch_app_msg(Msg::Reorder);
    assert_eq!(h.observe().active_hints["reports:check:184"], label);
    h.dispatch_key_tokens(
        &label
            .chars()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(" "),
    );
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([184]));
}

#[test]
fn a_claim_retires_a_failed_receipt_even_after_marks_are_cleared() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("j x , r l enter X , u");
    assert_eq!(h.observe().selection_counts[TABLE], 0);
    assert!(h.region_text("scope").contains("#184 failed"));
    h.dispatch_app_msg(Msg::Reorder);
    h.dispatch_app_msg(Msg::Taken);
    assert_eq!(h.observe().app["failed"], serde_json::json!([]));
    assert_eq!(h.observe().app["taken"], serde_json::json!([184]));
    let receipt = h.region_text("scope");
    assert!(
        receipt.contains("Another desk took #184") && !receipt.contains("failed"),
        "{receipt}"
    );
    assert!(!h.observe().status_msg.contains("in 2 s"));
    assert!(!h.has_target("review"));
}

#[test]
fn retry_names_its_own_failure_after_a_separate_assignment() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("j x , r l enter X");
    h.click_target("reports:row:185");
    h.dispatch_key_tokens("x , r l enter");
    assert!(h.region_text("scope").contains("#185 assigned to Bags"));
    h.click_target("reports:row:184");
    h.dispatch_key_tokens("x");
    assert_eq!(h.target_label("review"), "Retry #184");
    assert!(h.region_text("scope").contains("#184 failed"));
    h.dispatch_key_tokens("X , u");
    h.dispatch_app_msg(Msg::Taken);
    assert!(h.region_text("scope").contains("#185 assigned to Bags"));
    assert!(!h.observe().status_msg.contains("in 2 s"));
}

#[test]
fn a_filter_from_bags_offers_recovery_before_marking_a_report() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.click_target("kind:bags");
    h.dispatch_key_tokens(": f i l t e r space # 1 8 9 enter");
    let advice = h.region_text("scope");
    assert!(
        advice.contains("Show all") && !advice.contains("Enter for details"),
        "{advice}"
    );
    assert_eq!(h.observe().focused_id, "clear");
    h.dispatch_key_tokens(": f i l t e r space # 1 8 4 enter x , r");
    assert_eq!(h.observe().app["review"], serde_json::json!([184]));
    h.dispatch_key_tokens("escape");
    h.click_target("clear");
    assert_eq!(h.observe().status_msg, "Cleared :filter on reports");
    assert!(h.has_target("reports:row:182"));
}

#[test]
fn sorting_by_the_visible_heading_and_key_cycles_the_same_column() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens(": s o r t space n a m e enter g g");
    assert!(h.target_label("reports:col:owner").contains('▲'));
    assert_eq!(h.observe().status_msg, "Sorted · Name ▲");
    assert_eq!(h.observe().focused_id, "reports:check:180");
    h.resize(640., 360.);
    h.dispatch_key_tokens(": s o r t space r e p o r t e d space b y enter g g");
    assert!(h.target_label("reports:col:owner").contains('▼'));
    assert_eq!(h.observe().status_msg, "Sorted · Reported by ▼");
    assert_eq!(h.observe().focused_id, "reports:check:182");
    h.dispatch_key_tokens(": s o r t space o w n e r enter g g");
    assert_eq!(h.observe().focused_id, "reports:check:185");
    h.dispatch_key_tokens(": s o r t space i d enter : s o r t space n o n e enter");
    assert_eq!(h.observe().status_msg, "Cleared sort on reports");
}

#[test]
fn a_retry_that_leaves_zero_matches_returns_to_show_all() {
    for button in [false, true] {
        let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
        h.dispatch_key_tokens("j x , r l enter : f i l t e r space f a i l e d enter");
        if button {
            h.click_target("review");
            h.click_target("confirm:accept");
        } else {
            h.dispatch_key_tokens(", r l enter");
        }
        assert_eq!(h.observe().focused_id, "clear");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().focused_id, "reports:check:185");
        h.read_app(|a| assert_eq!(a.calls, [vec![184], vec![184]]));
    }
}

#[test]
fn a_note_on_an_assignment_belongs_to_that_decision() {
    let mut h = marked();
    h.dispatch_key_tokens(", r");
    let original = h.observe().overlay_stack;
    h.dispatch_key_tokens("escape , r");
    assert_eq!(h.observe().overlay_stack, original);
    h.dispatch_app_msg(Msg::Taken);
    h.dispatch_key_tokens(", r");
    assert_ne!(h.observe().overlay_stack, original);
    assert_eq!(h.observe().app["review"], serde_json::json!([185]));
}

#[test]
fn a_proposed_range_cannot_advertise_opening_a_report() {
    for (w, h) in [(320., 360.), (640., 520.)] {
        let mut h = ShellTestHarness::with_viewport(Desk::default(), w, h);
        let row = h.assert_target_visible("reports:row:184");
        h.dispatch_key_tokens("v j");
        assert_eq!(h.observe().visual_range.len(), 2);
        assert_eq!(h.assert_target_visible("reports:row:184"), row);
        let advice = h.region_text("scope");
        assert!(
            !advice.contains("Enter") && !advice.contains("x marks"),
            "{advice}"
        );
        h.dispatch_key_tokens("enter");
        assert!(h.observe().overlay_stack.is_empty());
        assert_eq!(h.observe().selection_counts[TABLE], 2);
        h.dispatch_key_tokens("o");
        assert_eq!(h.observe().overlay_stack, ["report:184"]);
    }
}

#[test]
fn the_decision_names_each_person_desk_and_omitted_mark() {
    let mut h = marked();
    h.dispatch_key_tokens(", r");
    let shown = h.region_text("confirm:summary");
    for line in [
        "#185 · Eli Park → Bags",
        "#184 · Maya Chen → Bags",
        "Still marked outside this view",
        "#182",
    ] {
        assert!(shown.contains(line), "{line} missing from {shown}");
    }
}

#[test]
fn escape_after_a_mistyped_filter_keeps_the_batch() {
    let mut h = marked();
    h.click_target("reports:row:184");
    h.dispatch_key_tokens("x x");
    let row = h.observe().focused_id;
    assert!(
        row.starts_with("reports:row:") && !row.ends_with("185"),
        "{row}"
    );
    h.dispatch_key_tokens(": f i l t e r space z z z enter");
    assert!(!h.has_target("reports:row:185"));
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, row);
    assert!(h.has_target("reports:row:185"));
    assert_eq!(h.observe().selection_counts[TABLE], 3);
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().app["review"], serde_json::json!([185, 184]));
}

#[test]
fn searching_for_a_person_never_lands_on_the_type_filter() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_key_tokens("/ R o s a enter");
    let found = h.observe().focused_id;
    assert!(found.starts_with("reports:check:"), "{found}");
    h.click_target("kind:bags");
    h.dispatch_key_tokens("} / R o s a enter");
    assert!(
        h.observe().status_msg.contains("No match"),
        "{}",
        h.observe().status_msg
    );
    assert!(h.observe().focused_id.starts_with("reports:check:"));
}

#[test]
fn the_second_click_answers_the_request_to_click_again() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 900., 630.);
    let bags = h
        .observe()
        .target_bounds
        .keys()
        .find(|id| id.to_lowercase().ends_with(":bags"))
        .unwrap()
        .to_string();
    h.dispatch_key_tokens("ctrl-t v l l");
    h.click_target(&bags);
    assert_eq!(h.observe().status_msg, "Click again for Bags");
    h.click_target(&bags);
    assert!(!h.observe().status_msg.contains("Click again"));
}

#[test]
fn the_receipt_names_the_report_that_failed_and_the_one_that_did_not() {
    let mut h = marked();
    h.dispatch_key_tokens(", r l enter");
    assert!(
        h.region_text("scope")
            .contains("#185 assigned · #184 failed")
    );
}

fn desk() -> ShellTestHarness<Desk> {
    ShellTestHarness::with_viewport(Desk::default(), 400., 520.)
}

#[test]
fn a_range_marks_its_rows_and_the_same_range_unmarks_them() {
    let mut h = desk();
    h.dispatch_key_tokens("v 2 j");
    assert_eq!(h.observe().visual_range.len(), 3);
    assert!(!h.observe().range_unmarks);
    h.dispatch_key_tokens("enter");
    assert_eq!(marks(&mut h), 3);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.dispatch_key_tokens("k g v");
    assert_eq!(h.observe().visual_range.len(), 3);
    assert_eq!(h.observe().focused_id, "reports:check:183");
    assert!(h.observe().range_unmarks);
    h.dispatch_key_tokens("x");
    assert_eq!(marks(&mut h), 0);

    let mut h = desk();
    h.dispatch_key_tokens("j x k v 2 j");
    assert!(!h.observe().range_unmarks);
    h.dispatch_key_tokens("enter");
    assert_eq!(marks(&mut h), 3);
}

#[test]
fn escape_keeps_marks_and_clearing_them_can_be_undone() {
    let mut h = marked();
    h.dispatch_key_tokens("escape");
    assert_eq!(marks(&mut h), 3);
    h.dispatch_key_tokens("X");
    assert_eq!(marks(&mut h), 0);
    h.dispatch_key_tokens("u");
    assert_eq!(marks(&mut h), 3);
    h.dispatch_key_tokens("ctrl-r");
    assert_eq!(marks(&mut h), 0);
    assert!(!h.has_target("reports:row:182"));
}

#[test]
fn a_range_over_every_match_leaves_the_other_rows_alone() {
    let mut h = desk();
    h.dispatch_key_tokens("g g { l enter } v i e x");
    let shown = h.observe().visual_range.len();
    assert_eq!(shown, 0);
    assert_eq!(marks(&mut h), 3);
    h.dispatch_key_tokens("space s c");
    assert_eq!(marks(&mut h), 3);
    assert!(h.has_target("reports:row:182"));
    h.dispatch_key_tokens("g g y y");
    let clip = h.clipboard_text().unwrap();
    assert!(!clip.contains("#182"), "{clip}");
    assert_eq!(clip.trim().lines().count(), 3, "{clip}");
}

#[test]
fn bracket_m_visits_marked_rows_and_stays_on_the_last() {
    let mut h = desk();
    h.dispatch_key_tokens("x 3 j x g g");
    for (keys, row) in [("] m", 182), ("] m", 182), ("[ m", 185), ("[ m", 185)] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, format!("reports:check:{row}"));
    }
}

#[test]
fn undo_never_marks_a_report_that_was_assigned() {
    let mut h = desk();
    h.dispatch_key_tokens("x j j x k k x x , r l enter");
    assert_eq!(h.observe().app["assigned"], serde_json::json!([183, 185]));
    assert_eq!(marks(&mut h), 0);
    h.dispatch_key_tokens("g g u u u u");
    assert_eq!(marks(&mut h), 0);
}

#[test]
fn a_reorder_drops_the_range_or_keeps_its_rows_and_never_the_marks() {
    let mut h = marked();
    h.dispatch_key_tokens("space s c g g v 2 j");
    h.dispatch_app_msg(Msg::Reorder);
    assert_eq!(marks(&mut h), 3);
    let range = h.observe().visual_range;
    assert!(range.is_empty() || range.len() == 3, "{range:?}");
}

#[test]
fn a_new_desk_or_claim_does_not_shift_the_rows() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 900., 630.);
    let last = h.target_bounds("reports:row:180");
    h.dispatch_key_tokens("x , r l enter");
    assert_eq!(h.observe().app["assigned"], serde_json::json!([185]));
    assert_eq!(h.target_bounds("reports:row:180"), last);
}

#[test]
fn every_report_desk_and_receipt_is_named() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 1440., 900.);
    h.dispatch_key_tokens("o");
    assert_eq!(
        h.screen_text(),
        "Lost & found\nBasel SBB\n#185\tBlack backpack\tEli Park\tIR 26\t—\n#184\tBlack backpack\tMaya Chen\tIC 108\t—\n#183\tBlue notebook\tJules Martin\tIC 108\t—\n#182\tBike keys\tRosa Ortiz\tIC 61\t—\n#181\tRed suitcase\tLeon Fischer\tIR 26\t—\n#180\tGuidebook\tAna Silva\tIC 61\t—\nMark reports to assign a desk\nBlack backpack\nI left a black backpack in the quiet carriage. There’s a silver water bottle in the side pocket."
    );
    h.dispatch_key_tokens("escape x j j j x j j x , r");
    assert_eq!(
        h.region_text("confirm:summary"),
        "#185 · Eli Park → Bags\nBlack backpack\n\n#182 · Rosa Ortiz → Keys\nBike keys\n\n#180 · Ana Silva → Books\nGuidebook"
    );
    h.dispatch_key_tokens("l enter");
    assert_eq!(
        h.screen_text(),
        "Lost & found\nBasel SBB\n#185\tBlack backpack\tEli Park\tIR 26\tBags\n#184\tBlack backpack\tMaya Chen\tIC 108\t—\n#183\tBlue notebook\tJules Martin\tIC 108\t—\n#182\tBike keys\tRosa Ortiz\tIC 61\tKeys\n#181\tRed suitcase\tLeon Fischer\tIR 26\t—\n#180\tGuidebook\tAna Silva\tIC 61\tBooks\n3 reports assigned\n#185 → Bags · #182 → Keys · #180 → Books"
    );

    h.dispatch_key_tokens("g g o");
    assert_eq!(h.overlay_heading(), "#185 · Eli Park\n09:04 · IR 26");
    h.dispatch_key_tokens("escape j x j x j j x , r l enter");
    assert_eq!(
        h.region_text("scope"),
        "2 assigned · #184 failed\nOnly failed reports will retry"
    );
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 1440., 900.);
    h.dispatch_key_tokens("x j x j x j x g g { l enter }");
    assert_eq!(
        h.region_text("scope"),
        "#185, #184 → Bags\n2 hidden · still marked"
    );

    let mut h = marked();
    assert!(
        h.region_text("scope")
            .ends_with("#182 hidden · still marked")
    );
    h.dispatch_key_tokens(", r l enter");
    assert_eq!(
        h.region_text("scope"),
        "#185 assigned · #184 failed\n#182 hidden · still marked"
    );
}

#[test]
fn a_report_taken_by_another_desk_cannot_be_assigned_again() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Taken);
    h.dispatch_app_msg(Msg::ShowHidden);
    h.dispatch_key_tokens("/ # 1 8 4 enter x , r");
    assert_eq!(h.observe().selection_counts[TABLE], 1);
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn a_single_receipt_names_its_own_desk() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("/ # 1 8 2 enter x , r l enter");
    h.read_app(|a| assert_eq!(a.calls, [vec![182]]));
    assert!(h.region_text("scope").contains("#182 assigned to Keys"));
}

#[test]
fn clearing_the_search_also_leaves_the_bags_view() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("g g { l enter }");
    assert!(!h.has_target("reports:row:182"));
    h.dispatch_key_tokens("space s c");
    assert!(h.has_target("reports:row:182"));
}

#[test]
fn the_scope_counts_marks_outside_the_view() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("x j x j x j x j x j x");
    assert_eq!(h.observe().selection_counts[TABLE], 6);
    h.dispatch_key_tokens("g g { l enter } x");
    let shown = h.read_app(|a| a.rows.iter().filter(|c| c.report.kind == Kind::Bag).count());
    let hidden = 6 - shown;
    assert_ne!(hidden, shown - 1);
    let text = h.region_text("scope");
    assert!(text.contains(&format!("{hidden} hidden")), "{text}");
}

#[test]
fn a_scheduled_claim_is_not_offered_again() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens(",");
    assert!(h.observe().local_commands.unwrap().contains_key(&'u'));
    h.dispatch_key_tokens("u ,");
    assert!(!h.observe().local_commands.unwrap().contains_key(&'u'));
}

#[test]
fn escape_takes_back_a_count_and_keeps_the_marks() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("x j x 3 escape");
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    assert_eq!(h.observe().selection_counts[TABLE], 2);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "reports:check:183");
}

#[test]
fn a_mark_uses_up_its_count() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("j");
    let second = h.observe().focused_id;
    h.dispatch_key_tokens("k 2 x j");
    assert_eq!(h.observe().focused_id, second);
}

#[test]
fn marks_for_two_desks_are_not_summed_up_as_one() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    for id in [185, 182] {
        h.click_target(&format!("reports:row:{id}"));
        h.dispatch_key_tokens("x");
    }
    let text = h.region_text("scope");
    assert!(text.contains("Assign #"), "{text}");
    assert!(!text.contains('→'), "{text}");
}

#[test]
fn a_new_review_retires_the_notice_about_a_claim() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    for id in [185, 184] {
        h.click_target(&format!("reports:row:{id}"));
        h.dispatch_key_tokens("x");
    }
    h.dispatch_app_msg(Msg::Taken);
    assert!(h.region_text("scope").contains("Another desk took #184"));
    h.dispatch_key_tokens(", r escape");
    assert!(!h.region_text("scope").contains("Another desk took #184"));
}

#[test]
fn a_claim_mentions_marks_that_remain_out_of_view() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    for id in [184, 182] {
        h.click_target(&format!("reports:row:{id}"));
        h.dispatch_key_tokens("x");
    }
    h.dispatch_key_tokens("g g { l enter }");
    h.dispatch_app_msg(Msg::Taken);
    assert_eq!(h.observe().status_msg, "Review remaining marks");
}

#[test]
fn a_narrow_list_shows_first_names() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    let text = h.screen_text();
    let (first, last) = h.read_app(|a| {
        let name = a.rows[0].report.name;
        let mut parts = name.split_whitespace();
        (parts.next().unwrap(), parts.next_back().unwrap())
    });
    assert!(text.contains(first) && !text.contains(last), "{text}");
}

#[test]
fn marks_on_a_taken_report_never_suggest_another_try() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Taken);
    h.dispatch_key_tokens("/ # 1 8 4 enter x");
    let text = h.region_text("scope");
    assert!(text.contains("Marked reports have a desk"), "{text}");
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("j x , r l enter");
    assert!(h.region_text("scope").contains("#184 failed"));
    h.dispatch_app_msg(Msg::Taken);
    h.dispatch_key_tokens("x");
    let text = h.region_text("scope");
    assert!(!text.contains("failed"), "{text}");
}

#[test]
fn the_decision_counts_only_the_reports_it_changes() {
    let mut h = marked();
    h.dispatch_key_tokens(", r");
    assert_eq!(h.overlay_heading(), "Assign 2 reports?");
    assert_eq!(h.target_label("confirm:accept"), "Assign 2");
    h.dispatch_key_tokens("l enter , r");
    assert_eq!(h.overlay_heading(), "Retry 1 report?");
    assert_eq!(h.target_label("confirm:accept"), "Retry 1");
}

#[test]
fn a_late_claim_cannot_take_a_report_that_has_a_desk() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("j x , r l enter , r l enter");
    assert_eq!(h.observe().app["assigned"], serde_json::json!([184]));
    h.dispatch_app_msg(Msg::Taken);
    assert_eq!(h.observe().status_msg, "#184 already has a desk");
    assert_eq!(h.observe().app["taken"], serde_json::json!([]));
}

#[test]
fn a_claim_is_offered_only_while_the_report_has_no_desk() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens(",");
    assert!(h.observe().local_commands.unwrap().contains_key(&'u'));
    h.dispatch_key_tokens("escape j x , r l enter , r l enter ,");
    assert_eq!(h.observe().app["assigned"], serde_json::json!([184]));
    assert!(!h.observe().local_commands.unwrap().contains_key(&'u'));
}

#[test]
fn the_feed_reorders_before_the_claim() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.run_workers();
    h.dispatch_key_tokens(", u");
    let start = std::time::Instant::now();
    while h.observe().status_msg.starts_with("#184 taken in") {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
        h.run_frame();
    }
    assert_eq!(h.observe().status_msg, "Feed reordered");
    assert_eq!(h.observe().app["taken"], serde_json::json!([]));
}

#[test]
fn items_sort_by_the_name_in_their_own_column() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 900., 630.);
    h.click_target("reports:col:item");
    h.click_target("reports:row:183");
    h.dispatch_key_tokens("g g");
    assert_eq!(h.observe().focused_id, "reports:row:182");
}

#[test]
fn a_report_taken_by_another_desk_says_so_in_its_row() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 900., 630.);
    h.dispatch_app_msg(Msg::Taken);
    let text = h.screen_text();
    assert!(
        text.contains("#184\tBlack backpack\tMaya Chen\tIC 108\tTaken"),
        "{text}"
    );
}

fn marks(h: &mut ShellTestHarness<Desk>) -> usize {
    h.observe()
        .selection_counts
        .get(TABLE)
        .copied()
        .unwrap_or(0)
}

#[test]
fn boxes_can_be_checked_and_reports_opened_without_the_mouse() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    assert_eq!(h.observe().focused_id, "reports:check:185");
    h.dispatch_key_tokens("enter");
    assert_eq!(marks(&mut h), 1);
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "reports:check:184");
    h.dispatch_key_tokens("x");
    assert_eq!(marks(&mut h), 2);
    h.dispatch_key_tokens("o");
    assert_eq!(h.observe().overlay_stack, ["report:184"]);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "reports:check:184");
    h.dispatch_key_tokens("enter");
    h.repeat_key("enter");
    assert_eq!(marks(&mut h), 1);
}

#[test]
fn enter_acts_on_the_part_inside_the_ring() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("w enter");
    assert_eq!(h.observe().overlay_stack, ["report:185"]);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "reports:row:185");
    let ring = h.observe().focused_bounds.unwrap();
    h.dispatch_key_tokens("b");
    assert_eq!(h.observe().focused_id, "reports:check:185");
    assert!(h.observe().focused_bounds.unwrap().w < ring.w / 4.);
}

#[test]
fn parts_continue_into_the_next_report() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 1440., 900.);
    h.dispatch_key_tokens("$");
    let last = h.observe().focused_id;
    assert!(last.starts_with("reports:cell:185:"), "{last}");
    for (key, stop) in [("w", "reports:check:184"), ("b", last.as_str())] {
        h.dispatch_key_tokens(key);
        assert_eq!(h.observe().focused_id, stop);
    }
    for (key, stop) in [("0", "reports:check:185"), ("$", last.as_str())] {
        h.dispatch_key_tokens(key);
        assert_eq!(h.observe().focused_id, stop);
        h.assert_target_visible(stop);
    }
    h.dispatch_key_tokens("1 0 b 0 b");
    assert_eq!(h.observe().focused_id, "reports:check:185");
    h.assert_invariants("first part");
}

#[test]
fn a_cell_stays_focused_while_the_feed_reorders() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 400., 520.);
    h.dispatch_key_tokens("shift-g w w w");
    let cell = h.observe().focused_id;
    assert!(cell.starts_with("reports:cell:180:"), "{cell}");
    h.dispatch_app_msg(Msg::Reorder);
    assert_eq!(h.observe().focused_id, cell);
    h.assert_target_visible(&cell);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "reports:check:180");
}

#[test]
fn a_click_moves_the_ring_to_what_was_clicked() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 640., 520.);
    h.click_target("reports:check:183");
    assert_eq!(h.observe().focused_id, "reports:check:183");
    assert_eq!(marks(&mut h), 1);
    h.click_target("reports:row:184");
    assert_eq!(h.observe().focused_id, "reports:row:184");
    assert_eq!(marks(&mut h), 1);
}

#[test]
fn every_jump_tag_is_unique_and_two_letters_long() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 1440., 900.);
    h.dispatch_key_tokens("f");
    let hints = h.observe().active_hints;
    let tags: std::collections::HashSet<_> = hints.values().collect();
    assert_eq!(tags.len(), hints.len());
    assert!(hints.contains_key("reports:check:185"));
    assert!(tags.iter().all(|tag| tag.len() == 2), "{tags:?}");
}

#[test]
fn dragging_the_bar_to_the_last_reports_leaves_the_ring_in_view() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    let rows = h.read_shell(|s, _| s.bounds_book.get_clip("clip:table:reports").unwrap());
    let (x, end) = (rows.right() + 3., rows.bottom() + 400.);
    h.press_at(x, rows.y + 4.);
    h.drag_to(x, end);
    h.release_at(x, end);
    let shown = &h.observe().table_scroll_status[TABLE];
    assert_eq!(shown.remaining_below, 0);
    assert!(shown.remaining_above > 0);
    h.dispatch_key_tokens("j");
    let focused = h.observe().focused_id;
    h.assert_target_visible(&focused);
    h.assert_invariants("after dragging the bar");
}

#[test]
fn a_checkbox_is_marked_where_it_is_drawn_at_any_zoom() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 900., 630.);
    h.set_zoom(150);
    assert_eq!(h.observe().viewport, [600., 420.]);
    let check = h.assert_target_visible("reports:check:184");
    let (x, y) = check.center();
    h.click_at(x, y);
    let seen = h.observe();
    assert_eq!(seen.selection_counts["reports"], 1);
    assert_eq!(seen.focused_id, "reports:check:184");
    assert_eq!(seen.focused_bounds, Some(check));
    h.click_at(x, y);
    assert_eq!(h.observe().selection_counts["reports"], 0);
    h.keystrokes("j");
    let below = h.assert_target_visible("reports:check:183");
    let seen = h.observe();
    assert_eq!(seen.focused_id, "reports:check:183");
    assert_eq!(seen.focused_bounds, Some(below));
    assert_eq!((below.x, below.w), (check.x, check.w));
}

#[test]
fn zoom_picks_the_columns_that_fit_the_space_it_leaves() {
    for (width, train) in [(1280., true), (800., false)] {
        let mut plain = ShellTestHarness::with_viewport(Desk::default(), width / 2., 520.);
        let text = plain.screen_text();
        let row = plain.target_bounds("reports:row:182");
        let mut zoomed = ShellTestHarness::with_viewport(Desk::default(), width, 1040.);
        assert!(zoomed.screen_text().contains("IC 61"));
        zoomed.set_zoom(200);
        assert_eq!(zoomed.screen_text(), text);
        assert_eq!(text.contains("IC 61"), train);
        let drawn = zoomed.target_bounds("reports:row:182");
        assert_eq!((drawn.x, drawn.w), (row.x, row.w));
        // Text heights round to whole pixels, which are half as large here.
        assert!((drawn.y - row.y).abs() < 1.);
    }
}

#[test]
fn a_confirmation_stays_usable_at_the_largest_zoom() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 800., 1040.);
    h.dispatch_key_tokens("x j x , r");
    assert_eq!(h.observe().focused_id, "confirm:cancel");
    let subject = h.region_text("confirm:summary");
    for _ in 0..10 {
        h.dispatch_key_tokens("ctrl-+");
    }
    let seen = h.observe();
    assert_eq!((seen.zoom_percent, &*seen.status_msg), (200, "Zoom 200%"));
    h.assert_target_visible("confirm:cancel");
    h.dispatch_key_tokens("ctrl-+");
    let limit = h.observe();
    assert_eq!(limit.zoom_percent, 200);
    assert_eq!(limit.status_msg, "Zoom 200% is the largest");
    assert_eq!(limit.focused_bounds, seen.focused_bounds);
    assert_eq!(h.region_text("confirm:summary"), subject);
    h.dispatch_key_tokens("l");
    assert_eq!(h.observe().focused_id, "confirm:accept");
    h.assert_target_visible("confirm:accept");
    h.dispatch_key_tokens("shift-j shift-j shift-j shift-j");
    let scroll = &h.observe().content_scroll["confirm:summary"];
    assert_eq!(scroll.offset_px, scroll.max_offset_px);
    h.assert_invariants("largest zoom");
    h.dispatch_key_tokens("enter");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.observe().zoom_percent, 200);
    let next = ShellTestHarness::with_viewport(Desk::default(), 800., 1040.).observe();
    assert_eq!(next.zoom_percent, 100);
}
