use super::*;
use sable::testkit::ShellTestHarness;

#[test]
fn laws() {
    sable::testkit::verify_app_laws::<Shift>();
    sable::testkit::verify_local_commands::<Shift>(320., 360.);
    sable::testkit::verify_local_commands::<Shift>(1440., 840.);
    sable::testkit::verify_zoomed::<Shift>();
}

#[test]
fn an_unavailable_queue_cannot_run_a_window_command() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.dispatch_key_tokens("space space q u e u e enter");
    assert_eq!(h.observe().app["pending"], true);
    h.dispatch_key_tokens("space space q u e u e enter");
    assert_eq!(h.observe().overlay_stack, ["palette"]);
    h.dispatch_key_tokens("ctrl-u s h o w enter");
    assert_eq!(h.observe().app["arrived"], true);
}

fn assert_live(h: &mut ShellTestHarness<Shift>) {
    let scroll = &h.observe().content_scroll[LOG];
    assert!(scroll.max_offset_px > 0.);
    assert_eq!(scroll.offset_px, scroll.max_offset_px);
    assert!(!h.has_target("latest"));
    assert!(h.region_text("position").contains("Live"));
}

#[test]
fn approaching_a_passage_from_above_keeps_the_requested_entry_in_view() {
    for (width, height) in [(320., 360.), (400., 520.), (640., 360.), (900., 630.)] {
        let mut h = ShellTestHarness::with_viewport(Shift::default(), width, height);
        h.dispatch_key_tokens("g g , d , u");
        let before = h.assert_region_visible("shift:06:50");
        h.dispatch_key_tokens(", u");
        let after = h.assert_region_visible("shift:06:50");
        assert!(
            (after.y - before.y).abs() < 1.,
            "{width}×{height} {before:?} {after:?}"
        );
        h.assert_invariants("read from above");
    }
}

#[test]
fn arrival_preserves_the_passage_editor_and_buttons() {
    for (w, h) in [(320., 360.), (400., 520.), (640., 360.), (1440., 900.)] {
        let mut h = ShellTestHarness::with_viewport(Shift::default(), w, h);
        assert_live(&mut h);
        let post = h.assert_target_visible("post");
        h.dispatch_key_tokens(", d , u i");
        h.simulate_input("Meet at  C");
        h.dispatch_key_tokens("left left");
        let before = h.assert_region_visible("shift:06:50");
        let offset = h.observe().content_scroll[LOG].offset_px;
        assert_eq!(h.target_label("latest"), "Go live ↓");
        h.dispatch_app_msg(Msg::Deliver(1));
        assert_eq!(h.target_label("latest"), "3 new messages ↓");
        assert_eq!(before, h.assert_region_visible("shift:06:50"));
        assert!(h.observe().content_scroll[LOG].offset_px > offset);
        assert_eq!(post, h.assert_target_visible("post"));
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.click_target("latest");
        assert_live(&mut h);
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.simulate_input("sector");
        h.click_target("post");
        h.read_app(|a| {
            assert_eq!(a.posts, 1);
            assert_eq!(a.entries.last().unwrap().text, "Meet at sector C");
            assert!(a.draft.is_empty());
        });
        h.assert_region_visible("shift:post-1");
        h.assert_invariants("posted");
    }
}

#[test]
fn arrivals_follow_at_the_end_and_manual_delivery_ignores_a_late_wakeup() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.dispatch_key_tokens(", u , u");
    assert_live(&mut h);
    h.assert_region_visible("shift:07:05");
    h.dispatch_key_tokens(", u , u");
    h.dispatch_app_msg(Msg::Deliver(1));
    assert_eq!(h.observe().app["entries"], 18);
    h.dispatch_app_msg(Msg::Deliver(2));
    h.dispatch_app_msg(Msg::Deliver(2));
    assert_eq!(h.observe().app["entries"], 21);
    assert_live(&mut h);
}

#[test]
fn a_selection_in_the_passage_still_copies_its_original_words() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", d , u ctrl-t");
    let before = h.assert_region_visible("shift:06:50");
    h.click_at(before.x + 2., before.y + 32.);
    h.dispatch_key_tokens("v e e");
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.dispatch_app_msg(Msg::Deliver(1));
    assert_eq!(h.observe().mode_kind, "TextSelection");
    assert_eq!(before, h.assert_region_visible("shift:06:50"));
    // Hide and show the caption above the log. It is a different text block.
    for height in [419., 420.] {
        h.resize(320., height);
        assert_eq!(h.observe().mode_kind, "TextSelection");
    }
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("The west"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("escape , l");
    assert_live(&mut h);
}
#[test]
fn manual_scroll_and_resize_keep_the_top_entry_and_rejoin_on_g() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 520.);
    h.dispatch_key_tokens(", d");
    let before = h.assert_region_visible("shift:06:50");
    h.scroll_at(before.x + 16., before.y + 24., 0., -8.);
    let before = h.observe().regions["shift:06:50"].bounds;
    h.dispatch_key_tokens(", u , u");
    let after = h.observe().regions["shift:06:50"].bounds;
    assert_eq!(before.y, after.y);
    h.resize(400., 520.);
    assert_eq!(before.y, h.observe().regions["shift:06:50"].bounds.y);
    assert_eq!(h.target_label("latest"), "3 new messages ↓");
    h.dispatch_key_tokens("shift-g");
    assert_live(&mut h);
}
#[test]
fn invalid_and_held_posts_cannot_duplicate_a_draft() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.click_target("post");
    assert_eq!(h.observe().focused_id, "reply");
    assert_eq!(h.observe().app["posts"], 0);
    h.dispatch_key_tokens("i");
    h.simulate_input("Meets Zürich · 07:05");
    let post = h.assert_target_visible("post");
    h.double_click_at(post.center().0, post.center().1);
    assert_eq!(h.observe().status_msg, "Posted");
    h.repeat_key("enter");
    h.read_app(|a| {
        assert_eq!(a.posts, 1);
        assert_eq!(a.entries.last().unwrap().text, "Meets Zürich · 07:05");
        assert!(a.draft.is_empty());
    });
}

#[test]
fn a_press_on_show_now_cannot_reset_arrivals_delivered_before_release() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.dispatch_key_tokens(", d , u");
    let (x, y) = h.assert_target_visible("arrivals").center();
    assert_eq!(h.target_label("arrivals"), "Show now");
    h.press_at(x, y);
    h.dispatch_app_msg(Msg::Deliver(1));
    assert_eq!(h.target_label("arrivals"), "Reset replies");
    h.release_at(x, y);
    assert_eq!(h.observe().app["entries"], 21);
    assert_eq!(h.observe().app["arrived"], true);
    h.click_at(x, y);
    assert_eq!(h.observe().app["entries"], 18);
    assert_eq!(h.observe().status_msg, "Replies reset");
}

#[test]
fn a_deliberate_jump_keeps_the_passage_even_in_a_tall_window() {
    for (w, h) in [(900., 969.), (900., 970.), (1920., 1080.), (2560., 1440.)] {
        let mut h = ShellTestHarness::with_viewport(Shift::default(), w, h);
        assert_live(&mut h);
        h.dispatch_key_tokens(", d , u i");
        h.simulate_input("Still here");
        let before = h.assert_region_visible("shift:06:50");
        h.dispatch_app_msg(Msg::Deliver(1));
        assert_eq!(h.assert_region_visible("shift:06:50"), before);
        assert_eq!(h.target_label("latest"), "3 new messages ↓");
        assert_eq!(h.observe().mode_badge, "INSERT");
    }
}

#[test]
fn an_old_show_now_hint_cannot_reset_a_delivered_batch() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", d , u f");
    let old = h.hint_keys_for("arrivals").unwrap();
    let (first, last) = old.split_once(' ').unwrap();
    h.dispatch_key_tokens(first);
    h.dispatch_app_msg(Msg::Deliver(1));
    h.dispatch_key_tokens(last);
    assert_eq!(h.observe().app["entries"], 21);
    assert_eq!(h.observe().mode_kind, "Hint");
    h.dispatch_key_tokens("backspace");
    let fresh = h.hint_keys_for("arrivals").unwrap();
    assert_ne!(old, fresh);
    h.dispatch_key_tokens(&fresh);
    assert_eq!(h.observe().app["entries"], 18);
}

#[test]
fn an_open_key_guide_retires_show_now_without_replacing_it_with_reset() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", u ,");
    assert_eq!(h.observe().local_commands.unwrap()[&'u'], "Show now");
    h.dispatch_app_msg(Msg::Deliver(1));
    assert!(!h.observe().local_commands.unwrap().contains_key(&'u'));
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().app["entries"], 21);
    h.dispatch_key_tokens(",");
    assert_eq!(h.observe().local_commands.unwrap()[&'u'], "Reset replies");
}

#[test]
fn an_empty_post_explains_recovery_until_typing_begins() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.click_target("post");
    assert_eq!(h.observe().status_msg, "Write a reply first");
    h.dispatch_key_tokens("i h");
    assert!(h.observe().status_msg.starts_with("Enter done"));
    h.click_target("post");
    h.read_app(|app| assert_eq!(app.posts, 1));
}

#[test]
fn delivering_early_preserves_insert_just_like_a_timed_reply() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.click_target("earlier");
    h.click_target("arrivals");
    h.dispatch_key_tokens("i shift-m e e t space a t space shift-c left");
    h.click_target("arrivals");
    assert_eq!(h.observe().app["entries"], 21);
    h.click_target("latest");
    assert_eq!(h.observe().focused_id, "reply");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.dispatch_key_tokens("s e c t o r space");
    h.click_target("post");
    assert_eq!(h.observe().app["last"], "Meet at sector C");
    assert_eq!(h.observe().app["posts"], 1);
}

#[test]
fn moving_from_a_passage_to_a_field_accepts_the_first_character() {
    for copy in [false, true] {
        let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
        h.dispatch_key_tokens(", d ctrl-t");
        let passage = h.assert_region_visible("shift:06:50");
        h.click_at(passage.x + 2., passage.y + 32.);
        h.dispatch_key_tokens("v e e");
        assert_eq!(h.observe().mode_kind, "TextSelection");
        if copy {
            h.dispatch_key_tokens("y");
            assert_eq!(h.clipboard_text().as_deref(), Some("The west"));
        }
        h.click_target("reply");
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.dispatch_key_tokens("shift-m e e t space a t space shift-c escape escape ctrl-t");
        h.click_target("post");
        assert_eq!(h.observe().mode_kind, "UiNormal");
        assert_eq!(h.observe().app["posts"], 0);
        h.click_target("post");
        assert_eq!(h.observe().app["last"], "Meet at C");
        assert_eq!(h.observe().app["posts"], 1);
    }
}

#[test]
fn a_posted_reply_is_yours_and_the_last_arrival_is_noahs() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", u");
    h.dispatch_app_msg(Msg::Deliver(1));
    let latest = h.region_text("shift:07:05");
    assert!(latest.contains("Noah") && latest.contains("The platform is clear"));
    h.dispatch_key_tokens("i o k");
    h.click_target("post");
    let post = h.region_text("shift:post-1");
    assert!(post.contains("You") && post.contains("ok"), "{post}");
}

#[test]
fn a_click_that_only_leaves_text_says_the_action_did_not_run() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens("ctrl-t v l");
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.click_target("arrivals");
    assert_eq!(h.observe().app["pending"], false);
    assert!(h.observe().status_msg.contains("Click again"));
    h.click_target("arrivals");
    assert_eq!(h.observe().app["pending"], true);
}

#[test]
fn an_arrival_keeps_a_selection_in_the_composer_label() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 320., 360.);
    h.dispatch_key_tokens(", d , u ctrl-t v l l l l");
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.dispatch_app_msg(Msg::Deliver(1));
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().unwrap(), "Reply");
}

#[test]
fn arrivals_keep_their_speakers_times_and_count() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 1440., 900.);
    h.dispatch_key_tokens(", u");
    assert_eq!(h.region_text("position"), "Live  ·  3 due");
    h.dispatch_key_tokens(", u");
    assert_eq!(h.observe().status_msg, "3 replies arrived");
    let shown = h.screen_text();
    let (_, arrivals) = shown.split_once("show them which lift to use?\n").unwrap();
    assert_eq!(
        arrivals,
        "Noah\t07:03\nMaintenance expects the west lift to reopen at noon.\nLea\t07:04\nThe new signs are up outside the ticket hall.\nNoah\t07:05\nThe east lift is running. The platform is clear.\nLive\nReply"
    );
}

#[test]
fn a_reply_keeps_its_spaces_but_needs_a_word() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.click_target("reply");
    h.commit_text("   ");
    h.click_target("post");
    assert_eq!(h.observe().app["posts"], 0);
    h.click_target("reply");
    h.commit_text("mine ");
    h.click_target("post");
    let last = h.observe().app["last"].as_str().unwrap().to_owned();
    assert!(last.contains("mine") && last.trim() != last, "{last:?}");
}

#[test]
fn resetting_the_arrivals_keeps_your_own_reply() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.click_target("reply");
    h.commit_text("mine");
    h.click_target("post");
    h.dispatch_key_tokens("escape escape , u , u , u");
    assert_eq!(h.observe().app["arrived"], false);
    assert!(h.screen_text().contains("mine"));
}

#[test]
fn a_second_enter_after_show_now_leaves_the_replies_alone() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", u shift-f");
    let tag = h.hint_keys_for("arrivals").unwrap();
    h.dispatch_key_tokens(&tag);
    assert_eq!(h.observe().focused_id, "arrivals");
    h.dispatch_key_tokens("enter enter");
    assert_eq!(h.observe().app["arrived"], true);
}

#[test]
fn select_all_copies_the_page_of_a_live_log() {
    for (w, height) in [(320., 360.), (400., 520.), (640., 360.), (900., 630.)] {
        for keys in ["ctrl-t ctrl-a", "ctrl-t g g v shift-g"] {
            let mut h = ShellTestHarness::with_viewport(Shift::default(), w, height);
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().mode_badge, "SELECT", "{w} {keys}");
            let page = h.screen_text();
            h.dispatch_key_tokens("y");
            assert_eq!(h.clipboard_text(), Some(page), "{w} {keys}");
        }
    }
}

#[test]
fn posting_from_an_earlier_passage_goes_live() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", d i h i");
    assert!(h.region_text("position").contains("Paused"));
    h.click_target("post");
    assert!(h.region_text("position").contains("Live"));
}

#[test]
fn an_arrival_leaves_focus_on_an_earlier_button() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens(", u shift-f");
    let keys: Vec<String> = h
        .hint_keys_for("earlier")
        .unwrap()
        .chars()
        .map(Into::into)
        .collect();
    h.dispatch_key_tokens(&keys.join(" "));
    assert_eq!(h.observe().focused_id, "earlier");
    let batch = h.read_app(|a| a.batch);
    h.dispatch_app_msg(Msg::Deliver(batch));
    assert_eq!(h.observe().app["arrived"], true);
    assert_eq!(h.observe().focused_id, "earlier");
}

#[test]
fn each_post_is_its_own_entry() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    for key in ["a", "b"] {
        h.dispatch_key_tokens(&format!("i {key}"));
        h.click_target("post");
    }
    h.assert_invariants("two posts");
    assert!(h.region_text("shift:post-1").contains('a'));
    assert!(h.region_text("shift:post-2").contains('b'));
}

#[test]
fn reset_returns_to_the_reply_and_keeps_your_post_last() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens("i h i");
    h.click_target("post");
    h.click_target("arrivals");
    let batch = h.read_app(|a| a.batch);
    h.dispatch_app_msg(Msg::Deliver(batch));
    h.click_target("arrivals");
    assert_eq!(h.observe().focused_id, "reply");
    h.read_app(|a| assert_eq!(a.entries.last().unwrap().id, "post-1"));
}

#[test]
fn a_draft_and_each_round_of_replies_survive_the_whole_cycle() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens("i h e l l o escape escape");
    for _ in 0..2 {
        h.click_target("arrivals");
        h.click_target("arrivals");
        assert_eq!(h.observe().app["arrived"], true);
        assert_eq!(h.observe().app["entries"], 21);
        h.click_target("arrivals");
        assert_eq!(h.observe().app["arrived"], false);
        assert_eq!(h.observe().app["draft"], "hello");
    }
}

#[test]
fn opening_a_passage_by_hint_leaves_the_reply_ready_for_typing() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    h.dispatch_key_tokens("shift-f");
    let tag = h.hint_keys_for("earlier").unwrap();
    h.dispatch_key_tokens(&tag);
    h.dispatch_key_tokens("enter i h i escape escape");
    assert_eq!(h.observe().app["draft"], "hi");
}

#[test]
fn replies_change_only_the_entry_from_0648() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 900., 630.);
    let texts = |h: &mut ShellTestHarness<Shift>| -> Vec<(String, String)> {
        h.read_app(|a| {
            a.entries
                .iter()
                .map(|e| (e.id.clone(), e.text.clone()))
                .collect()
        })
    };
    let before = texts(&mut h);
    h.dispatch_key_tokens(", u , u");
    let after = texts(&mut h);
    let changed: Vec<_> = before
        .iter()
        .zip(&after)
        .filter(|(old, new)| old != new)
        .map(|(old, _)| old.0.as_str())
        .collect();
    assert_eq!(changed, ["06:48"]);
}

#[test]
fn a_second_enter_after_queue_does_not_show_the_replies() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 900., 630.);
    while h.observe().focused_id != "arrivals" {
        h.dispatch_key_tokens("shift-tab");
    }
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "reply");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().app["pending"], true);
    assert_eq!(h.observe().app["arrived"], false);
}

#[test]
fn the_caption_and_the_log_name_what_happened() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 900., 630.);
    for (keys, caption) in [
        (", u", "Jo is updating an earlier message."),
        (", u", "3 arrived. Jo also edited 06:48."),
    ] {
        h.dispatch_key_tokens(keys);
        let text = h.screen_text();
        assert!(text.contains(caption), "{text}");
    }
    h.dispatch_key_tokens("i T h a n k s escape escape , p");
    assert_eq!(h.region_text("shift:post-1"), "You\tSent\nThanks");
}

#[test]
fn a_passage_reached_on_the_bar_stays_while_a_reply_arrives() {
    let mut h = ShellTestHarness::with_viewport(Shift::default(), 400., 520.);
    let bar = h.target_bounds(&format!("scroll:{LOG}"));
    let x = bar.right() - 3.;
    h.press_at(x, bar.bottom() - 4.);
    h.drag_to(x, bar.center().1);
    h.release_at(x, bar.center().1);
    let regions = h.observe().regions;
    let (name, before) = regions
        .iter()
        .filter(|(name, r)| name.starts_with("shift:") && r.fully_visible)
        .min_by(|a, b| a.1.bounds.y.total_cmp(&b.1.bounds.y))
        .unwrap();
    for _ in 0..6 {
        h.dispatch_key_tokens(", u");
        h.advance_time(std::time::Duration::from_millis(400));
        assert_eq!(h.observe().regions[name].bounds.y, before.bounds.y);
    }
}

fn first_entry_in_view(h: &mut ShellTestHarness<Shift>) -> String {
    h.observe()
        .regions
        .into_iter()
        .filter(|(name, region)| {
            name.starts_with("shift:")
                && region.clip.is_some_and(|clip| {
                    region.bounds.bottom() > clip.y + 1. && region.bounds.y < clip.bottom()
                })
        })
        .min_by(|a, b| a.1.bounds.y.total_cmp(&b.1.bounds.y))
        .unwrap()
        .0
}

#[test]
fn zoom_keeps_the_entry_that_was_at_the_top() {
    for (width, height) in [(400., 520.), (640., 360.), (900., 630.)] {
        let mut h = ShellTestHarness::with_viewport(Shift::default(), width, height);
        h.dispatch_key_tokens(", d");
        let entry = h.assert_region_visible("shift:06:50");
        h.scroll_at(entry.x + 16., entry.y + 24., 0., -8.);
        let first = first_entry_in_view(&mut h);
        for key in [
            "ctrl-+", "ctrl-+", "ctrl-+", "ctrl--", "ctrl-0", "ctrl--", "ctrl--", "ctrl-0",
        ] {
            h.dispatch_key_tokens(key);
            assert_eq!(first_entry_in_view(&mut h), first, "{width}x{height} {key}");
        }
        h.dispatch_key_tokens("shift-g");
        for _ in 0..4 {
            h.dispatch_key_tokens("ctrl-+");
            assert_live(&mut h);
        }
    }
}
