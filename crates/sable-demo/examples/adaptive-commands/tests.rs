use super::*;
use sable::testkit::ShellTestHarness;
#[test]
fn laws() {
    sable::testkit::verify_app_laws::<Ticket>();
    sable::testkit::verify_local_commands::<Ticket>(320., 360.);
    sable::testkit::verify_local_commands::<Ticket>(1440., 840.);
    sable::testkit::verify_zoomed::<Ticket>();
}

#[test]
fn resize_print_and_return() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 640., 360.);
    for id in ["show", "pdf", "share", "print", "reminder", "refund"] {
        h.assert_target_visible(id);
    }
    assert!(!h.has_target("more"));
    h.dispatch_key_tokens("l l l");
    assert_eq!(h.observe().focused_id, "print");
    h.resize(320., 360.);
    assert_eq!(h.observe().focused_id, "more");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "print");
    h.assert_target_visible("print");
    h.assert_overlay_visible();
    h.resize(640., 360.);
    assert_eq!(h.observe().focused_id, "print");
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_key_tokens("enter");
    h.read_app(|app| assert_eq!(app.prints, 1));
    h.assert_invariants("Print became a button");
}

#[test]
fn canceling_a_different_command_does_not_recover_an_old_print_target() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 640., 360.);
    h.click_target("print");
    h.resize(300., 360.);
    h.click_target("more");
    assert_eq!(h.observe().focused_id, "print");
    h.click_target("refund");
    assert_eq!(h.observe().focused_id, "cancel");
    h.resize(435., 380.);
    h.dispatch_key_tokens("escape");
    h.assert_target_visible("print");
    h.assert_target_visible("more");
    assert_eq!(h.observe().focused_id, "more");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().overlay_stack, ["menu:more"]);
    h.read_app(|app| assert_eq!((app.prints, app.refunded), (1, false)));
}

#[test]
fn a_hidden_command_has_one_effect_on_every_route() {
    for action in ["pointer", "keys", "palette", "local"] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), 300., 360.);
        assert!(!h.has_target("print"));
        let top = h.assert_target_visible("more");
        match action {
            "keys" => {
                h.click_target("more");
                h.dispatch_key_tokens("/ p r i n t enter enter");
            }
            "pointer" => {
                h.click_target("more");
                h.click_target("print");
            }
            "palette" => h.dispatch_key_tokens("space space p r i n t enter"),
            "local" => h.dispatch_key_tokens(", p"),
            _ => unreachable!(),
        }
        h.read_app(|app| assert_eq!(app.prints, 1, "{action}"));
        assert!(h.observe().overlay_stack.is_empty());
        assert_eq!(top, h.assert_target_visible("more"));
        assert!(h.region_text("receipt").contains("Print job 1"));
    }
}

#[test]
fn refund_is_guarded_even_from_a_shortcut_and_removes_all_old_actions() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    h.dispatch_key_tokens(", a , r enter");
    h.read_app(|app| assert!(app.alarm && !app.refunded));
    h.dispatch_key_tokens(", r l enter");
    h.read_app(|app| assert!(app.refunded && !app.alarm));
    h.dispatch_key_tokens(", p");
    h.read_app(|app| assert_eq!(app.prints, 0));
    assert_eq!(h.observe().focused_id, "reset");
    assert!(!h.has_target("more"));
    h.click_target("reset");
    h.assert_target_visible("more");
    assert_eq!(h.observe().focused_id, "show");
}

#[test]
fn a_label_change_must_not_move_a_neighbor_under_the_pointer() {
    for width in [320., 400., 470., 480., 500., 510., 640.] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), width, 360.);
        let before = [
            "show", "pdf", "share", "print", "reminder", "refund", "more",
        ]
        .map(|id| (id, h.has_target(id).then(|| h.assert_target_visible(id))));
        h.dispatch_key_tokens(", a");
        for (id, bounds) in before {
            assert_eq!(
                bounds,
                h.has_target(id).then(|| h.assert_target_visible(id)),
                "{id} at {width}"
            );
        }
    }
}

#[test]
fn resizing_during_search_does_not_turn_enter_into_an_invocation() {
    for query in ["z", "p r i n t"] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), 640., 360.);
        h.dispatch_key_tokens("l l l");
        h.resize(320., 360.);
        h.click_target("more");
        assert_eq!(h.observe().focused_id, "print");
        h.dispatch_key_tokens(&format!("/ {query}"));
        h.resize(640., 360.);
        assert_eq!(h.observe().mode_kind, "Search");
        assert_eq!(h.observe().focused_id, "print");
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.prints, 0));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.prints, 1));
    }
}

#[test]
fn widening_after_an_action_recovers_its_own_button() {
    for resize_in_confirmation in [true, false] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), 300., 360.);
        h.click_target("more");
        h.click_target("refund");
        if resize_in_confirmation {
            h.resize(640., 360.);
        }
        h.dispatch_key_tokens("escape");
        h.resize(640., 360.);
        assert_eq!(h.observe().focused_id, "refund");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().overlay_stack, ["refund-ticket"]);
        h.read_app(|a| assert_eq!(a.prints, 0));
    }
}

#[test]
fn direct_and_menu_double_clicks_both_issue_a_single_job() {
    for width in [300., 640.] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), width, 360.);
        if !h.has_target("print") {
            h.click_target("more");
        }
        let (x, y) = h.assert_target_visible("print").center();
        h.double_click_at(x, y);
        h.read_app(|a| assert_eq!(a.prints, 1, "width {width}"));
    }
}

#[test]
fn palette_finds_exact_and_leading_words_before_fuzzy_matches() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    h.dispatch_key_tokens("space space s h a r e enter");
    assert_eq!(h.observe().overlay_stack, ["share-trip"]);
    h.dispatch_key_tokens("escape space space a d d enter");
    h.read_app(|a| assert!(a.alarm));
}

#[test]
fn an_accepted_preview_keeps_the_same_logical_command_as_results_expand() {
    for (query, target) in [("f", "refund"), ("a d d", "reminder"), ("p", "print")] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), 640., 360.);
        h.dispatch_key_tokens("l l l");
        h.resize(320., 360.);
        h.click_target("more");
        h.dispatch_key_tokens(&format!("/ {query}"));
        assert_eq!(h.observe().focused_id, target);
        h.resize(640., 360.);
        assert_eq!(h.observe().focused_id, target);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().focused_id, target);
    }
}

#[test]
fn shortening_the_search_updates_the_preview_before_acceptance() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    h.click_target("more");
    h.dispatch_key_tokens("/ r e f backspace");
    let state = h.observe();
    assert!(!state.status_msg.contains("/ref"));
    // Share is also a match when its button lives in the menu.
    assert!(matches!(state.focused_id.as_str(), "share" | "reminder"));
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, state.focused_id);
}

#[test]
fn a_result_parked_in_more_stays_the_result_of_search() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    h.click_target("more");
    h.dispatch_key_tokens("/ f");
    assert_eq!(h.observe().focused_id, "refund");
    h.resize(640., 360.);
    h.resize(320., 360.);
    h.dispatch_key_tokens("enter enter");
    assert_eq!(h.observe().focused_id, "refund");
    h.read_app(|a| assert_eq!(a.copies, 0));
}
#[test]
fn a_valid_local_command_retires_the_last_error() {
    let mut h = ShellTestHarness::new(Ticket::default());
    h.dispatch_key_tokens(", r l enter , p");
    assert!(h.observe().status_msg.contains("undefined"));
    h.dispatch_key_tokens(", r , p");
    h.read_app(|a| assert_eq!(a.prints, 1));
    assert!(!h.observe().status_msg.contains("undefined"));
}

#[test]
fn escape_restores_the_command_behind_a_focused_more_button() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    h.click_target("more");
    h.click_target("refund");
    h.dispatch_key_tokens("escape / s escape");
    assert_eq!(h.observe().focused_id, "more");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "refund");
}

#[test]
fn a_newly_visible_search_match_becomes_the_preview_before_enter() {
    for (lead, key, overlay) in [
        ("/ s h o w", "show", "pass"),
        ("/ r e f u n d", "refund", "refund-ticket"),
    ] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
        if key == "show" {
            h.click_target("more");
            assert_eq!(h.observe().overlay_stack, ["menu:more"]);
        }
        h.dispatch_key_tokens(lead);
        assert_eq!(h.observe().mode_kind, "Search");
        assert!(!h.has_target(key));
        h.resize(640., 360.);
        assert_eq!(h.observe().focused_id, key);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().focused_id, key);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().app["prints"], 0);
        assert_eq!(h.observe().overlay_stack, [overlay]);
    }
}

#[test]
fn the_toolbar_keeps_every_button_in_view_on_narrow_screens() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    for width in [320., 329., 346., 355., 360., 400.] {
        h.resize(width, 360.);
        for id in [
            "nav:screen:adaptive-commands",
            "nav:btn:palette",
            "nav:btn:theme",
            "nav:btn:help",
        ] {
            h.assert_target_visible(id);
        }
    }
    h.resize(320., 360.);
    h.click_target("nav:btn:help");
    assert!(!h.observe().overlay_stack.is_empty());
}

#[test]
fn a_retired_tag_cannot_supply_the_first_letter_of_the_next_command() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 800., 360.);
    h.dispatch_key_tokens("; r");
    let add = h.hint_keys_for("reminder").unwrap();
    h.dispatch_key_tokens(&add);
    assert_ne!(h.hint_keys_for("reminder").unwrap(), add);
    h.dispatch_key_tokens(&add);
    let print = h.hint_keys_for("print").unwrap();
    h.dispatch_key_tokens(&print);
    h.read_app(|t| {
        assert!(t.alarm);
        assert_eq!((t.prints, t.copies), (1, 0));
    });
}

#[test]
fn active_search_count_follows_the_result_through_more() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    h.click_target("more");
    h.dispatch_key_tokens("/ p");
    let narrow = h.observe().status_msg;
    h.resize(640., 360.);
    let wide = h.observe().status_msg;
    h.resize(320., 360.);
    let parked = h.observe().status_msg;
    assert_eq!(narrow, "1 match");
    assert!(
        wide.ends_with(" matches"),
        "expected multiple matches, got {wide}"
    );
    assert_eq!(parked, "More · Print");
    h.dispatch_key_tokens("backspace");
    assert_eq!(h.observe().status_msg, "Esc cancel");
    h.dispatch_key_tokens("z z z");
    assert_eq!(h.observe().status_msg, "No match");
}

#[test]
fn rapid_tags_and_their_count_reset_after_backspace_or_dispatch() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 800., 360.);
    h.dispatch_key_tokens("; r");
    let all = h.observe();
    let print = h.hint_keys_for("print").unwrap();
    let (first, last) = print.split_once(' ').unwrap();
    h.dispatch_key_tokens(first);
    let partial = h.observe();
    assert_ne!(partial.status_msg, all.status_msg);
    assert!(partial.active_hints.len() < all.active_hints.len());
    assert!(partial.active_hints.contains_key("print"));
    h.dispatch_key_tokens("backspace");
    assert_eq!(h.observe().status_msg, all.status_msg);
    h.dispatch_key_tokens(first);
    h.dispatch_key_tokens(last);
    h.read_app(|t| assert_eq!((t.prints, t.copies), (1, 0)));
    let after = h.observe();
    assert_eq!(after.active_hints, all.active_hints);
    assert_eq!(after.status_msg, all.status_msg);
}

#[test]
fn receipts_and_the_copied_trip_match_the_action() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 640., 360.);
    h.click_target("reminder");
    assert!(h.region_text("receipt").contains("Reminder set for 07:08"));
    h.click_target("reminder");
    assert!(h.region_text("receipt").contains("Reminder removed"));
    h.click_target("share");
    h.click_target("copy");
    assert_eq!(h.clipboard_text().unwrap(), TRIP);
    assert!(TRIP.contains("Basel") && TRIP.contains("07:18"), "{TRIP}");
}

#[test]
fn searching_for_a_hidden_command_says_where_it_is() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 320., 360.);
    assert!(!h.has_target("print"));
    let origin = h.observe().focused_id;
    h.dispatch_key_tokens("/ p");
    assert_ne!(h.observe().focused_id, origin);
    h.dispatch_key_tokens("r i n t");
    assert!(h.observe().status_msg.contains("In More"));
    assert_eq!(h.observe().focused_id, origin);
    h.dispatch_key_tokens("enter");
    let status = h.observe().status_msg;
    assert!(
        status.contains("In More") && status.contains("Print"),
        "{status}"
    );
    h.read_app(|a| assert_eq!(a.prints, 0));
}

#[test]
fn every_receipt_names_this_ticket() {
    for id in ["pdf", "print"] {
        let mut h = ShellTestHarness::with_viewport(Ticket::default(), 900., 630.);
        h.click_target(id);
        let receipt = h.region_text("receipt");
        assert!(receipt.contains("Ticket 0815"), "{receipt}");
    }
}

#[test]
fn the_ticket_and_every_dialog_name_the_same_trip() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 1440., 900.);
    let ticket = h.screen_text();
    assert_eq!(
        ticket,
        "Day ticket\tValid\nIC 108   ·   14 May\t2nd class\n07:18\nZürich HB\nPlatform 8\n53 min  →\n08:11\nBasel SBB\nPlatform 5\nCoach 3   ·   Seat 24\tQuiet carriage\nTicket 0815"
    );
    for (command, title, dialog) in [
        (
            "show",
            "Ticket 0815",
            "IC 108   ·   14 May   ·   07:18\nZürich HB → Basel SBB\nCoach 3   ·   Seat 24   ·   2nd class",
        ),
        (
            "share",
            "Share itinerary",
            "14 May · IC 108 · Zürich HB 07:18 → Basel SBB 08:11",
        ),
        (
            "refund",
            "Refund ticket 0815?",
            "IC 108 to Basel · 14 May · 07:18\nThis cancels the ticket and any reminder.",
        ),
    ] {
        h.click_target(command);
        assert_eq!(h.screen_text(), format!("{ticket}\n{dialog}"));
        assert_eq!(h.overlay_heading(), title);
        h.dispatch_key_tokens("escape");
    }
    h.click_target("reminder");
    assert!(
        h.screen_text()
            .contains("Reminder at 07:08\nReminder set for 07:08")
    );
}

#[test]
fn a_new_ticket_starts_its_own_print_count() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 900., 630.);
    h.dispatch_key_tokens(", p , r l enter , r , p");
    assert!(h.region_text("receipt").contains("Print job 1"));
}

#[test]
fn saving_a_pdf_prints_nothing_and_a_refund_ends_both() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 900., 630.);
    h.click_target("pdf");
    assert_eq!(h.observe().app["copies"], 1);
    assert_eq!(h.observe().app["prints"], 0);
    h.dispatch_app_msg(Msg::Confirm);
    h.dispatch_app_msg(Msg::Print);
    h.dispatch_app_msg(Msg::Reminder);
    assert_eq!(h.observe().app["prints"], 0);
    assert_eq!(h.observe().app["reminder"], false);
}

#[test]
fn prints_and_copies_have_their_own_numbers() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 640., 360.);
    for (id, receipt) in [
        ("pdf", "PDF copy 1"),
        ("print", "Print job 1"),
        ("print", "Print job 2"),
        ("pdf", "PDF copy 2"),
    ] {
        h.click_target(id);
        let text = h.region_text("receipt");
        assert!(text.contains(receipt), "{text}");
    }
}

#[test]
fn a_released_ticket_has_no_seat_and_the_page_fits() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 900., 630.);
    let fits = |h: &mut ShellTestHarness<Ticket>| {
        h.observe()
            .content_scroll
            .values()
            .all(|area| area.max_offset_px == 0.)
    };
    assert!(fits(&mut h));
    assert!(h.screen_text().contains("Quiet carriage"));
    h.dispatch_key_tokens(", r l enter");
    assert!(!h.screen_text().contains("Quiet carriage"));
    assert!(fits(&mut h));
}

#[test]
fn a_refunded_ticket_says_so_everywhere() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 1440., 900.);
    h.dispatch_key_tokens(", r l enter");
    assert_eq!(
        h.screen_text(),
        "Day ticket\tRefunded\nIC 108   ·   14 May\t2nd class\n07:18\nZürich HB\nPlatform 8\n53 min  →\n08:11\nBasel SBB\nPlatform 5\nSeat released\nTicket 0815 refunded"
    );
}

#[test]
fn reset_starts_over_with_a_new_ticket() {
    let mut h = ShellTestHarness::with_viewport(Ticket::default(), 900., 630.);
    let ticket = h.screen_text();
    h.dispatch_key_tokens(", d , r l enter , r");
    assert_eq!(h.screen_text(), ticket);
    h.dispatch_key_tokens(", d");
    let receipt = h.region_text("receipt");
    assert!(receipt.contains("PDF copy 1"), "{receipt}");
}
