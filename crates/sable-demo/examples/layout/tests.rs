use super::*;
use sable::testkit::ShellTestHarness;

#[test]
fn trip_obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Trip>();
    sable::testkit::verify_local_commands::<Trip>(320., 360.);
    sable::testkit::verify_local_commands::<Trip>(1440., 840.);
    sable::testkit::verify_zoomed::<Trip>();
}

#[test]
fn both_arrangements_keep_the_train_directions_and_estimate_in_the_clip() {
    let mut h = ShellTestHarness::with_viewport(Trip::default(), 1440., 900.);
    for (w, height) in [
        (400., 520.),
        (600., 450.),
        (360., 400.),
        (400., 492.),
        (680., 450.),
        (1440., 900.),
    ] {
        h.resize(w, height);
        let footer = h.assert_target_visible("reminder");
        for key in ["", ", s", "enter", ", s", "enter"] {
            if !key.is_empty() {
                h.dispatch_key_tokens(key);
            }
            let obs = h.observe();
            assert_eq!(obs.focused_id, "lift");
            h.assert_invariants("route");
            for part in ["times", "estimate", "route"] {
                h.assert_region_visible(part);
            }
            h.assert_target_visible("lift");
            assert_eq!(h.assert_target_visible("reminder"), footer);
            let clip = obs.regions["route"].clip.unwrap();
            assert!(footer.y >= clip.bottom());
        }
    }
}

#[test]
fn route_and_reminder_can_be_changed_independently_by_click_and_by_key() {
    let mut h = ShellTestHarness::with_viewport(Trip::default(), 400., 520.);
    h.click_target("stack");
    h.click_target("lift");
    let state = h.observe();
    assert_eq!(state.app["stacked"], true);
    assert_eq!(state.app["minutes"], 4);
    h.dispatch_key_tokens("j enter");
    h.repeat_key("enter");
    assert_eq!(h.observe().overlay_stack, ["reminder"]);
    assert!(!h.observe().regions.contains_key("route"));
    h.resize(600., 450.);
    h.click_target("confirm:cancel");
    assert_eq!(h.observe().focused_id, "reminder");
    assert_eq!(h.observe().app, state.app);
    h.click_target("reminder");
    h.click_target("confirm:accept");
    assert_eq!(h.observe().app["reminder"], true);
    h.dispatch_key_tokens(", r enter escape");
    assert!(h.observe().status_msg.starts_with("Enter press"));
    assert_eq!(h.observe().app["minutes"], 8);
    assert_eq!(h.observe().app["reminder"], true);
    h.dispatch_key_tokens("enter enter");
    assert_eq!(h.observe().app["reminder"], false);
    h.assert_invariants("removed");
}

#[test]
fn a_double_click_dismissing_the_dialog_cannot_select_text_or_change_the_route() {
    for (w, height) in [(360., 492.), (400., 520.), (600., 450.)] {
        let mut h = ShellTestHarness::with_viewport(Trip::default(), w, height);
        h.dispatch_key_tokens(", s j enter");
        let (x, y) = h.assert_target_visible("confirm:cancel").center();
        h.double_click_at(x, y);
        let obs = h.observe();
        assert_eq!(obs.mode_kind, "UiNormal");
        assert_eq!(obs.focused_id, "reminder");
        assert_eq!(obs.app["minutes"], 8);
        assert_eq!(obs.app["reminder"], false);
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().overlay_stack, ["reminder"]);
    }
}

#[test]
fn an_exceptionally_short_view_keeps_the_lift_and_estimate_above_the_fold() {
    let mut h = ShellTestHarness::with_viewport(Trip::default(), 400., 520.);
    h.dispatch_key_tokens(", s");
    h.resize(400., 325.);
    h.assert_region_visible("directions");
    assert_eq!(h.observe().focused_id, "lift");
    h.dispatch_key_tokens("j enter");
    assert_eq!(h.observe().overlay_stack, ["reminder"]);
}

#[test]
#[should_panic(expected = "missing control \"lift\"")]
fn a_modal_hides_controls_even_when_the_base_still_has_bounds() {
    let mut h = ShellTestHarness::with_viewport(Trip::default(), 760., 760.);
    h.assert_target_visible("lift");
    h.dispatch_key_tokens("j enter");
    assert_eq!(h.observe().overlay_stack, ["reminder"]);
    h.assert_target_visible("confirm:accept");
    h.assert_target_visible("lift");
}

#[test]
#[should_panic(expected = "missing control \"feedback:route\"")]
fn a_passive_region_is_not_a_control() {
    let mut h = ShellTestHarness::with_viewport(Trip::default(), 760., 760.);
    h.assert_region_visible("route");
    h.assert_target_visible("feedback:route");
}

#[test]
fn a_single_pane_has_no_inspector_to_resize() {
    let mut h = ShellTestHarness::with_viewport(Trip::default(), 400., 360.);
    assert!(!h.observe().aside_visible);
    assert!(!h.observe().bottom_split_visible);
    h.dispatch_key_tokens("space w r");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().status_msg, "No open panes to resize");
    h.assert_invariants("single pane");
}
