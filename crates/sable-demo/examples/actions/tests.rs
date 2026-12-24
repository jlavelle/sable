use super::*;
use sable::testkit::ShellTestHarness;

fn shell(w: f32, h: f32) -> ShellTestHarness<Actions> {
    ShellTestHarness::with_viewport(
        Actions {
            manual: true,
            ..Actions::default()
        },
        w,
        h,
    )
}

#[test]
fn obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Actions>();
    sable::testkit::verify_local_commands::<Actions>(320., 360.);
    sable::testkit::verify_local_commands::<Actions>(1440., 840.);
    sable::testkit::verify_zoomed::<Actions>();
}

#[test]
fn a_cancelled_or_duplicate_reply_cannot_win_a_race() {
    let mut h = shell(600., 450.);
    h.dispatch_key_tokens("enter");
    h.repeat_key("enter");
    assert_eq!(h.observe().focused_id, "cancel");
    h.dispatch_app_msg(Msg::Retry);
    h.dispatch_app_msg(Msg::Discard);
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().app["requests"], 1);
    h.dispatch_key_tokens("enter enter");
    let pending = h.observe().app;
    assert_eq!(pending["requests"], 2);
    assert_eq!(pending["phase"], "saving");
    for old in [Msg::Reply(1, true), Msg::Reply(1, false)] {
        h.dispatch_app_msg(old);
        assert_eq!(h.observe().app, pending);
    }
    h.dispatch_app_msg(Msg::Reply(2, true));
    assert_eq!(h.observe().focused_id, "done");
    assert_eq!(h.read_app(|app| app.active), 10);
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|app| app.active), 5);
    h.dispatch_key_tokens("enter enter");
    h.dispatch_app_msg(Msg::Reply(2, true));
    assert_eq!(h.observe().app["requests"], 3);
    assert_eq!(h.observe().app["phase"], "saving");
    assert_eq!(h.read_app(|app| app.active), 5);
    h.dispatch_key_tokens(", f");
    h.dispatch_app_msg(Msg::Reply(3, true));
    assert_eq!(h.observe().app["phase"], "failed");
    assert_eq!(h.observe().app["draft"], "07:08");
    h.assert_invariants("duplicate replies");
}

#[test]
fn double_click_retry_is_one_request_and_the_result_is_visible() {
    for (w, height) in [(400., 520.), (600., 450.), (1440., 900.)] {
        let mut h = shell(w, height);
        let (x, y) = h.assert_target_visible("save").center();
        h.double_click_at(x, y);
        assert_eq!(h.observe().mode_kind, "UiNormal");
        let saving = h.observe();
        assert_eq!(saving.app["requests"], 1);
        assert_eq!(saving.app["phase"], "saving");
        assert_eq!(saving.app["active"], "07:13");
        h.dispatch_key_tokens("f");
        assert!(h.hint_keys_for("save").is_none());
        h.dispatch_key_tokens("escape , e");
        h.repeat_key("enter");
        assert_eq!(h.observe().app["phase"], "saved");
        h.assert_region_visible("times");
        h.assert_region_visible("result");
        h.assert_target_visible("undo");
        h.assert_target_visible("done");
        h.click_target("undo");
        assert_eq!(h.observe().app["active"], "07:13");
        h.click_target("restart");
        h.click_target("save");
        h.dispatch_key_tokens(", e");
        h.click_target("done");
        h.dispatch_key_tokens("u");
        assert_eq!(h.observe().app["phase"], "done");
        assert_eq!(h.observe().app["active"], "07:08");
        h.assert_invariants("acknowledged");
    }
}

#[test]
fn a_double_click_cannot_discard_a_draft_or_trigger_an_unrequested_save() {
    for (w, height) in [(400., 520.), (600., 450.), (1440., 900.)] {
        let mut h = shell(w, height);
        h.dispatch_key_tokens("enter");
        let twice = |h: &mut ShellTestHarness<Actions>, id: &str| {
            let (x, y) = h.assert_target_visible(id).center();
            h.double_click_at(x, y);
            assert_eq!(h.observe().mode_kind, "UiNormal");
        };
        twice(&mut h, "cancel");
        assert_eq!(h.observe().app["phase"], "cancelled");
        assert_eq!(h.observe().app["draft"], "07:08");
        h.click_target("discard");
        twice(&mut h, "restart");
        assert_eq!(h.observe().app["requests"], 1);
        assert_eq!(h.observe().app["phase"], "failed");
        h.dispatch_key_tokens("enter , e enter");
        twice(&mut h, "restart");
        assert_eq!(h.observe().app["draft"], "07:08");
        assert_eq!(h.observe().app["requests"], 2);
        h.assert_invariants("restart");
    }
}

#[test]
fn a_reply_between_presses_cannot_activate_a_new_action() {
    let mut h = shell(600., 450.);
    h.dispatch_key_tokens("enter , e");
    let (x, y) = h.assert_target_visible("done").center();
    h.dispatch_key_tokens("u enter enter");
    // The pending state has only static text where Done will appear.
    h.click_at(x, y);
    h.dispatch_app_msg(Msg::Reply(2, true));
    h.repeat_click_at(x, y);
    assert_eq!(h.observe().app["phase"], "saved");
    h.click_at(x, y);
    assert_eq!(h.observe().app["phase"], "done");
}

#[test]
fn pointer_retry_drops_a_prefix_so_enter_can_cancel() {
    for prefix in ["y", "g", "d", ",", "2"] {
        let mut h = shell(400., 520.);
        h.dispatch_key_tokens(prefix);
        h.click_target("save");
        assert_eq!(h.observe().focused_id, "cancel");
        h.dispatch_key_tokens("enter");
        h.dispatch_app_msg(Msg::Reply(1, true));
        assert_eq!(h.observe().app["active"], "07:13", "{prefix}");
        assert_eq!(h.observe().app["draft"], "07:08");
        h.assert_invariants("cancel via Enter after pointer retry");
    }
    let mut h = shell(400., 520.);
    h.dispatch_key_tokens(",");
    h.click_target("save");
    h.dispatch_key_tokens("f");
    assert_eq!(h.observe().mode_kind, "Hint");
    assert_eq!(h.observe().app["phase"], "saving");
}

#[test]
fn opaque_key_panels_never_forward_clicks_to_a_covered_action() {
    for (w, prefix) in [
        (400., ","),
        (640., "space"),
        (400., ":"),
        (400., ";"),
        (400., "z"),
    ] {
        for id in ["discard", "save"] {
            let mut h = shell(w, 360.);
            let button = h.assert_target_visible(id);
            // The bottom edge sits within even the one-row shortcut panel.
            let (x, y) = (button.center().0, button.bottom() - 2.);
            h.dispatch_key_tokens(prefix);
            h.double_click_at(x, y);
            assert_eq!(h.observe().mode_kind, "UiNormal", "{prefix} over {id}");
            assert_eq!(h.observe().app["phase"], "failed", "{prefix} over {id}");
            assert_eq!(h.observe().app["draft"], "07:08");
            h.click_target(id);
            assert_ne!(h.observe().app["phase"], "failed", "fresh click on {id}");
        }
    }
}

#[test]
fn redo_applies_the_undone_change_again() {
    let mut h = shell(600., 450.);
    h.dispatch_key_tokens("enter");
    h.dispatch_app_msg(Msg::Reply(1, true));
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().app["active"], "07:13");
    h.dispatch_key_tokens("ctrl-r");
    assert_eq!(h.observe().app["active"], "07:08");
    h.dispatch_key_tokens("u ctrl-r ctrl-r");
    assert_eq!(h.observe().app["active"], "07:08");
    assert_eq!(h.observe().status_msg, "Nothing to redo");
}

#[test]
fn the_save_key_tries_again_until_the_change_is_saved() {
    let mut h = shell(400., 520.);
    h.dispatch_key_tokens(", s , f , s , e");
    assert_eq!(h.observe().app["phase"], "saved");
    assert_eq!(h.observe().app["requests"], 2);
    h.dispatch_key_tokens(", s");
    assert_eq!(h.observe().status_msg, ", s is undefined");
}
