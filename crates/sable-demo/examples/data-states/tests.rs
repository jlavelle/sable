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
fn a_failed_refresh_keeps_the_last_result_and_retry_updates_in_place() {
    for (w, h) in [
        (320., 360.),
        (400., 520.),
        (640., 360.),
        (600., 450.),
        (1440., 900.),
    ] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), w, h);
        assert!(h.region_text("message").contains("Loading departures"));
        let check = h.assert_target_visible("check");
        h.dispatch_key_tokens(", d");
        assert!(h.region_text("receipt").contains("07:10"));
        let start = h.assert_region_visible("ic3");
        let initial = h.region_text("ic3");
        assert!(initial.ends_with('6'), "{initial}");
        h.click_target("check");
        h.dispatch_key_tokens(", d");
        assert_eq!(h.observe().app["phase"], "failed");
        assert_eq!(start, h.assert_region_visible("ic3"));
        assert_eq!(initial, h.region_text("ic3"));
        let receipt = h.region_text("receipt");
        assert!(receipt.contains("Refresh failed") && receipt.contains("07:10"));
        assert!(receipt.contains("Unconfirmed") || receipt.contains("Verify at station"));
        assert_eq!(check, h.assert_target_visible("check"));
        assert_eq!(h.target_label("check"), "Retry");
        h.click_at(check.center().0, check.center().1);
        h.dispatch_key_tokens(", d");
        assert_eq!(start, h.assert_region_visible("ic3"));
        assert!(h.region_text("ic3").ends_with('9'));
        assert!(h.region_text("receipt").contains("07:14"));
        assert_eq!(check, h.assert_target_visible("check"));
        h.assert_invariants("recovered");
    }
}

#[test]
fn clear_search_clears_the_destination_even_while_waiting_for_a_reply() {
    for keys in ["space s c", "space space c l e a r enter"] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
        for task in [", d", ", l"] {
            h.dispatch_key_tokens(task);
            h.dispatch_key_tokens("i r o m e escape escape");
            assert_eq!(h.observe().app["destination"], "rome");
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().app["destination"], "");
            h.assert_region_visible("ic3");
        }
    }
}

#[test]
fn the_destination_field_distinguishes_typing_from_vim_normal() {
    for click in [true, false] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
        h.dispatch_key_tokens(", d");
        assert!(h.observe().status_msg.contains("Enter to type"));
        if click {
            h.click_target("destination");
        } else {
            h.dispatch_key_tokens("e");
            assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
            assert!(h.observe().status_msg.contains("i to type"));
            h.dispatch_key_tokens("i");
        }
        assert_eq!(h.observe().mode_badge, "INSERT");
        assert!(!h.observe().status_msg.contains("i to type"));
        h.simulate_input("Basel");
        h.dispatch_key_tokens("escape escape");
        assert_eq!(h.observe().app["destination"], "Basel");
    }
}

#[test]
fn a_destination_is_not_an_empty_schedule_or_an_unavailable_one() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(", d i");
    h.simulate_input("Locarno");
    assert!(h.region_text("message").contains("No matching trains"));
    h.dispatch_key_tokens("escape escape , r , d");
    assert!(
        h.region_text("message")
            .contains("No matches in saved data")
    );
    assert!(h.region_text("receipt").contains("Refresh failed"));
    h.dispatch_key_tokens(", e , d");
    assert!(h.region_text("message").contains("No departures today"));
    assert_eq!(h.observe().app["rows"], 0);
    h.dispatch_key_tokens(", r , d");
    assert!(h.region_text("message").contains("Last schedule empty"));
    h.click_target("events");
    h.assert_overlay_visible();
    h.dispatch_key_tokens("o f f enter , d");
    assert!(h.region_text("message").contains("Schedule unavailable"));
    assert!(h.region_text("receipt").contains("Offline"));
    assert!(h.observe().app["rows"].is_null());
    h.click_target("check");
    h.dispatch_key_tokens(", d");
    assert_eq!(h.observe().app["destination"], "Locarno");
    assert!(h.region_text("message").contains("No matching trains"));
    h.click_target("clear");
    assert_eq!(h.observe().focused_id, "destination");
    h.assert_region_visible("ic3");
    h.assert_invariants("cleared");
}

#[test]
fn older_or_duplicate_replies_cannot_replace_the_latest_or_reset_a_live_edit() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(", d , l i");
    h.simulate_input("Basl");
    h.dispatch_key_tokens("left");
    for id in [3, 2, 3] {
        h.dispatch_app_msg(Msg::Finish(id));
        assert_eq!(h.observe().mode_badge, "INSERT");
        assert_eq!(h.observe().focused_id, "destination");
        assert!(h.region_text("message").contains("No matching trains"));
        assert_eq!(h.observe().app["platform"], 9);
    }
    h.simulate_input("e");
    h.assert_region_visible("ic108");
    h.assert_region_visible("ic3");
    assert!(h.region_text("ic3").ends_with('9'));
    h.dispatch_key_tokens("escape escape");
    h.read_app(|app| {
        assert_eq!(app.applied, [1, 3]);
        assert_eq!(app.ignored, [2]);
        assert_eq!(app.destination, "Basel");
    });
}

#[test]
fn stop_is_bound_to_one_request_and_keeps_the_previous_answer() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.click_target("check");
    h.dispatch_app_msg(Msg::Finish(1));
    assert!(h.region_text("message").contains("Check stopped"));
    assert_eq!(h.target_label("check"), "Retry");
    h.dispatch_key_tokens(", m , d , l");
    h.dispatch_app_msg(Msg::Stop(1));
    assert_eq!(h.observe().app["phase"], "pending");
    h.click_target("check");
    for old in [3, 4] {
        h.dispatch_app_msg(Msg::Finish(old));
    }
    assert_eq!(h.observe().app["phase"], "stopped");
    assert!(h.region_text("ic3").ends_with('6'));
    assert!(h.region_text("receipt").contains("07:10"));
    h.click_target("check");
    h.dispatch_key_tokens(", d");
    assert!(h.region_text("ic3").ends_with('9'));
    assert_eq!(h.observe().app["applied"], serde_json::json!([2, 5]));
}

#[test]
fn one_gesture_cannot_refresh_then_stop_or_retry_a_failed_request() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(", d");
    let (x, y) = h.assert_target_visible("check").center();
    h.double_click_at(x, y);
    assert_eq!(h.observe().app["phase"], "pending");
    assert_eq!(h.target_label("check"), "Stop");
    h.dispatch_app_msg(Msg::Finish(2));
    h.double_click_at(x, y);
    assert_eq!(h.observe().app["request"], 3);
    assert_eq!(h.observe().app["phase"], "pending");
}

#[test]
fn a_press_on_stop_cannot_cancel_a_replacement_request_with_the_same_label() {
    for keyboard in [false, true] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
        let (x, y) = h.assert_target_visible("check").center();
        h.press_at(x, y);
        if keyboard {
            h.dispatch_key_tokens(", l");
        } else {
            h.dispatch_app_msg(Msg::Simulate(Event::Race));
        }
        assert_eq!(h.target_label("check"), "Stop");
        assert_eq!(h.assert_target_visible("check").center(), (x, y));
        h.release_at(x, y);
        assert_eq!(h.observe().app["request"], 3);
        assert_eq!(h.observe().app["phase"], "pending");
        h.dispatch_key_tokens(", d , d");
        assert_eq!(h.observe().app["applied"], serde_json::json!([3]));
        assert_eq!(h.observe().app["ignored"], serde_json::json!([2]));
    }
}

#[test]
fn releasing_stop_after_the_reply_does_not_start_another_request() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(", d , r");
    let (x, y) = h.assert_target_visible("check").center();
    assert_eq!(h.target_label("check"), "Stop");
    h.press_at(x, y);
    h.dispatch_app_msg(Msg::Finish(2));
    assert_eq!(h.target_label("check"), "Retry");
    h.release_at(x, y);
    assert_eq!(h.observe().app["request"], 2);
    assert_eq!(h.observe().app["phase"], "failed");
    h.click_at(x, y);
    assert_eq!(h.observe().app["request"], 3);
}

#[test]
fn a_started_hint_targets_the_request_it_was_offered_for() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens("f");
    let keys = h.hint_keys_for("check").unwrap();
    let (first, last) = keys.split_once(' ').unwrap();
    h.dispatch_key_tokens(first);
    h.dispatch_app_msg(Msg::Simulate(Event::Race));
    h.dispatch_key_tokens(last);
    assert_eq!(h.observe().app["phase"], "pending");
    h.dispatch_key_tokens("f");
    let current = h.hint_keys_for("check").unwrap();
    h.dispatch_key_tokens(&current);
    assert_eq!(h.observe().app["phase"], "stopped");
}

#[test]
fn a_hint_for_stop_must_not_start_a_refresh() {
    for partial in [false, true] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
        h.dispatch_key_tokens("f");
        let old = h.hint_keys_for("check").unwrap();
        let (first, last) = old.split_once(' ').unwrap();
        if partial {
            h.dispatch_key_tokens(first);
        }
        h.dispatch_app_msg(Msg::Finish(1));
        h.dispatch_key_tokens(if partial { last } else { &old });
        assert_eq!(h.observe().app["request"], 1);
        assert_eq!(h.observe().mode_kind, "Hint");
        let fresh = h.hint_keys_for("check").unwrap();
        assert_ne!(old, fresh);
        h.dispatch_key_tokens(&fresh);
        assert_eq!(h.observe().app["request"], 2);
    }
}

#[test]
fn an_open_key_guide_retires_stop_after_the_worker_finishes() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens(",");
    assert_eq!(h.observe().local_commands.unwrap()[&'r'], "Stop");
    h.dispatch_app_msg(Msg::Finish(1));
    assert!(!h.observe().local_commands.unwrap().contains_key(&'r'));
    h.dispatch_key_tokens("r");
    assert_eq!(h.observe().app["request"], 1);
    h.dispatch_key_tokens(",");
    assert_eq!(h.observe().local_commands.unwrap()[&'r'], "Refresh");
}

#[test]
fn beginning_an_edit_replaces_the_previous_command_receipt() {
    for entry in ["click", "enter", "e", "i"] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
        h.dispatch_key_tokens("i x escape escape space s c");
        assert!(h.observe().status_msg.contains("Cleared search"));
        if entry == "click" {
            h.click_target("destination");
        } else {
            h.dispatch_key_tokens(entry);
        }
        if entry == "e" {
            assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
            assert!(h.observe().status_msg.contains("i to type"), "{entry}");
            h.dispatch_key_tokens("i");
        }
        h.dispatch_key_tokens("b");
        h.dispatch_app_msg(Msg::Finish(1));
        assert!(h.observe().status_msg.starts_with("Enter done"));
        h.dispatch_key_tokens("a s escape escape");
        assert_eq!(h.observe().app["destination"], "bas");
    }
}

#[test]
fn if_the_last_matching_tag_disappears_the_footer_keeps_a_way_back() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 320., 360.);
    h.dispatch_key_tokens("f");
    let key = h.hint_keys_for("check").unwrap();
    let (first, _) = key.split_once(' ').unwrap();
    h.dispatch_key_tokens(first);
    assert_eq!(h.observe().active_hints.len(), 1);
    h.dispatch_app_msg(Msg::Finish(1));
    for _ in 0..2 {
        let stale = h.observe();
        assert_eq!(stale.mode_kind, "Hint");
        assert!(stale.active_hints.is_empty());
        assert!(
            stale.status_msg.contains("Backspace"),
            "{:?}",
            stale.status_msg
        );
        h.advance_time(Duration::from_secs(11));
    }
    h.dispatch_key_tokens("backspace");
    let fresh = h.hint_keys_for("check").unwrap();
    assert_ne!(key, fresh);
    h.dispatch_key_tokens(&fresh);
    assert_eq!(h.observe().app["request"], 2);
}

#[test]
fn a_new_retry_does_not_keep_an_expired_stop_message() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Finish(1));
    h.dispatch_key_tokens(", r space space s t o p");
    h.dispatch_app_msg(Msg::Finish(2));
    h.dispatch_key_tokens("enter");
    assert!(h.observe().status_msg.contains("finished"));
    h.dispatch_key_tokens("space space r e t r y enter");
    assert_eq!(h.observe().app["request"], 3);
    assert!(!h.observe().status_msg.contains("finished"));
}

#[test]
fn pins_distinguish_a_failed_refresh_from_a_fresh_or_absent_schedule() {
    let mut h = ShellTestHarness::new(Board::default());
    for (keys, view) in [
        (", d", "loaded"),
        (", r", "refreshing"),
        (", d", "stale"),
        (", r , d", "loaded"),
        (", o , d", "offline"),
        (", e , d", "empty"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.read_app(ModalApp::feedback_view), view);
    }
}

#[test]
fn stopping_never_reads_as_a_completed_check() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_key_tokens(", d");
    h.click_target("check");
    h.click_target("check");
    let shown = h.region_text("receipt");
    assert!(
        shown.contains("Check stopped") && !shown.contains("Loaded"),
        "{shown}"
    );
}

#[test]
fn every_departure_is_exact_after_loading() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 1440., 900.);
    h.dispatch_key_tokens(", d");
    assert_eq!(
        h.screen_text(),
        "Platform check\nZürich HB   ·   07:14\nDestination\nTime\tTrain\tDestination\tPlatform\n07:18\tIC 108\tBasel SBB\t8\n07:20\tIR 26\tLuzern\t4\n07:24\tIC 3\tBasel SBB\t6\nLoaded\nChecked at 07:10"
    );
}

#[test]
fn only_the_newest_request_can_answer() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Finish(1));
    h.dispatch_app_msg(Msg::Refresh);
    h.dispatch_app_msg(Msg::Refresh);
    h.read_app(|a| assert_eq!(a.pending.len(), 1));
    h.dispatch_app_msg(Msg::Simulate(Event::Race));
    let ids = h.read_app(|a| a.pending.iter().map(|r| r.id).collect::<Vec<_>>());
    h.dispatch_app_msg(Msg::Finish(ids[0]));
    assert_eq!(h.observe().app["phase"], "pending");
    h.dispatch_app_msg(Msg::Finish(ids[1]));
    assert_eq!(h.observe().app["platform"], 9);
}

#[test]
fn a_station_matches_by_any_word_and_ignores_outer_spaces() {
    for keys in [", d i S B B", ", d i S B B space"] {
        let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
        h.dispatch_key_tokens(keys);
        assert!(h.observe().regions.contains_key("ic3"), "{keys}");
    }
}

#[test]
fn clearing_the_search_returns_to_its_field() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_key_tokens(", d i B a");
    h.click_target("check");
    assert_eq!(h.observe().focused_id, "check");
    h.dispatch_key_tokens("space s c");
    assert_eq!(h.observe().focused_id, "destination");
}

#[test]
fn an_old_empty_answer_is_unconfirmed_after_a_failure() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_key_tokens(", e , d , r , d");
    let text = h.region_text("message");
    assert!(text.contains("unconfirmed"), "{text}");
}

#[test]
fn a_new_day_never_shows_the_old_trains_while_it_loads() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_key_tokens(", d");
    assert!(h.observe().regions.contains_key("ic3"));
    h.dispatch_key_tokens(", e");
    assert!(!h.observe().regions.contains_key("ic3"));
}

#[test]
fn clearing_nothing_leaves_focus_alone() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_key_tokens(", d");
    h.click_target("check");
    let focus = h.observe().focused_id;
    h.dispatch_key_tokens("space s c");
    assert_eq!(h.observe().focused_id, focus);
}

#[test]
fn clear_appears_with_the_first_letter() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    assert!(!h.has_target("clear"));
    h.dispatch_key_tokens(", d i B");
    assert!(h.has_target("clear"));
}

#[test]
fn the_newer_reply_of_a_race_arrives_first() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Simulate(Event::Race));
    h.read_app(|a| {
        let delays: Vec<_> = a.pending.iter().map(|r| r.delay).collect();
        assert!(delays[1] < delays[0], "{delays:?}");
    });
}

#[test]
fn the_receipt_dates_each_answer_and_says_when_it_is_unconfirmed() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    let mut step = |keys: &str, receipt: &str| {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.region_text("receipt"), receipt, "{keys}");
    };
    step(", o", "Connecting\nNo saved data");
    step(", d", "Offline\nNo saved data");
    step(", e , d", "Loaded\nChecked at 07:14");
    step(", m , d", "Loaded\nChecked at 07:10");
    step(", r", "Refreshing\n07:10 schedule  ·  Verify at station");
    step(
        ", d",
        "Refresh failed\n07:10 schedule  ·  Verify at station",
    );
}

#[test]
fn a_check_started_during_another_gets_a_worker_of_its_own() {
    let app = Board {
        manual: false,
        ..Board::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 900., 630.);
    let first = h.observe().subscriptions;
    assert_eq!(first.len(), 1);
    h.dispatch_key_tokens(", e");
    assert_eq!(h.observe().subscriptions.len(), 1);
    assert_ne!(h.observe().subscriptions, first);
}

#[test]
fn offline_and_an_empty_day_have_their_own_explanations() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    h.dispatch_key_tokens(", o , d");
    assert_eq!(
        h.region_text("message"),
        "Schedule unavailable\nCheck your connection and retry."
    );
    h.dispatch_key_tokens(", e , d");
    assert_eq!(
        h.region_text("message"),
        "No departures today\nThe station returned an empty schedule."
    );
}

#[test]
fn a_pin_on_a_stopped_check_is_filed_as_stopped() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 900., 630.);
    h.dispatch_key_tokens(", r");
    assert_eq!(h.read_app(|a| a.feedback_view()), "stopped");
}

#[test]
fn both_replies_and_the_field_keep_their_own_keys() {
    let mut h = ShellTestHarness::with_viewport(Board::default(), 600., 450.);
    h.dispatch_key_tokens(",");
    let shown = h.observe().local_commands.unwrap();
    assert_eq!(shown[&'d'], "Deliver reply");
    assert_eq!(shown[&'l'], "Deliver the newer reply");
    h.dispatch_key_tokens("d g i");
    h.simulate_input("Locarno");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(h.observe().focused_id, "destination");
    assert_eq!(h.read_app(|a| a.destination.clone()), "Locarno");
}
