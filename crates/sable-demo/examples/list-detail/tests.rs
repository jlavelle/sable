use super::*;
use sable::testkit::ShellTestHarness;

type Harness = ShellTestHarness<Inbox>;
const SIZES: [(f32, f32); 4] = [(340., 560.), (600., 450.), (640., 360.), (1440., 900.)];

fn start((width, height): (f32, f32)) -> Harness {
    Harness::with_viewport(Inbox::default(), width, height)
}

fn reply(h: &mut Harness, id: Id) -> String {
    h.read_app(|a| {
        a.reports
            .iter()
            .find(|(r, _)| r.number == id)
            .unwrap()
            .1
            .text
            .clone()
    })
}

fn results(h: &mut Harness) -> Vec<Id> {
    h.read_app(|a| a.visible().map(|r| r.number).collect())
}

#[test]
fn obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Inbox>();
    sable::testkit::verify_local_commands::<Inbox>(320., 360.);
    sable::testkit::verify_local_commands::<Inbox>(1440., 840.);
    sable::testkit::verify_zoomed::<Inbox>();
}

#[test]
fn reports_only_bridges_a_hidden_list() {
    let mut h = start((640., 520.));
    h.dispatch_key_tokens(", d");
    h.assert_target_visible("report:184");
    assert!(!h.has_target("detail:184:back"));
    h.dispatch_key_tokens("h");
    // Spatial navigation follows alignment. The open report stays put.
    assert!(h.observe().focused_id.starts_with("report:"));
    assert_eq!(h.observe().app["open"], 184);
    h.dispatch_key_tokens("l");
    assert_eq!(h.observe().focused_id, "detail:184:reply");
    h.dispatch_key_tokens("f");
    assert!(h.hint_keys_for("detail:184:back").is_none());
    let keys = h.hint_keys_for("report:185").unwrap();
    h.dispatch_key_tokens(&keys);
    assert_eq!(h.observe().app["open"], 185);
    assert_eq!(h.observe().focused_id, "detail:185:reply");

    h.resize(639., 520.);
    assert!(!h.has_target("report:185"));
    h.assert_target_visible("detail:185:back");
    h.click_target("detail:185:back");
    assert_eq!(h.observe().focused_id, "report:185");
    h.dispatch_key_tokens("enter f");
    let back = h.hint_keys_for("detail:185:back").unwrap();
    h.dispatch_key_tokens(&back);
    assert_eq!(h.observe().focused_id, "report:185");
    h.assert_invariants("single column return");
}

#[test]
fn widening_while_reports_has_focus_keeps_the_same_record() {
    for overlay in [false, true] {
        let mut h = start((639., 520.));
        h.dispatch_key_tokens(", d k");
        assert_eq!(h.observe().focused_id, "detail:184:back");
        if overlay {
            h.dispatch_key_tokens(", a");
        }
        h.resize(640., 520.);
        if overlay {
            h.dispatch_key_tokens("escape");
        }
        assert!(!h.has_target("detail:184:back"));
        assert_eq!(h.observe().focused_id, "detail:184:reply");
        h.assert_target_visible("report:184");
        h.resize(639., 520.);
        h.assert_target_visible("detail:184:reply");
        h.assert_invariants("reports retired");
    }
}

#[test]
fn a_closed_report_without_a_reply_can_still_be_read_and_left() {
    for size in [(639., 520.), (640., 520.)] {
        let mut h = start(size);
        h.dispatch_key_tokens("j j enter , c");
        assert_eq!(h.observe().app["open"], 183);
        if size.0 < 640. {
            assert_eq!(h.observe().focused_id, "detail:183:back");
            h.click_target("detail:183:back");
        }
        assert_eq!(h.observe().focused_id, "filter");
        h.click_target("scope:closed");
        h.click_target("report:183");
        h.assert_region_visible("report-title");
        if size.0 < 640. {
            assert_eq!(h.observe().focused_id, "detail:183:back");
            h.resize(640., 520.);
        }
        assert_eq!(h.observe().focused_id, "report:183");
        assert!(!h.has_target("detail:183:back"));
        h.resize(639., 520.);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().focused_id, "detail:183:back");
        h.assert_invariants("no detail action");
    }
}

#[test]
fn a_pending_arrival_does_not_move_the_next_action() {
    for size in SIZES {
        let mut h = start(size);
        assert_eq!(h.observe().focused_id, "report:185");
        assert_eq!(h.observe().app["open"], 184);
        let eli = h.assert_target_visible("report:185");
        h.dispatch_key_tokens(", i");
        assert_eq!(h.assert_target_visible("report:185"), eli, "{size:?}");
        h.dispatch_key_tokens(", l");
        assert_eq!(h.observe().focused_id, "report:185");
        assert_eq!(results(&mut h)[..3], [186, 185, 184]);
        assert_eq!(h.observe().app["open"], 184);
        h.assert_target_visible("report:185");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().focused_id, "detail:185:reply");
        assert_eq!(h.observe().app["open"], 185);
        h.assert_target_visible("detail:185:reply");
        h.assert_invariants("new first row");
    }
}

#[test]
fn same_title_different_replies_and_a_resize_in_insert() {
    let mut h = start((880., 520.));
    let maya = reply(&mut h, 184);
    h.dispatch_key_tokens("enter e i");
    let text = "Eli — 水 🧳 e\u{301}";
    h.simulate_input(text);
    h.resize(400., 520.);
    h.assert_target_visible("detail:185:reply");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.click_target("detail:185:copy");
    assert_eq!(h.clipboard_text().as_deref(), Some(text));
    h.dispatch_key_tokens(", b j enter");
    assert_eq!(h.observe().focused_id, "detail:184:reply");
    h.click_target("detail:184:copy");
    assert_eq!(h.clipboard_text(), Some(maya.clone()));
    assert_eq!(reply(&mut h, 184), maya);
    assert_eq!(reply(&mut h, 185), text);
}

#[test]
fn filter_can_hide_the_open_report_and_clear_recovers_from_zero() {
    for size in SIZES {
        let mut h = start(size);
        let original = reply(&mut h, 184);
        h.click_target("filter");
        h.dispatch_key_tokens("e l i escape escape");
        assert_eq!(results(&mut h), [185]);
        assert_eq!(h.observe().app["open"], 184);
        h.dispatch_key_tokens("e shift-a x escape escape");
        assert!(results(&mut h).is_empty());
        h.assert_region_visible("empty");
        h.dispatch_key_tokens(", d");
        h.assert_target_visible("detail:184:copy");
        h.click_target("detail:184:copy");
        assert_eq!(h.clipboard_text(), Some(original));
        h.dispatch_key_tokens(", b");
        assert_eq!(h.observe().focused_id, "filter");
        h.click_target("clear");
        assert_eq!(results(&mut h).len(), 6);
        assert_eq!(h.observe().app["open"], 184);
    }
}

#[test]
fn palette_and_shortcuts_clear_the_same_filter_as_the_button() {
    for size in [(320., 360.), (640., 360.)] {
        for clear in ["space s c", "space space c l e a r enter"] {
            let mut h = start(size);
            let original = reply(&mut h, 184);
            h.dispatch_key_tokens(", a e i b a c k");
            h.click_target("has-draft");
            h.click_target("apply");
            assert_eq!(results(&mut h), [184]);
            h.dispatch_key_tokens(clear);
            assert_eq!(results(&mut h), [185, 184, 183, 182, 181, 180], "{clear}");
            assert_eq!(h.observe().focused_id, "filter");
            assert!(!h.read_app(|a| a.filters.active()));
            assert_eq!(h.observe().app["open"], 184);
            assert_eq!(reply(&mut h, 184), original);
            h.dispatch_key_tokens("j space s c");
            assert_eq!(h.observe().focused_id, "report:185");
            h.assert_invariants(clear);
        }
    }
}

#[test]
fn another_operator_closing_during_insert_keeps_the_last_character() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", d e 0 shift-c");
        h.simulate_input("  改札\nCounter 3  ");
        h.dispatch_app_msg(Msg::Close(184));
        assert_eq!(reply(&mut h, 184), "  改札\nCounter 3  ");
        assert!(!results(&mut h).contains(&184));
        assert!(h.observe().app["closed"].as_bool().unwrap());
        assert_eq!(h.observe().focused_id, "detail:184:copy", "{size:?}");
        assert!(
            !h.observe()
                .visible_targets
                .iter()
                .any(|s| s == "detail:184:send")
        );
        h.click_target("detail:184:copy");
        assert_eq!(h.clipboard_text().as_deref(), Some("  改札\nCounter 3  "));
        h.assert_invariants("closed during insert");
    }
}

#[test]
fn closing_a_different_report_never_cancels_this_review() {
    let mut h = start((400., 520.));
    h.dispatch_key_tokens(", r");
    h.dispatch_app_msg(Msg::Close(185));
    assert_eq!(h.observe().focused_id, "confirm:accept");
    h.assert_overlay_visible();
    h.repeat_key("enter");
    assert!(h.read_app(|a| a.deliveries.is_empty()));
    h.dispatch_key_tokens("enter");
    assert_eq!(h.read_app(|a| a.deliveries.clone()), [184]);
    let again = reply(&mut h, 184);
    h.dispatch_app_msg(Msg::Send(184, again));
    assert_eq!(h.read_app(|a| a.deliveries.len()), 1);
}

#[test]
fn closure_revokes_the_exact_offer_and_preserves_copy() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", d , r");
        let text = reply(&mut h, 184);
        h.assert_overlay_visible();
        h.dispatch_app_msg(Msg::Close(184));
        assert!(h.observe().overlay_stack.is_empty());
        h.dispatch_app_msg(Msg::Send(184, text.clone()));
        assert!(h.read_app(|a| a.deliveries.is_empty()));
        assert_eq!(h.observe().focused_id, "detail:184:copy");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.clipboard_text(), Some(text));
    }
}

#[test]
fn a_reply_can_only_send_the_reviewed_version_to_the_named_person() {
    let mut h = start((880., 520.));
    let text = reply(&mut h, 184);
    h.dispatch_key_tokens(", r escape enter");
    h.dispatch_app_msg(Msg::Send(184, text.clone()));
    assert!(h.read_app(|a| a.deliveries.is_empty()));
    h.dispatch_app_msg(Msg::Open(184));
    h.dispatch_app_msg(Msg::Write(184, "Changed".into()));
    h.dispatch_app_msg(Msg::Send(184, text));
    assert!(h.read_app(|a| a.deliveries.is_empty()));
}

#[test]
fn types_are_alternatives_and_bounds_are_inclusive() {
    let a = Inbox::default();
    let mut f = Filters::default();
    let matches = |f: &Filters| {
        a.available()
            .filter(|(r, d)| f.matches(*r, d.has_draft()))
            .map(|(r, _)| r.number)
            .collect::<Vec<_>>()
    };
    f.change(Edit::Type(Kind::Bag));
    f.change(Edit::Type(Kind::Book));
    assert_eq!(matches(&f), [185, 184, 183, 181, 180]);
    f.change(Edit::Train(Some("IC 108")));
    f.change(Edit::From("08:41".into()));
    f.change(Edit::To("08:52".into()));
    assert_eq!(matches(&f), [184, 183]);
    f.change(Edit::Drafts);
    assert_eq!(matches(&f), [184]);
    f.change(Edit::Reset);
    f.change(Edit::Text("  ZÜRICH  \u{200b} 183  ".into()));
    assert_eq!(matches(&f), [183]);
}

#[test]
fn valid_times_are_optional_local_times_in_the_same_day() {
    let mut f = Filters::default();
    for t in ["", "00:00", "23:59"] {
        f.change(Edit::From(t.into()));
        assert_eq!(f.error(), None);
    }
    f.change(Edit::To("23:59".into()));
    assert_eq!(f.error(), None);
    f.change(Edit::To("00:01".into()));
    assert_eq!(f.error().unwrap().0, "to");
    for invalid in [
        "7:01",
        "08:60",
        "09:0q",
        "12:00 ",
        "24:00",
        "zürich",
        "０９:０１",
    ] {
        f.change(Edit::From(invalid.into()));
        assert_eq!(f.error().unwrap().0, "from", "{invalid}");
    }
}

#[test]
fn preview_includes_live_text_while_the_inbox_waits_for_apply() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", a");
        h.assert_overlay_visible();
        for id in [
            "keywords",
            "bags",
            "books",
            "keys",
            "train:any",
            "train:ic61",
            "from",
            "to",
            "has-draft",
            "reset",
            "cancel",
            "apply",
        ] {
            h.assert_target_visible(id);
        }
        h.dispatch_key_tokens("e i b a c k");
        assert!(h.region_text("matches").contains("2 matches"));
        assert_eq!(results(&mut h).len(), 6);
        h.click_target("train:ic108");
        assert!(h.region_text("matches").contains("1 match"));
        h.click_target("bags");
        h.click_target("has-draft");
        h.click_target("from");
        h.dispatch_key_tokens("0 8 : 5 2");
        h.click_target("apply");
        assert_eq!(results(&mut h), [184]);
        assert_eq!(h.observe().focused_id, "filter");
        assert_eq!(h.read_app(|a| a.filters.text.clone()), "back");
        h.dispatch_key_tokens(", a");
        h.click_target("reset");
        assert!(h.region_text("matches").contains("6 matches"));
        h.click_target("cancel");
        assert_eq!(results(&mut h), [184]);
        h.dispatch_key_tokens(", a");
        h.click_target("reset");
        h.dispatch_key_tokens("escape");
        assert_eq!(results(&mut h), [184]);
        h.click_target("clear");
        assert_eq!(results(&mut h).len(), 6);
        h.assert_invariants("round trip");
    }
}

#[test]
fn invalid_time_guides_repair_without_moving_buttons_or_applying() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", a");
        let controls =
            |h: &mut Harness| ["reset", "cancel", "apply"].map(|id| h.assert_target_visible(id));
        let before = controls(&mut h);
        h.click_target("from");
        h.dispatch_key_tokens("0 9 : 6 0");
        assert_eq!(h.target_label("apply"), "Fix time");
        assert_eq!(controls(&mut h), before, "{size:?}");
        h.click_target("apply");
        assert_eq!(h.observe().focused_id, "from");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        assert!(!h.read_app(|a| a.filters.active()));
        h.dispatch_key_tokens("0 shift-c 0 8 : 5 2 escape escape");
        assert_eq!(controls(&mut h), before);
        h.click_target("apply");
        assert_eq!(results(&mut h), [185, 184]);
    }
}

#[test]
fn a_closed_draft_survives_another_report_and_remains_searchable() {
    for size in SIZES {
        let mut h = start(size);
        let original = reply(&mut h, 184);
        h.dispatch_key_tokens("enter i x");
        h.dispatch_app_msg(Msg::Close(184));
        h.dispatch_key_tokens("y escape escape , b");
        assert_eq!(reply(&mut h, 185), "xy");
        assert_eq!(h.observe().app["open"], 185);
        h.click_target("scope:closed");
        h.dispatch_key_tokens(", a");
        h.click_target("has-draft");
        h.click_target("apply");
        assert_eq!(results(&mut h), [184]);
        h.click_target("report:184");
        assert_eq!(h.observe().focused_id, "detail:184:copy");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.clipboard_text(), Some(original));
        assert!(
            h.observe()
                .visible_targets
                .iter()
                .all(|id| !id.ends_with(":send") && !id.ends_with(":reply"))
        );
        h.dispatch_key_tokens(", b");
        h.click_target("scope:active");
        assert_eq!(results(&mut h), [185, 182]);
    }
}

#[test]
fn restore_the_interrupted_report_when_a_dialog_outlives_its_editor() {
    for size in SIZES {
        for exit in ["escape", "cancel", "custom:close"] {
            let mut h = start(size);
            h.dispatch_key_tokens(", d , a");
            h.click_target("has-draft");
            h.dispatch_app_msg(Msg::Close(184));
            assert!(h.region_text("matches").contains("1 match"));
            if exit == "escape" {
                h.dispatch_key_tokens(exit)
            } else {
                h.click_target(exit)
            }
            assert_eq!(h.observe().focused_id, "detail:184:copy");
            assert!(h.read_app(|app| app.search.is_none() && !app.filters.active()));
        }
    }
}

#[test]
fn resizing_and_focusing_a_shared_toolbar_keeps_the_same_page() {
    for (keys, target) in [("j l", "detail:184:reply"), (", d h", "report:184")] {
        let mut h = start((800., 520.));
        h.dispatch_key_tokens(keys);
        h.resize(400., 520.);
        h.assert_target_visible(target);
        h.click_target("events");
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "events");
        h.assert_target_visible(target);
    }
}

#[test]
fn committing_a_filter_does_not_move_the_pressed_row() {
    for size in [(400., 520.), (640., 360.)] {
        for input in ["", "1", "i c"] {
            let mut h = start(size);
            h.dispatch_key_tokens("j j j j j");
            assert_eq!(h.observe().focused_id, "report:180");
            h.click_target("filter");
            if !input.is_empty() {
                h.dispatch_key_tokens(input)
            }
            h.assert_target_visible("report:180");
            h.click_target("report:180");
            assert_eq!(h.observe().app["open"], 180, "{size:?} {input}");
        }
        let mut h = start(size);
        h.dispatch_key_tokens("j j j j j , i , l");
        assert_eq!(h.observe().focused_id, "report:180");
        h.assert_target_visible("report:180");
        h.dispatch_key_tokens(", g");
        h.assert_target_visible("report:186");
        assert_eq!(h.observe().focused_id, "report:186");
        assert_eq!(h.observe().app["open"], 184);
    }
}

#[test]
fn a_real_send_click_is_one_decision_even_if_repeated() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens("enter i");
        let draft = "a\nb\nc\nd\ne\nf\ng";
        h.commit_text(draft);
        h.dispatch_key_tokens("escape escape j");
        assert_eq!(h.observe().focused_id, "detail:185:send", "{size:?}");
        let (x, y) = h.assert_target_visible("detail:185:send").center();
        h.double_click_at(x, y);
        assert_eq!(h.observe().focused_id, "confirm:accept");
        h.repeat_key("enter");
        assert!(h.read_app(|a| a.deliveries.is_empty()));
        h.click_target("confirm:accept");
        assert_eq!(h.read_app(|a| a.deliveries.clone()), [185]);
        assert_eq!(reply(&mut h, 185), draft);
    }
}

#[test]
fn long_confirmation_pins_its_actions_and_can_reach_both_ends() {
    let mut h = start((1440., 900.));
    h.dispatch_key_tokens("enter i");
    h.commit_text(&"A line\n".repeat(60));
    h.dispatch_key_tokens("escape escape , r");
    for size in SIZES {
        h.resize(size.0, size.1);
        h.assert_overlay_visible();
        h.assert_target_visible("confirm:accept");
        h.assert_target_visible("confirm:cancel");
        h.dispatch_key_tokens("shift-g");
        let sc = &h.observe().content_scroll["confirm:summary"];
        assert!(sc.max_offset_px > 0.);
        assert_eq!(sc.offset_px, sc.max_offset_px);
        h.dispatch_key_tokens("g g");
        assert_eq!(h.observe().content_scroll["confirm:summary"].offset_px, 0.);
    }
    h.click_target("confirm:cancel");
    assert!(h.read_app(|a| a.deliveries.is_empty()));
}

#[test]
fn only_substantive_replies_can_be_sent_and_copy_retains_spacing() {
    for text in [
        " ",
        "\t",
        "\n",
        "\u{200b}",
        "\u{feff}",
        "\u{ad}",
        "\u{3164}",
        "\u{fe0f}",
        "  \u{200d}",
    ] {
        let mut h = start((400., 520.));
        h.dispatch_key_tokens("enter i");
        h.commit_text(text);
        h.assert_invariants("before blur");
        h.click_target("detail:185:copy");
        assert_eq!(h.clipboard_text().as_deref(), Some(text));
        for key in ["y y", "ctrl-c"] {
            h.write_clipboard_text("old");
            h.dispatch_key_tokens(key);
            assert_eq!(h.clipboard_text().as_deref(), Some(text));
        }
        assert!(
            !h.observe()
                .visible_targets
                .iter()
                .any(|s| s == "detail:185:send")
        );
        h.dispatch_app_msg(Msg::Review(185));
        assert!(h.observe().overlay_stack.is_empty());
        assert!(!h.read_app(|a| a.current().1.has_draft()));
    }
}

#[test]
fn match_canonically_equivalent_text_without_overwriting_the_query() {
    let mut h = start((400., 520.));
    let query = "Zu\u{308}rich";
    h.dispatch_key_tokens("k i");
    h.commit_text(query);
    h.dispatch_key_tokens("escape escape");
    assert_eq!(results(&mut h), [183]);
    assert_eq!(h.read_app(|a| a.filters.text.clone()), query);
    assert!(!h.observe().app.to_string().contains("rich"));
    h.dispatch_key_tokens(", a");
    assert!(h.region_text("matches").contains("1 match"));
}

#[test]
fn keyboard_reaches_every_option_and_apply_is_below_the_last_input() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", a j enter / f i n d enter");
        assert_eq!(h.observe().focused_id, "keywords");
        let ids = h.observe().visible_targets;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..ids.len() {
            seen.insert(h.observe().focused_id);
            h.dispatch_key_tokens("tab");
        }
        for id in ids {
            assert!(seen.contains(&id), "missed {id} at {size:?}")
        }
        h.dispatch_key_tokens("shift-tab");
        assert_eq!(h.observe().focused_id, "custom:close");
        h.click_target("has-draft");
        h.dispatch_key_tokens("j");
        assert_eq!(h.observe().focused_id, "apply", "{size:?}");
    }
}

#[test]
fn dismissing_a_dialog_cannot_select_text_on_the_screen_below() {
    let mut h = start((400., 520.));
    h.dispatch_key_tokens(", a");
    assert!(h.assert_overlay_visible().y > 61.);
    h.double_click_at(75., 61.);
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn shared_header_focus_survives_round_trip_resize_even_under_an_overlay() {
    for overlay in [false, true] {
        let mut h = start((400., 520.));
        h.dispatch_key_tokens(", d k k");
        assert_eq!(h.observe().focused_id, "events");
        if overlay {
            h.dispatch_key_tokens("enter")
        }
        h.resize(800., 520.);
        h.resize(400., 520.);
        if overlay {
            h.dispatch_key_tokens("escape")
        }
        h.assert_target_visible("detail:184:reply");
    }
}

#[test]
fn the_last_toggle_is_a_new_navigation_origin() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", a");
        h.click_target("from");
        h.dispatch_key_tokens("0 8 : 2 6 escape escape");
        h.click_target("to");
        h.dispatch_key_tokens("0 8 : 5 2 escape escape j x j");
        assert_eq!(h.observe().focused_id, "apply", "{size:?}");
        h.dispatch_key_tokens("enter");
        assert_eq!(results(&mut h), [184, 182]);
    }
}

#[test]
fn a_local_command_cannot_revive_a_closed_arrival() {
    let mut h = start((400., 520.));
    h.dispatch_key_tokens(", i , g enter ,");
    assert_eq!(h.observe().app["open"], 186);
    h.dispatch_app_msg(Msg::Close(186));
    h.dispatch_key_tokens("g");
    assert!(h.observe().app["closed"].as_bool().unwrap());
    assert!(!results(&mut h).contains(&186));
    assert!(!h.observe().status_msg.contains("filter"));
}

#[test]
fn canceled_review_cannot_be_replayed_against_an_unchanged_draft() {
    let mut h = start((400., 520.));
    let draft = reply(&mut h, 184);
    h.dispatch_key_tokens(", r tab enter");
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_app_msg(Msg::Send(184, draft));
    assert!(h.read_app(|a| a.deliveries.is_empty()));
}

#[test]
fn a_new_filter_cannot_leave_a_dead_jump_shortcut() {
    let mut h = start((400., 520.));
    h.dispatch_key_tokens(", i , l");
    h.click_target("filter");
    h.dispatch_key_tokens("e l i escape escape");
    assert_eq!(results(&mut h), [185]);
    assert!(!h.observe().status_msg.contains(",g"));
    h.dispatch_key_tokens(",");
    assert!(!h.observe().local_commands.unwrap().contains_key(&'g'));
}

#[test]
fn retire_only_revoked_commands_even_when_the_open_item_has_changed() {
    for menu in [",", "space m", "space space 1 8 6", "events"] {
        let mut h = start((320., 360.));
        h.dispatch_key_tokens(", i , g enter , b j enter");
        assert_eq!(h.observe().app["open"], 185);
        if menu == "events" {
            h.click_target("events");
        } else {
            h.dispatch_key_tokens(menu);
        }
        let target = "picker:option:local:g";
        let palette = menu.starts_with("space space");
        if palette {
            assert_eq!(h.target_label(target), "Focus #186 in Active");
        }
        h.dispatch_app_msg(Msg::Close(186));
        if menu == "events" {
            assert!(h.observe().overlay_stack.is_empty());
            assert_eq!(h.observe().focused_id, "events");
        } else {
            let expired = "Report #186 is no longer active";
            if palette {
                assert_eq!(h.target_label(target), expired);
                h.dispatch_key_tokens("enter");
            } else {
                let labels = h.observe().local_commands.unwrap();
                assert!(!labels.contains_key(&'g'));
                assert!(labels[&'c'].contains("#185"));
                h.dispatch_key_tokens("g");
            }
            assert_eq!(h.observe().status_msg, expired, "{menu}");
        }
        assert_eq!(h.observe().app["open"], 185);
        assert!(!h.observe().app["closed"].as_bool().unwrap());
        assert!(!results(&mut h).contains(&186));
        h.assert_invariants(menu);
    }
}

#[test]
fn looking_up_an_absent_report_cannot_schedule_another_reports_closure() {
    // A fuzzy match used to take "18" from #184 and "6" from a trailing
    // duration. Try both pickers before and after #186 leaves the inbox.
    for menu in ["events", "palette"] {
        let mut h = start((320., 360.));
        for open in [184, 185] {
            if open == 185 {
                h.dispatch_key_tokens(", i , g enter , c");
                h.dispatch_app_msg(Msg::Open(open));
            }
            if menu == "events" {
                h.click_target("events");
            } else {
                h.dispatch_key_tokens("space space");
            }
            h.dispatch_key_tokens("1 8 6 enter");
            assert_eq!(h.observe().overlay_stack, [menu], "{open}");
            assert_eq!(h.observe().app["open"], open);
            assert!(h.read_app(|a| a.closing.is_none() && a.current().1.writable()));
            h.dispatch_key_tokens("escape");
        }
    }
}

#[test]
fn dismissing_an_overlay_reveals_the_parked_row_after_a_background_resize() {
    for (menu, exit) in [
        (", a", "escape"),
        (", a", "cancel"),
        (", a", "custom:close"),
        ("space space", "escape"),
        (", r", "escape"),
    ] {
        let mut h = start((1440., 900.));
        h.dispatch_key_tokens("j j j j j");
        assert_eq!(h.observe().focused_id, "report:180");
        h.dispatch_key_tokens(menu);
        h.resize(320., 360.);
        h.assert_overlay_visible();
        if exit == "escape" {
            h.dispatch_key_tokens(exit);
        } else {
            h.click_target(exit);
        }
        assert_eq!(h.observe().focused_id, "report:180", "{menu} {exit}");
        h.assert_target_visible("report:180");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().app["open"], 180);
    }
}

#[test]
fn adding_a_filtered_arrival_returns_to_the_interrupted_side() {
    for size in [(400., 520.), (900., 600.)] {
        for detail in [true, false] {
            let mut h = start(size);
            h.click_target("filter");
            h.dispatch_key_tokens("e l i");
            h.click_target("report:185");
            h.dispatch_key_tokens(", i i h e l l o");
            if !detail {
                h.dispatch_key_tokens("escape escape , b");
            }
            h.click_target("new");
            assert_eq!(results(&mut h), [185]);
            assert_eq!(reply(&mut h, 185), "hello");
            assert_eq!(h.observe().app["open"], 185);
            assert!(!h.read_app(|a| a.pending));
            let expected = if detail { "detail:185:reply" } else { "filter" };
            assert_eq!(h.observe().focused_id, expected);
            h.resize(400., 520.);
            h.assert_target_visible(expected);
            h.assert_invariants("nonmatching arrival");
        }
    }
}

#[test]
fn a_live_filter_hides_and_restores_the_last_event_before_blur() {
    for size in SIZES {
        let mut h = start(size);
        h.dispatch_key_tokens(", i , l , c");
        h.click_target("filter");
        h.dispatch_key_tokens("e l i");
        assert!(!h.has_target("events"));
        h.dispatch_key_tokens("backspace backspace backspace");
        h.assert_target_visible("events");
        h.click_target("events");
        assert_eq!(h.observe().overlay_stack, ["events"]);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().focused_id, "report:186");
    }
}

#[test]
fn the_palette_does_not_offer_missing_screens() {
    let mut h = start((320., 360.));
    h.dispatch_key_tokens("space space s c r e e n");
    assert!(!h.has_target("picker:option:view-2"));
    assert!(!h.has_target("picker:option:view-3"));
    h.dispatch_key_tokens("space 2 enter");
    assert_eq!(h.observe().overlay_stack, ["palette"]);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "report:185");
}

#[test]
fn a_retiring_events_button_keeps_the_reader_and_its_next_action() {
    for size in [(400., 520.), (900., 640.)] {
        for button in ["new", "events"] {
            let mut h = start(size);
            let maya = reply(&mut h, 184);
            h.click_target("filter");
            h.dispatch_key_tokens("m a y a");
            h.click_target("report:184");
            h.dispatch_key_tokens(", i , c");
            assert_eq!(h.observe().focused_id, "detail:184:copy");
            h.click_target(button);
            if button == "events" {
                h.dispatch_key_tokens("enter");
            }
            assert!(!h.has_target("events"));
            assert_eq!(h.observe().focused_id, "detail:184:copy", "{button}");
            h.resize(400., 520.);
            h.dispatch_key_tokens("enter");
            assert_eq!(h.clipboard_text(), Some(maya));
            assert_eq!(h.observe().app["open"], 184);
            h.assert_target_visible("detail:184:copy");
            h.assert_invariants("toolbar retired");
        }
    }
}

#[test]
fn a_worker_cannot_move_palette_rows_under_the_pointer() {
    for size in [(320., 360.), (400., 520.), (640., 360.)] {
        let mut h = start(size);
        h.dispatch_key_tokens(", i , g enter i a b c escape escape space space 1 8 6 down");
        let target = "picker:option:local:g";
        let old = h.observe().target_bounds;
        h.dispatch_app_msg(Msg::Close(186));
        assert_eq!(h.target_label(target), "Report #186 is no longer active");
        for (id, bounds) in &h.observe().target_bounds {
            assert_eq!(old.get(id), Some(bounds), "{size:?} {id}");
        }
        let (x, y) = old[target].bounds.center();
        h.click_at(x, y);
        assert_eq!(h.observe().app["open"], 186);
        assert_eq!(h.observe().status_msg, "Report #186 is no longer active");
        assert!(h.observe().overlay_stack.is_empty());
        h.assert_invariants("expired action");
    }
}

#[test]
fn copy_from_an_idle_dialog_field_reads_only_the_staged_text() {
    for key in ["ctrl-c", "y y"] {
        let mut h = start((320., 360.));
        h.dispatch_key_tokens(", a i a ctrl-q tab b escape escape");
        h.write_clipboard_text("unchanged");
        h.dispatch_key_tokens(key);
        assert_eq!(h.clipboard_text().as_deref(), Some("a\tb"), "{key}");
        assert_eq!(h.observe().focused_id, "keywords");
        assert_eq!(h.observe().overlay_stack, ["advanced"]);
        assert!(h.read_app(|a| a.filters.text.is_empty()));
        h.dispatch_key_tokens("escape");
        assert!(h.observe().overlay_stack.is_empty());
        assert!(h.read_app(|a| a.filters.text.is_empty()));
    }
}

#[test]
fn double_clicking_fix_time_starts_one_correction() {
    let mut h = start((320., 360.));
    h.dispatch_key_tokens(", a");
    h.click_target("from");
    h.dispatch_key_tokens("0 8 : 6 4");
    let (x, y) = h.assert_target_visible("apply").center();
    h.double_click_at(x, y);
    assert_eq!(h.observe().focused_id, "from");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    h.dispatch_key_tokens("0 shift-c 0 8 : 2 6 tab");
    assert_eq!(h.observe().focused_id, "to");
    assert_eq!(h.observe().mode_badge, "INSERT");
    assert!(h.region_text("matches").contains("match"));
    h.assert_invariants("after correcting a time");
}

#[test]
fn adding_one_report_keeps_both_the_new_and_the_focused_card_visible() {
    for width in [320., 400., 639., 640.] {
        let mut h = start((width, 360.));
        h.dispatch_key_tokens(", i , l");
        assert_eq!(h.observe().focused_id, "report:185");
        h.assert_target_visible("report:186");
        h.assert_target_visible("report:185");
    }
}

#[test]
fn a_switch_in_a_dialog_answers_the_same_keys_as_on_a_page() {
    let mut h = start((640., 480.));
    h.dispatch_key_tokens(", a");
    h.click_target("has-draft");
    let on = |h: &mut ShellTestHarness<_>| h.observe().app["staged"]["options"].to_string();
    let first = on(&mut h);
    h.dispatch_key_tokens("x");
    let flipped = on(&mut h);
    assert_ne!(flipped, first);
    h.dispatch_key_tokens("enter");
    assert_eq!(on(&mut h), first);
    let theme = h.observe().theme;
    h.dispatch_key_tokens("space t t");
    let after = h.observe();
    assert_ne!(after.theme, theme);
    assert_eq!(after.overlay_stack, ["advanced"]);
    assert_eq!(after.focused_id, "has-draft");
    assert_eq!(on(&mut h), first);
}

#[test]
fn a_filter_form_can_be_corrected_and_sent_without_leaving_the_keys() {
    let mut h = start((640., 480.));
    h.dispatch_key_tokens(", a");
    h.click_target("from");
    h.dispatch_key_tokens("9 tab z enter");
    h.click_target("apply");
    h.dispatch_key_tokens("escape");
    for (keys, field) in [("] e", "to"), ("] e", "from"), ("[ e", "to")] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, field, "{keys}");
    }
    h.dispatch_key_tokens("ctrl-enter");
    assert_eq!(h.observe().overlay_stack, ["advanced"]);
    assert_eq!(h.observe().focused_id, "from");
    h.dispatch_key_tokens("escape ] e enter ctrl-u enter [ e enter ctrl-u 0 8 : 2 6 ctrl-enter");
    h.repeat_key("ctrl-enter");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.observe().app["filters"]["options"], "From 08:26");
}

#[test]
fn stepping_a_time_changes_one_number_and_keeps_its_digits() {
    let mut h = start(SIZES[0]);
    h.dispatch_key_tokens(", a");
    h.click_target("from");
    h.dispatch_key_tokens("0 7 : 5 9 escape 0 escape ctrl-a");
    let from = |h: &mut Harness| h.read_app(|a| a.search.as_ref().unwrap().from.clone());
    assert_eq!(from(&mut h), "08:59");
    h.dispatch_key_tokens("u e $ escape ctrl-a");
    assert_eq!(from(&mut h), "07:60");
    assert_eq!(h.target_label("apply"), "Fix time");
}

#[test]
fn clearing_the_filters_has_one_key_and_keeps_the_drafts() {
    let mut h = start((640., 360.));
    h.click_target("filter");
    h.simulate_input("eli");
    h.dispatch_key_tokens("escape escape , u");
    assert_eq!(h.observe().status_msg, ", u is undefined");
    let draft = reply(&mut h, 184);
    h.dispatch_key_tokens("space s c");
    assert_eq!(results(&mut h).len(), 6);
    assert_eq!(reply(&mut h, 184), draft);
}
