use super::*;
use sable::testkit::ShellTestHarness;

fn manual(width: f32, height: f32) -> ShellTestHarness<Settings> {
    ShellTestHarness::with_viewport(
        Settings {
            manual: true,
            ..Default::default()
        },
        width,
        height,
    )
}

#[test]
fn obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Settings>();
    sable::testkit::verify_local_commands::<Settings>(320., 360.);
    sable::testkit::verify_local_commands::<Settings>(1440., 840.);
    sable::testkit::verify_zoomed::<Settings>();
}

#[test]
fn starts_in_basel() {
    let mut h = manual(400., 520.);
    assert_eq!(h.observe().focused_id, "basel:minutes");
}

#[test]
fn live_message_alone_can_be_saved_from_insert() {
    for (width, height) in [(400., 520.), (640., 360.), (1440., 900.)] {
        let mut h = manual(width, height);
        h.click_target("basel:message");
        h.dispatch_key_tokens("end x");
        assert_eq!(h.observe().mode_badge, "INSERT");
        assert!(h.region_text("preview").contains("Preview"));
        h.click_target("basel:save");
        assert_eq!(h.observe().app["basel"]["phase"], "saving");
        h.dispatch_key_tokens(", e");
        assert_eq!(
            h.read_app(|a| a.record(Trip::Basel).saved.note.clone()),
            "Meet by the lift at platform 8.x"
        );
    }
}

#[test]
fn a_reply_between_keys_cannot_redirect_the_advertised_action() {
    for (prefix, repeat) in [(",", false), (",", true), ("space m", true)] {
        let mut h = manual(600., 450.);
        h.click_target("basel:alerts");
        h.dispatch_key_tokens(", s");
        h.click_target("trip:zurich");
        h.click_target("zurich:alerts");
        h.dispatch_key_tokens(", s");
        h.click_target("trip:basel");
        h.dispatch_key_tokens(prefix);
        let shown = h.observe().local_commands.unwrap();
        assert_eq!(shown[&'f'], "Fail save for Basel");
        h.dispatch_app_msg(Msg::Reply(Trip::Basel, 1, true));
        if repeat {
            let key = prefix.split_whitespace().last().unwrap();
            h.repeat_key(key);
            h.repeat_key(key);
        }
        let left = h.observe().local_commands.unwrap();
        assert!(!left.contains_key(&'f') && !left.contains_key(&'s'));
        assert!(left.iter().all(|(key, label)| shown[key] == *label));
        h.dispatch_key_tokens("f");
        assert!(h.observe().local_commands.is_none());
        assert!(h.observe().status_msg.contains("This save has finished"));
        assert_eq!(h.observe().app["zurich"]["phase"], "saving", "{prefix}");
        h.dispatch_key_tokens(", f");
        assert_eq!(h.observe().app["zurich"]["phase"], "failed", "{prefix}");
    }
}

#[test]
fn vertical_motion_stays_in_the_column_of_editors() {
    for (width, height) in [(400., 520.), (600., 450.), (640., 360.), (1440., 900.)] {
        let mut h = manual(width, height);
        h.dispatch_key_tokens("j");
        assert_eq!(h.observe().focused_id, "basel:message", "{width}x{height}");
        h.dispatch_key_tokens("k");
        assert_eq!(h.observe().focused_id, "basel:minutes", "{width}x{height}");
    }
}

#[test]
fn a_reappearing_retry_needs_a_new_gesture() {
    let mut h = manual(400., 520.);
    h.click_target("basel:alerts");
    for request in 1..=2 {
        let (x, y) = h.assert_target_visible("basel:save").center();
        h.click_at(x, y);
        h.dispatch_key_tokens(", f");
        h.repeat_click_at(x, y);
        assert_eq!(h.observe().app["requests"], request);
        assert_eq!(h.observe().app["basel"]["phase"], "failed");
    }
    h.click_target("basel:save");
    assert_eq!(h.observe().app["requests"], 3);
}

#[test]
fn held_undo_does_not_follow_a_new_save_or_trip() {
    let mut h = manual(600., 450.);
    for trip in ["basel", "zurich"] {
        h.click_target(&format!("trip:{trip}"));
        h.click_target(&format!("{trip}:alerts"));
        h.dispatch_key_tokens(", s u");
        h.dispatch_app_msg(Msg::Reply(
            if trip == "basel" {
                Trip::Basel
            } else {
                Trip::Zurich
            },
            if trip == "basel" { 1 } else { 2 },
            true,
        ));
        h.repeat_key("u");
        assert_eq!(h.observe().app[trip]["phase"], "saved");
    }
    h.dispatch_key_tokens("u");
    h.click_target("trip:basel");
    h.repeat_key("u");
    assert_eq!(h.observe().app["zurich"]["phase"], "undone");
    assert_eq!(h.observe().app["basel"]["phase"], "saved");
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().app["basel"]["phase"], "undone");
}

#[test]
fn saving_after_scrolling_opens_at_the_progress() {
    let mut h = manual(400., 520.);
    h.click_target("trip:zurich");
    h.click_target("zurich:message");
    h.dispatch_key_tokens("escape 0 shift-c");
    let message = "Meet under the clock.\n".repeat(60);
    h.commit_text(&message);
    h.dispatch_key_tokens("escape escape");
    h.resize(360., 410.);
    let y = h.assert_region_visible("route").bottom();
    h.scroll_at(280., y + 28., 0., -900.);
    assert!(h.observe().content_scroll["form"].offset_px > 0.);
    h.click_target("zurich:save");
    h.assert_region_visible("progress");
    assert_eq!(h.observe().content_scroll["form"].offset_px, 0.);
    h.assert_target_visible("zurich:cancel");
    h.dispatch_key_tokens(", e");
    assert_eq!(
        h.read_app(|a| a.record(Trip::Zurich).saved.note.clone()),
        message
    );
    h.assert_invariants("long message saved");
}

#[test]
fn a_hint_for_cancel_cannot_become_undo_or_retry() {
    for ok in [true, false] {
        for partial in [false, true] {
            let mut h = manual(400., 520.);
            h.click_target("basel:alerts");
            h.dispatch_key_tokens(", s f");
            let label = h.hint_keys_for("basel:cancel").unwrap();
            let (first, last) = label.split_once(' ').unwrap();
            if partial {
                h.dispatch_key_tokens(first);
            }
            h.dispatch_app_msg(Msg::Reply(Trip::Basel, 1, ok));
            h.dispatch_key_tokens(if partial { last } else { &label });
            let state = h.observe();
            assert_eq!(state.app["requests"], 1);
            assert_eq!(
                state.app["basel"]["phase"],
                if ok { "saved" } else { "failed" }
            );
            assert_eq!(state.mode_kind, "Hint");
            assert!(h.hint_keys_for("basel:cancel").is_none());
            h.dispatch_key_tokens("backspace");
            let fresh = h
                .hint_keys_for(if ok { "basel:undo" } else { "basel:save" })
                .unwrap();
            assert_ne!(fresh, label);
            h.dispatch_key_tokens(&fresh);
            assert_eq!(
                h.observe().app["basel"]["phase"],
                if ok { "undone" } else { "saving" }
            );
        }
    }
}

#[test]
fn discard_requires_two_deliberate_hint_keys_and_resize_keeps_cancel_safe() {
    for discard in [true, false] {
        let mut h = if discard {
            manual(400., 520.)
        } else {
            manual(600., 450.)
        };
        h.dispatch_key_tokens("e 0 shift-c 1 0 escape escape");
        h.click_target("basel:discard");
        h.dispatch_key_tokens("f");
        let yes = h.hint_keys_for("confirm:accept").unwrap();
        let no = h.hint_keys_for("confirm:cancel").unwrap();
        if discard {
            let (a, b) = yes.split_once(' ').unwrap();
            assert_eq!(a, b, "exercise a repeated-letter tag");
            h.dispatch_key_tokens(a);
            h.repeat_key(a);
            assert_eq!(h.observe().overlay_stack.len(), 1);
            assert_eq!(h.observe().app["basel"]["draft"]["at"], "07:08");
            h.dispatch_key_tokens(b);
            assert_eq!(h.observe().app["basel"]["phase"], "discarded");
        } else {
            h.resize(1024., 600.);
            assert_eq!(h.hint_keys_for("confirm:cancel").unwrap(), no);
            h.dispatch_key_tokens(&no);
            assert!(h.observe().overlay_stack.is_empty());
            assert_eq!(h.observe().app["basel"]["draft"]["at"], "07:08");
        }
    }
}

#[test]
fn a_reply_cannot_put_an_edit_under_the_second_press() {
    for target in [
        "basel:alerts",
        "basel:delivery:both",
        "basel:minutes",
        "basel:message",
    ] {
        let mut h = manual(400., 520.);
        h.click_target("basel:alerts");
        let (x, y) = h.assert_target_visible(target).center();
        h.dispatch_key_tokens(", s");
        h.click_at(x, y);
        h.dispatch_app_msg(Msg::Reply(Trip::Basel, 1, true));
        h.repeat_click_at(x, y);
        let state = h.observe();
        assert_eq!(state.mode_kind, "UiNormal", "{target}");
        assert_eq!(state.app["basel"]["phase"], "saved", "{target}");
        h.assert_invariants(target);
    }
}

#[test]
fn undo_survives_a_reverted_or_discarded_draft_and_only_reverts_one_save() {
    for revert in ["alerts", "discard", "save"] {
        let mut h = manual(400., 520.);
        h.dispatch_key_tokens("e 0 shift-c 9 escape escape , s , e");
        h.click_target("basel:alerts");
        h.dispatch_key_tokens("u");
        assert_eq!(h.observe().app["basel"]["phase"], "draft");
        assert_eq!(h.observe().app["basel"]["saved"]["at"], "07:09");
        match revert {
            "alerts" => h.click_target("basel:alerts"),
            "discard" => {
                h.click_target("basel:discard");
                h.click_target("confirm:accept");
            }
            _ => h.dispatch_key_tokens(", s , e"),
        }
        h.assert_target_visible("basel:undo");
        h.dispatch_key_tokens("u u");
        let after = &h.observe().app["basel"];
        assert_eq!(after["phase"], "undone");
        assert_eq!(
            after["saved"]["at"],
            if revert == "save" { "07:09" } else { "07:13" }
        );
        assert_eq!(after["saved"]["delivery"]["changes"], true);
        h.dispatch_key_tokens("ctrl-r ctrl-r");
        let again = &h.observe().app["basel"];
        assert_eq!(again["phase"], "saved");
        assert_eq!(again["saved"]["at"], "07:09");
        assert_eq!(again["saved"]["delivery"]["changes"], revert != "save");
    }
}

#[test]
fn copying_a_blank_message_never_substitutes_the_label() {
    for text in ["", "   ", "\n  \n"] {
        let mut h = manual(400., 520.);
        h.dispatch_key_tokens("j e 0 shift-c");
        if !text.is_empty() {
            h.commit_text(text);
        }
        h.dispatch_key_tokens("escape escape");
        assert_eq!(
            h.read_app(|a| a.record(Trip::Basel).draft.note.clone()),
            text
        );
        for keys in ["ctrl-c", "y y"] {
            h.write_clipboard_text("unchanged");
            h.dispatch_key_tokens(keys);
            let expected = if text.is_empty() { "unchanged" } else { text };
            assert_eq!(h.clipboard_text().as_deref(), Some(expected), "{keys}");
            if text.is_empty() {
                assert!(h.observe().status_msg.contains("empty"));
            }
        }
        h.assert_invariants("blank field");
        assert!(h.read_shell(|s, _| s.yank_audit_violations()).is_empty());
    }
}

#[test]
fn a_held_hint_ending_never_becomes_a_vim_edit() {
    for (w, height) in [(400., 520.), (1440., 900.)] {
        for id in ["basel:minutes", "basel:message"] {
            let mut h = manual(w, height);
            h.dispatch_key_tokens("f");
            let label = h.hint_keys_for(id).unwrap();
            h.dispatch_key_tokens(&label);
            let key = label.split_whitespace().last().unwrap();
            for _ in 0..3 {
                h.repeat_key(key);
            }
            assert_eq!(h.observe().mode_badge, "INSERT", "{id} {label}");
            h.dispatch_key_tokens("escape escape");
            assert_eq!(h.observe().app["basel"]["phase"], "active");
            // A fresh key in Vim belongs to Vim, including repeats.
            if id == "basel:message" {
                h.dispatch_key_tokens("e 0 x");
                h.repeat_key("x");
                h.dispatch_key_tokens("escape");
                assert!(h.read_app(|a| a.record(Trip::Basel).draft.note.starts_with("et by")));
            }
        }
    }
}

#[test]
fn toggling_requires_a_fresh_press() {
    let mut h = manual(400., 520.);
    h.click_target("basel:alerts");
    h.dispatch_key_tokens("x");
    h.repeat_key("x");
    assert_eq!(h.observe().app["basel"]["phase"], "active");
    h.dispatch_key_tokens("x");
    assert_eq!(h.observe().app["basel"]["phase"], "draft");
}

#[test]
fn a_second_press_on_fix_cannot_submit_the_correction() {
    let mut h = manual(400., 520.);
    h.dispatch_key_tokens("e 0 shift-c 9 9 escape escape");
    let (x, y) = h.assert_target_visible("basel:save").center();
    h.click_at(x, y);
    h.dispatch_key_tokens("x");
    h.repeat_click_at(x, y);
    assert_eq!(h.observe().app["requests"], 0);
    h.click_target("basel:save");
    assert_eq!(h.observe().app["requests"], 1);
}

#[test]
fn a_shrinking_editor_cannot_take_clicks_outside_its_focus_ring() {
    for width in [580., 600., 630., 640.] {
        let mut h = manual(width, 360.);
        let field = h.assert_target_visible("basel:minutes");
        h.click_at(field.right() + 5., field.center().1);
        assert_eq!(h.observe().mode_kind, "UiNormal", "{width}");
        h.click_at(field.right() - 5., field.center().1);
        assert_eq!(h.observe().mode_kind, "VimEdit", "{width}");
    }
}

#[test]
fn a_remote_yank_cannot_start_typing_into_the_focused_field() {
    let mut h = manual(400., 520.);
    h.dispatch_key_tokens("; y");
    let keys = h.hint_keys_for("basel:message").unwrap();
    h.dispatch_key_tokens(&keys);
    h.repeat_key(keys.split_whitespace().last().unwrap());
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "basel:minutes");
    assert_eq!(
        h.clipboard_text().unwrap(),
        Trip::Basel.initial().saved.note
    );
}

#[test]
fn pointer_navigation_stops_repeats_from_the_previous_editor_or_picker() {
    for picker in [false, true] {
        let mut h = manual(640., 360.);
        h.click_target("trip:zurich");
        let held = if picker {
            h.click_target("zurich:device");
            h.dispatch_key_tokens("s");
            h.click_target("picker:cancel");
            "s"
        } else {
            h.dispatch_key_tokens("e 0 x");
            "x"
        };
        h.click_target("zurich:message");
        h.repeat_key(held);
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.dispatch_key_tokens("escape escape");
        let text = h.read_app(|a| a.record(Trip::Zurich).draft.note.clone());
        assert_eq!(text, Trip::Zurich.initial().saved.note);
    }
}

#[test]
fn a_programmatic_switch_commits_the_unmounted_editor_to_its_owner() {
    let mut h = manual(400., 520.);
    h.dispatch_key_tokens("e 0 shift-c 1 0");
    h.dispatch_app_msg(Msg::Open(Trip::Zurich));
    assert_eq!(h.observe().focused_id, "zurich:minutes");
    assert_eq!(h.observe().app["basel"]["draft"]["at"], "07:08");
    h.advance_time(std::time::Duration::from_secs(1));
    h.dispatch_key_tokens("j shift-a");
    h.commit_text(" Café.");
    h.dispatch_app_msg(Msg::Open(Trip::Basel));
    assert_eq!(h.observe().app["basel"]["phase"], "draft");
    assert_eq!(h.observe().app["zurich"]["phase"], "draft");
    h.read_app(|a| {
        assert_eq!(
            a.record(Trip::Basel).draft.note,
            Trip::Basel.initial().draft.note
        );
        assert!(a.record(Trip::Zurich).draft.note.ends_with(" Café."));
    });
}

#[test]
fn retry_describes_only_the_draft_that_failed() {
    let mut h = manual(400., 520.);
    h.dispatch_key_tokens("e 0 shift-c 1 0 escape escape , s , f");
    assert_eq!(h.target_label("basel:save"), "Retry Basel  (,s)");
    h.dispatch_key_tokens("e 0 shift-c 0 1 0");
    assert_eq!(h.target_label("basel:save"), "Retry Basel");
    h.dispatch_key_tokens("0");
    assert_eq!(h.target_label("basel:save"), "Fix minutes");
    h.dispatch_key_tokens("escape 0 shift-c 2 0");
    assert!(h.region_text("preview").contains("06:58"));
    assert_eq!(h.target_label("basel:save"), "Save Basel");
    h.click_target("basel:save");
    h.dispatch_key_tokens(", f j shift-a x");
    assert_eq!(h.target_label("basel:save"), "Save Basel");
    h.dispatch_key_tokens("backspace");
    assert_eq!(h.target_label("basel:save"), "Retry Basel");
    h.dispatch_key_tokens("escape escape , s , e");
    assert_eq!(h.observe().app["basel"]["saved"]["at"], "06:58");
    assert_eq!(h.observe().app["basel"]["changed_note"], false);
}

#[test]
fn down_from_alerts_reaches_save_before_discard() {
    for (width, height) in [
        (340., 520.),
        (400., 520.),
        (579., 450.),
        (580., 435.),
        (600., 450.),
        (640., 360.),
        (640., 490.),
        (1440., 900.),
    ] {
        let mut h = manual(width, height);
        h.click_target("trip:zurich");
        h.dispatch_key_tokens("} e 0 r 2 escape");
        let path = if width < 580. { "j j j" } else { "l j" };
        h.dispatch_key_tokens(path);
        assert_eq!(h.observe().focused_id, "zurich:device");
        h.dispatch_key_tokens("enter t r a enter j x j");
        assert_eq!(h.observe().focused_id, "zurich:save", "{width}×{height}");
        h.assert_target_visible("zurich:save");
        h.dispatch_key_tokens("l enter");
        assert_eq!(h.observe().focused_id, "confirm:accept");
        h.dispatch_key_tokens("escape h enter , e");
        let state = h.observe();
        assert_eq!(state.app["requests"], 1);
        let saved = &state.app["zurich"]["saved"];
        assert_eq!(saved["at"], "17:17");
        assert_eq!(saved["delivery"]["phone"], "travel");
        assert_eq!(saved["delivery"]["changes"], true);
        assert_eq!(state.app["basel"]["saved"]["at"], "07:13");
    }
}

#[test]
fn the_preview_names_the_phone_and_keeps_alerts_together() {
    for (width, height) in [(340., 520.), (400., 560.), (580., 560.), (640., 360.)] {
        let mut h = manual(width, height);
        h.dispatch_key_tokens(if width < 580. {
            "j j l l enter j j"
        } else {
            "l l l enter j j"
        });
        assert_eq!(h.observe().focused_id, "basel:alerts");
        for state in ["on", "off"] {
            let preview = h.region_text("preview");
            assert!(preview.contains("Both (Personal)"));
            assert!(preview.contains(&format!("Platform alerts {state}")));
            h.assert_region_visible("preview");
            h.assert_target_visible("basel:save");
            h.dispatch_key_tokens("x");
        }
    }
}

#[test]
fn validation_keeps_the_preview_in_place_from_first_edit_through_revert() {
    for (width, height) in [(340., 560.), (400., 520.), (579., 450.), (900., 630.)] {
        let mut h = manual(width, height);
        let preview = h.assert_region_visible("preview");
        for keys in ["e", "0 shift-c", "7", "backspace", "5", "escape escape"] {
            h.dispatch_key_tokens(keys);
            assert_eq!(
                h.assert_region_visible("preview"),
                preview,
                "{width}×{height} after {keys}"
            );
        }
        assert!(h.region_text("preview").contains("Active"));
    }
}

#[test]
fn validation_keeps_the_preview_and_actions_in_place() {
    for (width, height) in [
        (900., 630.),
        (640., 360.),
        (580., 560.),
        (400., 520.),
        (340., 560.),
    ] {
        let mut h = manual(width, height);
        h.dispatch_app_msg(Msg::Change(Trip::Basel, Change::Select("both".into())));
        h.dispatch_key_tokens("e 0 shift-c 7");
        let bounds = |h: &mut ShellTestHarness<Settings>| {
            (
                h.assert_region_visible("preview"),
                h.assert_target_visible("basel:save"),
                h.assert_target_visible("basel:discard"),
                h.assert_target_visible("basel:minutes"),
            )
        };
        let start = bounds(&mut h);
        assert!(h.region_text("preview").contains("07:11"));
        for (keys, action) in [
            ("backspace", "Fix minutes"),
            ("0", "Fix minutes"),
            ("backspace 6 0", "Save Basel"),
            ("1", "Fix minutes"),
            ("backspace", "Save Basel"),
        ] {
            h.dispatch_key_tokens(keys);
            assert_eq!(h.target_label("basel:save"), action);
            let text = h.region_text("preview");
            assert!(text.contains("Both (Personal)"));
            assert!(text.contains("Platform alerts on"));
            assert!(!text.contains("07:11"));
            assert_eq!(text.contains("06:18"), action == "Save Basel");
            assert_eq!(bounds(&mut h), start, "{width}×{height} after {keys}");
        }
        let (preview, save, discard, _) = start;
        assert_eq!(save.y, discard.y);
        if width >= 580. {
            // The focus ring occupies one logical pixel outside a button.
            assert!((save.y - preview.y).abs() <= 1.);
        }
    }
}

#[test]
fn entering_a_partially_visible_field_reveals_it_once() {
    for via_hint in [false, true] {
        let mut h = manual(320., 390.);
        for round in 0..2 {
            if via_hint {
                h.dispatch_key_tokens("f");
                let keys = h.hint_keys_for("basel:message").unwrap();
                h.dispatch_key_tokens(&keys);
            } else {
                h.dispatch_key_tokens("tab");
            }
            let obs = h.observe();
            assert_eq!(obs.focused_id, "basel:message");
            assert_eq!(obs.mode_badge, "INSERT", "{via_hint} {round}");
            h.assert_target_visible("basel:message");
            h.dispatch_key_tokens("shift-tab");
            h.assert_target_visible("basel:minutes");
            h.dispatch_key_tokens("escape escape");
        }
    }
}

#[test]
fn a_focused_minutes_field_keeps_its_label_and_range_in_view() {
    for width in [320., 329., 330., 400., 580.] {
        let mut h = manual(width, 360.);
        let timing = h.assert_region_visible("lead-time");
        let field = h.assert_target_visible("basel:minutes");
        assert!(h.region_text("lead-time").contains("1–60"));
        for keys in ["tab shift-tab", "escape", "escape"] {
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().focused_id, "basel:minutes");
            assert_eq!(
                h.assert_region_visible("lead-time"),
                timing,
                "{width} {keys}"
            );
            assert_eq!(
                h.assert_target_visible("basel:minutes"),
                field,
                "{width} {keys}"
            );
        }
    }
}

#[test]
fn an_open_guide_explains_that_the_save_finished() {
    let mut h = manual(640., 480.);
    h.dispatch_key_tokens("e x i 7 escape escape , s ,");
    h.dispatch_app_msg(Msg::Reply(Trip::Basel, 1, true));
    h.dispatch_key_tokens("e");
    let status = h.observe().status_msg;
    assert!(status.contains("This save has finished"), "{status}");
}

#[test]
fn section_keys_visit_every_group_and_stop_at_the_last() {
    let mut h = manual(640., 360.);
    h.click_target("trip:basel");
    let mut seen = vec![h.observe().focused_id];
    for _ in 0..8 {
        h.dispatch_key_tokens("}");
        let id = h.observe().focused_id;
        h.assert_target_visible(&id);
        h.assert_invariants(&id);
        seen.push(id);
    }
    let last = seen.pop().unwrap();
    seen.dedup();
    assert_eq!(
        seen,
        [
            "trip:basel",
            "basel:minutes",
            "basel:message",
            "basel:delivery:desktop",
            "basel:alerts"
        ]
    );
    h.dispatch_key_tokens("{");
    assert_eq!(h.observe().focused_id, seen[seen.len() - 2]);
    assert_eq!(seen.last(), Some(&last));
}

#[test]
fn an_emptied_message_comes_back_with_its_line_breaks() {
    let mut h = manual(600., 450.);
    h.click_target("basel:message");
    h.dispatch_key_tokens("end enter shift-g a t e escape escape");
    let note = |h: &mut ShellTestHarness<Settings>| {
        h.read_app(|a| a.record(Trip::Basel).draft.note.clone())
    };
    let before = note(&mut h);
    assert!(before.contains('\n'));
    h.dispatch_key_tokens("d d");
    assert_eq!(note(&mut h), "");
    assert!(h.read_app(|a| a.record(Trip::Basel).dirty()));
    h.dispatch_key_tokens("u");
    assert_eq!(note(&mut h), before);
}

#[test]
fn moving_through_the_form_stops_on_controls_and_never_on_a_bar() {
    // The columns stand side by side in the wider window.
    for (width, across) in [(640., "l"), (320., "")] {
        let mut h = manual(width, 360.);
        let mut seen = Vec::new();
        for keys in ["", "j", "j", across, "k", "k", "j", "j", "j", "j", "j"] {
            h.dispatch_key_tokens(keys);
            let focused = h.observe().focused_id;
            assert!(!focused.starts_with("scroll"), "{focused}");
            h.assert_target_visible(&focused);
            seen.push(focused);
        }
        assert!(seen.contains(&"basel:alerts".into()), "{width}: {seen:?}");
    }
}

#[test]
fn save_has_the_shared_key_and_the_reply_has_its_own() {
    let mut h = manual(600., 450.);
    h.click_target("basel:alerts");
    h.dispatch_key_tokens(", w");
    assert_eq!(h.observe().status_msg, ", w is undefined");
    h.dispatch_key_tokens(", s ,");
    let shown = h.observe().local_commands.unwrap();
    assert_eq!(shown[&'e'], "Finish save for Basel");
    assert_eq!(shown[&'f'], "Fail save for Basel");
    h.dispatch_key_tokens("e");
    assert_eq!(h.observe().app["basel"]["phase"], "saved");
}

#[test]
fn both_pending_saves_are_named_and_a_reply_leaves_the_draft_alone() {
    let mut h = manual(900., 630.);
    h.dispatch_key_tokens("c c 1 0 enter , s");
    assert_eq!(h.region_text("progress"), "Saving…");
    h.click_target("trip:zurich");
    h.click_target("zurich:message");
    h.commit_text(" Draft");
    let focused = h.observe().focused_id;
    h.dispatch_key_tokens("escape");
    h.dispatch_app_msg(Msg::Reply(Trip::Basel, 1, true));
    assert_eq!(h.observe().focused_id, focused);
    assert_eq!(h.observe().app["basel"]["phase"], "saved");
    h.dispatch_key_tokens("escape , s");
    h.click_target("trip:basel");
    h.dispatch_key_tokens("} c c 1 2 enter , s");
    assert_eq!(
        h.region_text("progress"),
        "Saving…\nBoth saves are pending."
    );
}
