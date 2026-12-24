use super::*;
use sable::testkit::ShellTestHarness;

fn shell() -> ShellTestHarness<Editor> {
    ShellTestHarness::with_viewport(Editor::default(), 400., 520.)
}

#[test]
fn obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Editor>();
    sable::testkit::verify_local_commands::<Editor>(320., 360.);
    sable::testkit::verify_local_commands::<Editor>(1440., 840.);
    sable::testkit::verify_zoomed::<Editor>();
}

#[test]
fn cancel_an_incomplete_delete_before_following_the_correction() {
    let mut h = shell();
    h.dispatch_key_tokens("e l d");
    assert_eq!(h.observe().mode_badge, "VIM·PENDING");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    h.dispatch_key_tokens("0 r");
    assert_eq!(h.observe().mode_badge, "VIM·PENDING");
    h.dispatch_key_tokens("1");
    assert!(h.region_text("preview").contains("07:08"));
    assert_eq!(h.read_app(|a| a.minutes.clone()), "90");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().app["preview"], "07:08");
    h.dispatch_key_tokens("j j l");
    assert_eq!(h.observe().focused_id, "cancel");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().app["saved"], "07:13");
}

#[test]
fn committed_minutes_are_whole_decimal_minutes_in_range() {
    for text in [
        "",
        " ",
        "+1",
        "-1",
        "61",
        "90",
        "0",
        "9.5",
        "1 0",
        "١",
        "５",
        "9876543210",
    ] {
        assert_eq!(valid_minutes(text), None, "{text}");
    }
    for m in 1..=60 {
        assert_eq!(valid_minutes(&m.to_string()), Some(m));
    }
    assert_eq!(time(1), "07:17");
    assert_eq!(time(18), "07:00");
    assert_eq!(time(60), "06:18");
}

#[test]
fn leaving_insert_by_clicking_review_validates_the_latest_value() {
    let mut h = shell();
    h.dispatch_key_tokens("e 0 r 1 escape");
    assert_eq!(h.observe().app["preview"], "07:08");
    let pasted = "8".repeat(320);
    h.write_clipboard_text(&pasted);
    h.dispatch_key_tokens("shift-a ctrl-v");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.click_target("review");
    let obs = h.observe();
    assert_eq!(obs.focused_id, "minutes");
    assert!(obs.overlay_stack.is_empty());
    assert_eq!(obs.app["saved"], "07:13");
    assert_eq!(obs.app["preview"], serde_json::Value::Null);
    assert_eq!(h.read_app(|app| app.minutes.clone()), format!("10{pasted}"));
    h.dispatch_key_tokens("0 shift-c");
    h.write_clipboard_text("1\r\n0");
    h.dispatch_key_tokens("ctrl-v");
    h.click_target("review");
    assert_eq!(h.read_app(|app| app.minutes.clone()), "1 0");
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_key_tokens("0 shift-c");
    h.commit_text("10");
    h.click_target("review");
    assert_eq!(h.observe().overlay_stack, ["save"]);
    h.click_target("confirm:cancel");
    assert_eq!(h.observe().app["saved"], "07:13");
    assert_eq!(h.observe().app["preview"], "07:08");
    h.click_target("cancel");
    h.click_target("edit");
    assert_eq!(h.observe().app["preview"], "07:13");
    h.assert_invariants("discarded draft");
}

#[test]
fn composition_survives_resize_and_replaces_each_preedit_once() {
    let mut h = shell();
    h.dispatch_key_tokens("e 0 r 1 escape j shift-a enter");
    let original = h.read_app(|app| app.note.clone());
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.compose_text("n", Some(1..1));
    h.resize(600., 450.);
    h.compose_text("に", None);
    h.compose_text("にほん", Some(0..3));
    h.commit_text("日本");
    h.commit_text(" 🚂");
    h.resize(400., 520.);
    h.dispatch_key_tokens("escape escape j enter");
    assert_eq!(h.observe().overlay_stack, ["save"]);
    let updated = format!("{original}\n日本 🚂");
    assert_eq!(h.read_app(|app| app.note.clone()), updated);
    assert_eq!(h.read_app(|app| app.saved.note.clone()), original);
    h.dispatch_key_tokens("escape enter enter");
    assert_eq!(h.read_app(|app| app.saved.note.clone()), updated);
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "minutes");
    assert_eq!(h.observe().app["preview"], "07:08");
    assert_eq!(h.read_app(|app| app.note.clone()), updated);
    h.assert_invariants("composed");
}

#[test]
fn multiline_paste_stays_literal_through_click_cancel_and_reopen() {
    let mut h = shell();
    h.dispatch_key_tokens("e 0 r 1 escape j shift-a");
    let paste = format!("\n{}\r\n<esc> · 終", "Über den Bahnhof. ".repeat(26));
    let original = h.read_app(|app| app.saved.note.clone());
    h.write_clipboard_text(&paste);
    h.dispatch_key_tokens("ctrl-v");
    h.resize(600., 450.);
    h.click_target("review");
    assert_eq!(h.observe().overlay_stack, ["save"]);
    let text = format!("{}{}", original, paste.replace("\r\n", "\n"));
    assert_eq!(h.read_app(|app| app.note.clone()), text);
    h.click_target("confirm:cancel");
    assert_eq!(h.read_app(|app| app.note.clone()), text);
    h.click_target("cancel");
    h.click_target("edit");
    assert_eq!(h.read_app(|app| app.note.clone()), original);
    assert_eq!(h.observe().focused_id, "minutes");
    h.assert_invariants("reopened");
}

#[test]
fn single_line_return_cannot_repeat_into_the_new_field_or_submit_it_twice() {
    let mut h = shell();
    h.dispatch_key_tokens("j j enter");
    h.repeat_key("enter");
    assert_eq!(h.observe().mode_kind, "VimEdit");
    h.dispatch_key_tokens("0 shift-c");
    h.write_clipboard_text(" 00010\r\n");
    h.dispatch_key_tokens("ctrl-v escape escape");
    assert_eq!(h.read_app(|app| app.minutes.clone()), "10");
    assert!(!h.observe().status_msg.contains("whole minutes"));
    h.dispatch_key_tokens("j shift-a enter");
    h.repeat_key("enter");
    h.dispatch_key_tokens("escape escape");
    assert_eq!(h.observe().app["lines"], 3);
    h.dispatch_key_tokens("j enter enter");
    assert_eq!(h.observe().app["saved"], "07:08");
    assert!(!h.observe().status_msg.contains("whole minutes"));
}

#[test]
fn a_long_message_scrolls_beneath_the_saved_time_and_edit_button() {
    let mut h = shell();
    h.dispatch_key_tokens("e 0 r 1 escape j shift-a");
    let text = (1..=21)
        .map(|i| format!("\nLine {i} Über. 🚂"))
        .collect::<String>();
    h.commit_text(&text);
    h.dispatch_key_tokens("escape escape j enter enter");
    let saved = h.observe();
    assert_eq!(saved.focused_id, "edit");
    assert_eq!(saved.app["saved"], "07:08");
    assert_eq!(saved.content_scroll["message"].offset_px, 0.);
    assert!(saved.content_scroll["message"].max_offset_px > 0.);
    for (w, height) in [(400., 520.), (600., 450.)] {
        h.resize(w, height);
        let before = h.assert_region_visible("result");
        h.dispatch_key_tokens("shift-g");
        let scroll = h.observe().content_scroll["message"].clone();
        assert_eq!(scroll.offset_px, scroll.max_offset_px);
        let result = h.assert_region_visible("result");
        assert_eq!(result, before);
        let message = h.observe().regions["message"];
        assert!(!message.fully_visible);
        assert!(result.y > 0. && result.bottom() <= message.clip.unwrap().y);
        h.dispatch_key_tokens("g g");
    }
    h.click_target("edit");
    assert!(h.read_app(|app| app.note.ends_with(&text)));
    assert_eq!(h.observe().focused_id, "minutes");
    h.assert_invariants("reopen long message");
}

#[test]
fn wheel_reading_does_not_move_the_caret_and_clicks_follow_the_visible_line() {
    let mut h = shell();
    h.dispatch_key_tokens("j shift-a");
    h.commit_text("\n2\n3\n4\n5\n6\n7\n8");
    let r = h.assert_target_visible("note");
    let (x, y) = r.center();
    h.scroll_at(x, y, 0., 300.);
    h.commit_text("!");
    h.click_at(r.x + 8., r.y + 10.);
    h.commit_text("X");
    h.dispatch_key_tokens("escape escape");
    assert!(h.read_app(|app| app.note.ends_with("\nX5\n6\n7\n8!")));
    h.dispatch_key_tokens("shift-a");
    h.scroll_at(x, y, 0., 300.);
    h.click_at(r.x + 8., r.y + 10.);
    h.commit_text("Y");
    h.dispatch_key_tokens("escape escape");
    assert!(h.read_app(|app| app.note.starts_with("YIC 108")));
}

#[test]
fn blank_lines_are_omitted_only_from_the_summary_preview() {
    let mut h = shell();
    h.dispatch_key_tokens("e 0 r 1 escape j e 0 shift-c");
    let note = format!("{}  Platform 8\n\nBring water.", " \n".repeat(20));
    h.commit_text(&note);
    h.dispatch_key_tokens("escape escape j enter enter");
    h.read_app(|app| {
        let saved = &app.saved;
        assert_eq!(saved.note, note);
        assert_eq!(saved.preview().1, "  Platform 8\n\nBring water.");
    });
    h.dispatch_key_tokens("enter");
    assert_eq!(h.read_app(|app| app.note.clone()), note);
}

#[test]
fn an_invalid_value_shows_the_reminder_that_still_stands() {
    for (w, height) in [(640., 360.), (600., 450.), (400., 520.), (1440., 900.)] {
        let mut h = ShellTestHarness::with_viewport(Editor::default(), w, height);
        assert_eq!(h.region_text("preview"), "Today at 07:13\tCurrent");
        assert_eq!(
            h.region_text("minutes-label"),
            "Minutes before departure\tUse 1–60"
        );
        let field = h.assert_target_visible("minutes");
        h.dispatch_key_tokens("] e");
        assert_eq!(h.observe().status_msg, "Use 1–60 whole minutes");
        h.dispatch_key_tokens("escape c c 1 0 enter");
        assert_eq!(h.region_text("preview"), "Today at 07:08\tPreview");
        assert_eq!(h.assert_target_visible("minutes"), field);
        assert!(!h.screen_text().contains("Esc"), "{}", h.screen_text());
    }
}

#[test]
fn typing_paste_and_composition_repeat_the_same_vim_change() {
    for mode in ["shift-c", "shift-r"] {
        for method in ["type", "paste", "commit", "compose"] {
            let mut h = shell();
            h.dispatch_key_tokens(&format!("e 0 {mode}"));
            match method {
                "type" => h.dispatch_key_tokens("1 0"),
                "paste" => {
                    h.write_clipboard_text("10");
                    h.dispatch_key_tokens("ctrl-v");
                }
                "commit" => h.commit_text("10"),
                _ => {
                    h.compose_text("1", None);
                    h.compose_text("12", None);
                    h.commit_text("10");
                }
            }
            h.dispatch_key_tokens("escape");
            assert!(
                h.region_text("preview").contains("07:08"),
                "{mode} {method}"
            );
            h.dispatch_key_tokens("0 . escape");
            assert_eq!(h.read_app(|a| a.minutes.clone()), "10", "{mode} {method}");
        }
    }
}

#[test]
fn repeat_keeps_one_composing_accent_in_the_saved_message() {
    let note = "Cafe\u{301}";
    for paste in [false, true] {
        let mut h = shell();
        h.dispatch_key_tokens("e 0 r 1 escape j e 0 shift-c");
        if paste {
            h.write_clipboard_text(note);
            h.dispatch_key_tokens("ctrl-v");
        } else {
            h.compose_text("Cafe", None);
            h.commit_text(note);
        }
        h.dispatch_key_tokens("escape 0 . escape j enter enter");
        assert_eq!(h.read_app(|a| a.saved.note.clone()), note, "paste={paste}");
        h.assert_invariants("saved after repeating the entire change");
    }
}

#[test]
fn finish_a_replace_composition_before_reading_the_draft() {
    for how in ["key", "click", "dialog"] {
        let mut h = shell();
        h.dispatch_key_tokens("e 0 shift-r");
        h.compose_text("1", None);
        h.compose_text("10", Some(2..2));
        assert!(h.region_text("preview").contains("07:08"), "{how}");
        assert_eq!(h.read_app(|a| a.minutes.clone()), "90");
        match how {
            "key" => h.dispatch_key_tokens("escape escape"),
            "click" => {
                h.click_target("review");
                assert_eq!(h.observe().overlay_stack, ["save"]);
                h.dispatch_key_tokens("escape");
            }
            _ => {
                h.update_shell(|s, cx| {
                    s.push_test_overlay(
                        OverlayId::new("notice"),
                        OverlaySpec::Confirm(ConfirmSpec::new(
                            "Schedule changed",
                            "Check the new platform.",
                            "OK",
                            Msg::Dismiss,
                            Msg::Dismiss,
                        )),
                        cx,
                    )
                });
                h.run_frame();
                h.dispatch_key_tokens("escape");
            }
        }
        assert_eq!(h.read_app(|a| a.minutes.clone()), "10", "{how}");
        assert_eq!(h.observe().app["saved"], "07:13");
    }
}

#[test]
fn the_leader_panel_cannot_cancel_a_corrected_draft() {
    let mut h = shell();
    h.dispatch_key_tokens("e 0 r 1 escape");
    let (x, y) = h.assert_target_visible("cancel").center();
    h.dispatch_key_tokens("space");
    h.double_click_at(x, y);
    assert_eq!(h.observe().app["view"], "editor");
    assert_eq!(h.observe().app["preview"], "07:08");
}

#[test]
fn correcting_minutes_keeps_the_entire_preview_and_both_buttons_in_place() {
    for (width, height) in [
        (320., 360.),
        (360., 360.),
        (400., 360.),
        (640., 360.),
        (320., 390.),
        (399., 410.),
        (400., 410.),
        (640., 414.),
        (400., 420.),
        (400., 490.),
    ] {
        let mut h = ShellTestHarness::with_viewport(Editor::default(), width, height);
        let preview = h.assert_region_visible("preview");
        let buttons = ["review", "cancel"].map(|id| h.assert_target_visible(id));
        h.dispatch_key_tokens("e 0 r 1");
        assert!(h.region_text("preview").contains("07:08"));
        assert_eq!(h.assert_region_visible("preview"), preview);
        assert_eq!(
            ["review", "cancel"].map(|id| h.assert_target_visible(id)),
            buttons
        );
        h.dispatch_key_tokens("0 shift-c");
        assert_eq!(h.assert_region_visible("preview"), preview);
        assert_eq!(
            ["review", "cancel"].map(|id| h.assert_target_visible(id)),
            buttons
        );
    }
}

#[test]
fn ten_minutes_takes_one_visit_to_the_field() {
    let mut h = ShellTestHarness::with_viewport(Editor::default(), 640., 520.);
    assert_eq!(h.observe().focused_id, "minutes");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.dispatch_key_tokens("ctrl-u 1 0");
    assert!(h.screen_text().contains("07:08"));
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().mode_badge, "NORMAL");
    assert_eq!(h.observe().focused_id, "minutes");
    h.read_app(|a| assert_eq!(a.minutes, "10"));
}

#[test]
fn stepping_the_minutes_moves_the_reminder() {
    let mut h = shell();
    for (keys, minutes, preview) in [
        ("c c 1 0 enter", "10", "07:08"),
        ("ctrl-a", "11", "07:07"),
        ("5 ctrl-x", "6", "07:12"),
        ("u", "11", "07:07"),
        ("ctrl-r", "6", "07:12"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.read_app(|a| a.minutes.clone()), minutes, "{keys}");
        assert_eq!(h.observe().app["preview"], preview, "{keys}");
    }
}

#[test]
fn the_review_key_opens_the_review_and_saves_nothing() {
    let mut h = shell();
    h.dispatch_key_tokens(", r");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.observe().focused_id, "minutes");
    h.dispatch_key_tokens("escape c c 1 0 enter , r");
    assert_eq!(h.observe().overlay_stack, ["save"]);
    assert_eq!(h.observe().app["saved"], "07:13");
}

#[test]
fn zooming_in_the_middle_of_a_message_keeps_the_caret_and_the_draft() {
    for (width, height) in [(400., 520.), (640., 360.), (1440., 900.)] {
        let mut h = ShellTestHarness::with_viewport(Editor::default(), width, height);
        h.dispatch_key_tokens("j shift-a");
        let lines: String = (1..=12)
            .map(|i| format!("\nLine {i} by the north stairs of the station"))
            .collect();
        h.commit_text(&lines);
        h.dispatch_key_tokens("up up up left left");
        assert!(h.caret_in_view());
        for (keys, zoom) in [
            ("ctrl-+", 110),
            ("ctrl-=", 120),
            ("ctrl--", 110),
            ("ctrl-+", 120),
        ] {
            h.dispatch_key_tokens(keys);
            let seen = h.observe();
            assert_eq!(seen.zoom_percent, zoom);
            assert_eq!(seen.mode_badge, "INSERT");
            assert_eq!(seen.status_msg, format!("Zoom {zoom}%"));
            assert!(h.caret_in_view(), "{width}x{height} at {zoom}%");
        }
        h.commit_text("!");
        h.dispatch_key_tokens("ctrl-0");
        assert_eq!(h.observe().zoom_percent, 100);
        assert!(h.caret_in_view());
        h.commit_text("?");
        h.dispatch_key_tokens("escape escape");
        let note = h.read_app(|app| app.note.clone());
        assert!(note.contains("!?"), "{note}");
        assert!(note.replace("!?", "").ends_with(&lines), "{note}");
        h.assert_invariants("zoomed while typing");
    }
}
