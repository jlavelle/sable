use super::*;
use sable::testkit::ShellTestHarness;

#[test]
fn laws() {
    sable::testkit::verify_app_laws::<Notice>();
    sable::testkit::verify_local_commands::<Notice>(320., 360.);
    sable::testkit::verify_local_commands::<Notice>(1440., 840.);
    sable::testkit::verify_zoomed::<Notice>();
}

#[test]
fn the_message_and_action_row_survive_the_column_boundary() {
    let mut h = ShellTestHarness::new(Notice::default());
    h.dispatch_key_tokens("i");
    for (width, height) in [
        (1440., 900.),
        (600., 450.),
        (599., 450.),
        (400., 520.),
        (400., 360.),
        (320., 360.),
        (640., 360.),
    ] {
        h.resize(width, height);
        let obs = h.observe();
        assert_eq!(obs.focused_id, "message");
        assert_eq!(obs.mode_badge, "INSERT");
        assert_eq!(h.has_target("details"), width < 600.);
        assert_eq!(obs.regions.contains_key("revision"), width >= 600.);
        h.assert_target_visible("message");
        for region in ["subject", "change", "guidance"] {
            h.assert_region_visible(region);
        }
        let save = h.assert_target_visible("save");
        let review = h.assert_target_visible("review");
        h.simulate_input("a");
        h.assert_invariants("editing across the breakpoint");
        assert_eq!(save, h.assert_target_visible("save"));
        assert_eq!(review, h.assert_target_visible("review"));
    }
    h.click_target("save");
    h.read_app(|app| assert_eq!(app.saved, Some(format!("aaaaaaa{INITIAL}"))));
}

#[test]
fn dismissing_details_returns_to_the_same_character_even_when_the_button_is_gone() {
    for close in ["escape", "back", "custom:close"] {
        let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 360.);
        h.dispatch_key_tokens("e l l i");
        h.simulate_input("x");
        h.click_target("details");
        assert_eq!(h.observe().overlay_stack, ["details"]);
        h.assert_overlay_visible();
        h.assert_region_visible("revision");
        h.resize(640., 360.);
        if close == "escape" {
            h.dispatch_key_tokens(close);
        } else {
            h.click_target(close);
        }
        assert!(!h.has_target("details"));
        assert_eq!(h.observe().focused_id, "message");
        h.dispatch_key_tokens("e r y escape");
        h.read_app(|app| assert_eq!(app.draft, INITIAL.replacen("IC", "ICy", 1)));
    }
}

#[test]
fn invalid_drafts_cannot_be_published_and_repair_keeps_the_pointer_target() {
    for (width, height) in [(320., 360.), (400., 520.), (600., 450.), (640., 360.)] {
        let mut h = ShellTestHarness::with_viewport(Notice::default(), width, height);
        let button = h.assert_target_visible("review");
        let (x, y) = button.center();
        h.dispatch_key_tokens("e g g d shift-g");
        assert!(h.region_text("guidance").contains("Enter a message"));
        assert_eq!(button, h.assert_target_visible("review"));
        h.click_at(x, y);
        assert!(h.observe().overlay_stack.is_empty());
        assert_eq!(h.observe().focused_id, "message");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        h.dispatch_key_tokens("i");
        h.simulate_input(&"é".repeat(LIMIT + 1));
        assert_eq!(h.target_label("review"), "Fix message");
        h.double_click_at(x, y);
        assert!(h.observe().overlay_stack.is_empty());
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        h.dispatch_key_tokens("x escape");
        assert_eq!(h.target_label("review"), "Review notice");
        assert_eq!(button, h.assert_target_visible("review"));
        h.click_at(x, y);
        h.assert_overlay_visible();
        h.assert_target_visible("publish");
        h.click_target("cancel");
        h.read_app(|n| assert_eq!(n.publications, 0));
    }
}

#[test]
fn review_keeps_the_exact_message_and_only_publishes_on_explicit_confirmation() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_key_tokens("shift-a");
    h.simulate_input("   ");
    h.click_target("review");
    h.repeat_key("enter");
    assert_eq!(h.observe().focused_id, "cancel");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "review");
    assert_eq!(h.observe().app["publications"], 0);
    h.dispatch_key_tokens("enter l enter");
    h.repeat_key("enter");
    h.read_app(|n| {
        assert_eq!(n.publications, 1);
        assert_eq!(n.displayed, Some(INITIAL.replacen("8.", "8.   ", 1)));
        assert!(n.saved.is_none());
    });
    h.dispatch_key_tokens("g i p escape escape , s");
    assert_eq!(h.observe().app["on_display"], false);
    h.read_app(|n| assert_eq!(n.saved.as_ref(), Some(&n.draft)));
}

#[test]
fn a_long_proof_scrolls_inside_the_decision_at_short_heights() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 320., 360.);
    h.dispatch_key_tokens("e shift-g shift-a");
    for _ in 0..16 {
        h.dispatch_key_tokens("enter");
    }
    h.simulate_input("tail");
    h.click_target("review");
    for width in [320., 640., 400.] {
        h.resize(width, 360.);
        h.assert_overlay_visible();
        let cancel = h.assert_target_visible("cancel");
        let publish = h.assert_target_visible("publish");
        assert_eq!(h.observe().focused_id, "cancel");
        h.dispatch_key_tokens("end");
        let o = h.observe();
        let scroll = &o.content_scroll["proof"];
        assert!(
            scroll.max_offset_px > 0.,
            "width={width}, cancel={cancel:?}, {scroll:?}, {:?}",
            o.regions
        );
        assert!((scroll.offset_px - scroll.max_offset_px).abs() < 1.);
        let proof = &o.regions["notice"];
        assert!((proof.bounds.bottom() - proof.clip.unwrap().bottom()).abs() < 2.);
        assert_eq!(publish, h.assert_target_visible("publish"));
        h.dispatch_key_tokens("home");
        assert_eq!(cancel, h.assert_target_visible("cancel"));
        h.assert_invariants("long review");
    }
    h.dispatch_key_tokens("l enter");
    h.read_app(|a| {
        assert_eq!(
            a.displayed,
            Some(format!("{INITIAL}{}tail", "\n".repeat(16)))
        )
    });
}

#[test]
fn change_the_boarding_deadline_and_check_the_review_and_the_display() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 320., 360.);
    let changed = INITIAL.replace("07:16", "07:15");
    h.dispatch_key_tokens("e shift-g $ h r 5 escape space space s a v e enter");
    assert_eq!(h.observe().app["matches_0715_notice"], true);
    h.read_app(|a| assert_eq!(a.saved.as_ref(), Some(&changed)));
    h.dispatch_key_tokens("space space r e v i e w enter");
    assert_eq!(h.region_text("notice"), changed);
    h.dispatch_key_tokens("escape , r l enter");
    h.read_app(|a| assert_eq!(a.displayed.as_ref(), Some(&changed)));
    // A same-length typo with the right deadline must still fail the tour.
    h.dispatch_app_msg(Msg::Edit(changed.replace("Please", "5lease")));
    assert_eq!(h.observe().app["matches_0715_notice"], false);
}

#[test]
fn proof_of_a_changed_notice_opens_at_the_start() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 320., 360.);
    h.dispatch_key_tokens("e shift-g shift-a");
    for _ in 0..11 {
        h.dispatch_key_tokens("enter a");
    }
    h.click_target("review");
    h.dispatch_key_tokens("end");
    assert!(h.observe().content_scroll["proof"].offset_px > 0.);
    h.dispatch_key_tokens("escape g i escape g g j j $ h r 5 escape , r");
    assert_eq!(h.observe().content_scroll["proof"].offset_px, 0.);
    assert!(h.region_text("notice").contains("07:15"));
}

#[test]
fn reading_the_end_of_the_proof_survives_a_resize_at_publish() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 320., 360.);
    h.dispatch_key_tokens("e shift-g shift-a");
    for _ in 0..11 {
        h.dispatch_key_tokens("enter");
    }
    h.simulate_input("by 07:15");
    h.click_target("review");
    h.dispatch_key_tokens("end tab");
    assert_eq!(h.observe().focused_id, "publish");
    for w in [320., 599., 600., 320.] {
        h.resize(w, 360.);
        let o = h.observe();
        let p = &o.content_scroll["proof"];
        assert!(p.max_offset_px > 0.);
        assert!((p.offset_px - p.max_offset_px).abs() < 1., "{w} {p:?}");
        assert_eq!(o.focused_id, "publish");
    }
    h.dispatch_key_tokens("home");
    h.resize(600., 360.);
    assert_eq!(h.observe().content_scroll["proof"].offset_px, 0.);
}

#[test]
fn the_page_and_proof_distinguish_a_draft_from_the_displayed_notice() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 640., 520.);
    assert!(h.region_text("revision").contains("Lea Graf"));
    h.dispatch_key_tokens(", r");
    assert!(!h.read_app(|a| a.review_subtitle().contains("Already on display")));
    h.click_target("publish");
    assert!(h.region_text("subject").contains("On display"));
    assert!(h.read_app(|a| a.review_subtitle().contains("Already on display")));
    h.dispatch_key_tokens("i x");
    let subject = h.region_text("subject");
    assert!(
        subject.contains("Draft") && !subject.contains("On display"),
        "{subject}"
    );
}

#[test]
fn the_notice_names_one_train_and_one_change_at_every_width() {
    for (width, shown) in [
        (
            320.,
            "IC 108 · Basel\tDraft\n07:18 · Zürich HB · Platform displays\nPlatform 4 → 8\tConfirmed 06:52\nMessage\t95 / 160",
        ),
        (
            1440.,
            "IC 108 to Basel SBB\tDraft\n07:18 from Zürich HB   ·   Platform displays\nPlatform 4 → 8\tConfirmed 06:52\nPassenger message\t95 / 160\nRevision\n4 of 4\nSource\nDispatch\nEdited by\nLea Graf\nTemplate\nPlatform change",
        ),
    ] {
        let mut h = ShellTestHarness::with_viewport(Notice::default(), width, 900.);
        assert_eq!(h.read_app(|a| a.draft.chars().count()), 95);
        assert_eq!(h.screen_text(), shown);
    }
}

#[test]
fn review_and_publish_use_the_draft_on_screen() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_key_tokens(", s");
    h.click_target("message");
    h.commit_text("Now ");
    h.click_target("review");
    let draft = h.read_app(|a| a.draft.clone());
    assert_ne!(draft, INITIAL);
    assert_eq!(h.region_text("notice"), draft);
    h.dispatch_app_msg(Msg::Publish(INITIAL.into()));
    assert_eq!(h.observe().app["publications"], 0);
}

#[test]
fn saving_keeps_a_trailing_line_break() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Edit(format!("{INITIAL}\n")));
    h.dispatch_key_tokens(", s");
    assert_eq!(h.observe().app["saved"], true);
}

#[test]
fn a_saved_notice_on_display_says_so() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    for id in ["save", "review", "publish"] {
        h.click_target(id);
    }
    assert!(h.region_text("subject").contains("On display"));
}

#[test]
fn a_notice_is_saved_or_on_display_only_while_it_matches() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.click_target("save");
    assert!(h.region_text("subject").contains("Saved"));
    h.dispatch_app_msg(Msg::Edit("Board at once.".into()));
    assert!(h.region_text("subject").contains("Draft"));
    h.click_target("review");
    h.click_target("publish");
    h.dispatch_app_msg(Msg::Edit("Board by 07:15.".into()));
    h.click_target("review");
    let heading = h.overlay_heading();
    assert!(heading.contains("IC 108 to Basel"), "{heading}");
}

#[test]
fn a_message_of_spaces_cannot_be_reviewed() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Edit("   ".into()));
    h.click_target("review");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.region_text("guidance"), "Enter a message");
}

#[test]
fn an_umlaut_counts_as_one_character() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Edit("Zürich".into()));
    assert!(h.screen_text().contains("6 / 160"));
}

#[test]
fn closing_details_returns_to_the_message() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 320., 360.);
    h.click_target("details");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "message");
}

#[test]
fn a_problem_with_the_message_does_not_move_the_buttons() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    assert_eq!(h.region_text("guidance"), "");
    let review = h.assert_target_visible("review");
    h.dispatch_app_msg(Msg::Edit("   ".into()));
    assert_eq!(h.region_text("guidance"), "Enter a message");
    assert_eq!(h.assert_target_visible("review"), review);
}

#[test]
fn the_count_and_the_button_follow_the_text_while_typing() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_app_msg(Msg::Edit("Now".into()));
    h.click_target("message");
    h.simulate_input("adays");
    assert_eq!(h.observe().mode_badge, "INSERT");
    assert!(h.screen_text().contains("8 / 160"), "{}", h.screen_text());
    assert_ne!(h.target_label("review"), "Fix message");
    h.simulate_input(&"a".repeat(160));
    assert!(h.screen_text().contains("168 / 160"));
    assert_eq!(h.target_label("review"), "Fix message");
}

#[test]
fn every_dialog_names_the_train_and_what_publishing_does() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.click_target("details");
    assert_eq!(h.overlay_heading(), "Notice details\nIC 108 to Basel SBB");
    h.dispatch_key_tokens("escape , r");
    assert_eq!(
        h.overlay_heading(),
        "Review notice\nIC 108 to Basel SBB  ·  Zürich HB platform displays"
    );
    h.click_target("publish");
    h.dispatch_key_tokens(", r");
    assert_eq!(
        h.overlay_heading(),
        "Review notice\nAlready on display  ·  Publishing sends it again"
    );
}

#[test]
fn publishing_the_same_notice_again_counts_twice() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    for sent in 1..=2 {
        h.click_target("review");
        h.click_target("publish");
        assert_eq!(h.observe().app["publications"], sent);
    }
}

#[test]
fn a_line_break_typed_at_the_end_is_kept_and_published() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 400., 520.);
    h.dispatch_key_tokens("e shift-g o escape escape");
    assert_eq!(h.read_app(|a| a.draft.clone()), format!("{INITIAL}\n"));
    h.click_target("review");
    h.click_target("publish");
    let subject = h.region_text("subject");
    assert!(subject.contains("On display"), "{subject}");
}

#[test]
fn typing_resumes_at_the_caret_after_a_visit_to_a_button() {
    let mut h = ShellTestHarness::with_viewport(Notice::default(), 640., 520.);
    let before = h.read_app(|a| a.draft.clone());
    h.dispatch_key_tokens("enter a left escape escape tab g i b escape escape");
    let after = h.read_app(|a| a.draft.clone());
    assert_eq!(after.replacen("ba", "", 1), before);
    h.dispatch_key_tokens("ctrl-enter");
    assert_eq!(h.observe().overlay_stack, ["review"]);
    h.read_app(|a| assert!(a.saved.is_none()));
}
