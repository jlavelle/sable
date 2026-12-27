use super::*;
use sable::testkit::ShellTestHarness;

const SIZES: [(f32, f32); 4] = [(320., 360.), (400., 520.), (640., 360.), (1440., 900.)];

fn open(w: f32, h: f32) -> ShellTestHarness<Handbook> {
    ShellTestHarness::with_viewport(Handbook::default(), w, h)
}

fn line(number: usize) -> String {
    format!("{LINES}:row:{number}")
}

#[test]
fn laws() {
    sable::testkit::verify_app_laws::<Handbook>();
    sable::testkit::verify_local_commands::<Handbook>(320., 360.);
    sable::testkit::verify_local_commands::<Handbook>(1440., 840.);
    sable::testkit::verify_zoomed::<Handbook>();
}

#[test]
fn a_comment_goes_on_the_lines_in_the_range() {
    for (w, height) in SIZES {
        let mut h = open(w, height);
        h.dispatch_key_tokens("j v j j ,");
        h.dispatch_key_tokens("c");
        assert_eq!(h.observe().focused_id, "comment:4");
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.simulate_input("Who has the key?");
        h.assert_target_visible("save:4");
        h.dispatch_key_tokens("ctrl-enter");
        assert_eq!(h.observe().focused_id, line(4));
        let comments = &h.observe().app["comments"];
        assert_eq!(comments[0]["lines"], serde_json::json!([2, 3, 4]));
        assert_eq!(comments[0]["text"], "Who has the key?");
        assert_eq!(h.observe().selection_counts[LINES], 0);
        h.assert_invariants("a comment");
    }
}

#[test]
fn a_link_leads_far_away_and_a_command_leads_back() {
    let mut h = open(400., 520.);
    h.dispatch_key_tokens("enter");
    h.simulate_input("Since when?");
    h.dispatch_key_tokens("ctrl-enter 3 j w");
    assert_eq!(h.observe().focused_id, "text:4:see");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, line(43));
    h.assert_target_visible(&line(43));
    h.dispatch_key_tokens("shift-g");
    h.assert_target_visible(&line(480));
    h.dispatch_key_tokens(", g");
    assert_eq!(h.observe().focused_id, line(1));
    h.assert_target_visible(&line(1));
    h.assert_invariants("back at the comment");
}

#[test]
fn the_wrong_lines_can_be_put_right_before_the_comment() {
    let mut h = open(640., 360.);
    h.dispatch_key_tokens("v 6 j , escape k k");
    assert_eq!(h.observe().visual_range, ["1", "2", "3", "4", "5"]);
    h.dispatch_key_tokens(", c");
    h.simulate_input("wrong");
    h.dispatch_key_tokens("escape escape");
    h.click_target("cancel:5");
    assert_eq!(h.observe().app["comments"], serde_json::json!([]));
    assert_eq!(h.observe().focused_id, line(5));
    h.dispatch_key_tokens("ctrl-enter , c ctrl-enter");
    assert_eq!(h.observe().status_msg, "Write a comment first");
}
