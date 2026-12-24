use SableElement as El;
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

#[derive(Clone)]
enum Msg {
    Run(usize, usize),
    Reverse,
    Warn,
    Refresh,
    Finish,
    MoveToLast,
}

#[derive(Default)]
struct Queue {
    count: usize,
    generation: usize,
    reversed: bool,
    warning: bool,
    finished: bool,
    calls: Vec<(usize, usize)>,
}

impl ModalApp for Queue {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "queue",
            slug: "queue",
            title: "Queue",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Run(index, generation) => self.calls.push((index, generation)),
            Msg::Reverse => self.reversed = !self.reversed,
            Msg::Warn => self.warning = true,
            Msg::MoveToLast => ctx.focus_control(format!("act_{}", self.count - 1)),
            Msg::Refresh => self.generation += 1,
            Msg::Finish => self.finished = true,
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let mut actions = (0..self.count)
            .map(|i| {
                BarCommand::new(
                    format!("act_{i}"),
                    if i == 2 && self.finished {
                        "Restart".into()
                    } else {
                        format!("Action {i}")
                    },
                    Msg::Run(i, self.generation),
                )
            })
            .collect::<Vec<_>>();
        if self.reversed {
            actions.reverse();
        }
        let mut items = Vec::new();
        if self.warning {
            items.push(El::text("New warning"));
        }
        items.push(ui.command_bar("more", actions));
        El::padded_fill(El::fill_stack(items))
    }
}

fn open(count: usize) -> ShellTestHarness<Queue> {
    let mut h = ShellTestHarness::with_viewport(
        Queue {
            count,
            ..Default::default()
        },
        320.,
        360.,
    );
    h.click_target("more");
    assert_eq!(h.observe().focused_id, "act_2");
    h
}

#[test]
fn reversing_an_open_menu_keeps_the_focused_action() {
    let mut h = open(14);
    h.dispatch_app_msg(Msg::Reverse);
    h.assert_invariants("unchanged viewport");
    assert_eq!(h.observe().focused_id, "act_2");
    h.assert_target_visible("act_2");
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.calls, [(2, 0)]));
}

#[test]
fn inserting_a_warning_before_the_bar_keeps_the_menu_clickable() {
    let mut h = open(5);
    let before = h.assert_overlay_visible();
    h.dispatch_app_msg(Msg::Warn);
    h.assert_invariants("new warning");
    let after = h.assert_overlay_visible();
    assert!(after.y > before.y);
    h.click_target("act_2");
    h.read_app(|a| assert_eq!(a.calls, [(2, 0)]));
}

#[test]
fn same_action_has_the_current_payload() {
    let mut h = open(5);
    h.dispatch_app_msg(Msg::Refresh);
    h.click_target("act_2");
    h.read_app(|a| assert_eq!(a.calls, [(2, 1)]));
}

#[test]
fn a_press_keeps_its_initial_job_but_the_next_click_gets_the_current_job() {
    for width in [800., 320.] {
        let mut h = ShellTestHarness::with_viewport(
            Queue {
                count: 5,
                ..Default::default()
            },
            width,
            360.,
        );
        if h.has_target("more") {
            h.click_target("more");
        }
        let (x, y) = h.assert_target_visible("act_2").center();
        h.press_at(x, y);
        h.dispatch_app_msg(Msg::Refresh);
        h.release_at(x, y);
        h.read_app(|a| assert_eq!(a.calls, [(2, 0)], "width {width}"));
        if h.has_target("more") {
            h.click_target("more");
        }
        h.click_target("act_2");
        h.read_app(|a| assert_eq!(a.calls, [(2, 0), (2, 1)]));
    }
}

#[test]
fn releasing_a_press_after_the_action_changes_never_runs_its_replacement() {
    for width in [800., 320.] {
        let mut h = ShellTestHarness::with_viewport(
            Queue {
                count: 5,
                ..Default::default()
            },
            width,
            360.,
        );
        if h.has_target("more") {
            h.click_target("more");
        }
        let (x, y) = h.assert_target_visible("act_2").center();
        h.press_at(x, y);
        h.dispatch_app_msg(Msg::Finish);
        assert_eq!(h.target_label("act_2"), "Restart");
        h.release_at(x, y);
        h.read_app(|a| assert!(a.calls.is_empty(), "width {width}: {:?}", a.calls));
        h.click_at(x, y);
        h.read_app(|a| assert_eq!(a.calls, [(2, 0)]));
    }
}

#[test]
fn focus_request_for_a_hidden_command_leads_to_that_command() {
    let mut h = open(14);
    h.dispatch_key_tokens("escape");
    h.click_target("act_0");
    h.dispatch_app_msg(Msg::MoveToLast);
    assert_eq!(h.observe().focused_id, "more");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "act_13");
    h.assert_target_visible("act_13");
}

#[test]
fn the_starting_command_survives_a_partial_then_full_resize_during_search() {
    for cancel_first in [true, false] {
        let mut h = open(8);
        h.dispatch_key_tokens("shift-tab / 2");
        assert_eq!(h.observe().focused_id, "act_2");
        h.resize(465., 360.);
        h.assert_target_visible("act_2");
        h.assert_target_visible("more");
        if cancel_first {
            h.dispatch_key_tokens("escape");
        }
        h.resize(1200., 360.);
        if !cancel_first {
            h.dispatch_key_tokens("escape");
        }
        assert_eq!(h.observe().focused_id, "act_7");
    }
}

#[test]
fn each_rapid_hint_in_a_chain_is_a_new_gesture() {
    let mut h = ShellTestHarness::with_viewport(
        Queue {
            count: 5,
            ..Default::default()
        },
        800.,
        360.,
    );
    let rapid = sable::core::hint_verb_entries()
        .into_iter()
        .find(|e| e.label.contains("rapid"))
        .unwrap();
    h.dispatch_key_tokens(&format!("; {}", rapid.key));
    assert_eq!(h.observe().mode_kind, "Hint");
    let keys = h.hint_keys_for("act_2").unwrap();
    let (first, last) = keys.split_once(' ').unwrap();
    h.dispatch_key_tokens(first);
    h.dispatch_app_msg(Msg::Refresh);
    h.dispatch_key_tokens(last);
    assert_eq!(h.observe().mode_kind, "Hint");
    h.read_app(|a| assert_eq!(a.calls, [(2, 0)]));
    let again = h.hint_keys_for("act_2").unwrap();
    h.dispatch_key_tokens(&again);
    h.read_app(|a| assert_eq!(a.calls, [(2, 0), (2, 1)]));
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn picking_a_valid_action_replaces_the_previous_command_error() {
    let mut h = ShellTestHarness::with_viewport(
        Queue {
            count: 5,
            ..Default::default()
        },
        320.,
        360.,
    );
    h.dispatch_key_tokens(", z");
    assert!(h.observe().status_msg.contains("undefined"));
    h.click_target("more");
    h.click_target("act_2");
    h.read_app(|a| assert_eq!(a.calls, [(2, 0)]));
    let text = h.observe().status_msg;
    assert!(!text.contains("undefined"), "{text}");
}
