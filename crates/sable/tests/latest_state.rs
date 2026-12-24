#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Job(usize, usize);
impl ModalItem for Job {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("Job {}", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Default)]
struct Desk {
    name: String,
    sent: Vec<String>,
    picked: Option<usize>,
    empty: bool,
    tall: Option<usize>,
    options: Vec<usize>,
}

#[derive(Clone)]
enum Msg {
    Name(String),
    Send(String),
    Form,
    Pick(Vec<usize>),
    Picked(usize),
    Inspect(usize),
    Offer(&'static str),
    Refund(&'static str, &'static str),
    Keyed(&'static str),
    Step(usize),
    Tall(usize),
    Options,
    Option(usize),
    Nested,
    Approve(usize),
    Empty,
    Leave,
    Close,
}

impl Desk {
    fn form(&self, ui: &mut UiFrame<Msg>) -> El {
        El::stack(vec![
            ui.vim_field("name", "Name", &self.name, false, Msg::Name),
            ui.action_button("send", "Send", None, Msg::Send(self.name.clone())),
        ])
    }

    fn long_form(&self, ui: &mut UiFrame<Msg>) -> El {
        let mut rows: Vec<_> = (0..20)
            .map(|n| {
                let on = self.options.contains(&n);
                ui.toggle(format!("o{n}"), format!("Option {n}"), on, Msg::Option(n))
            })
            .collect();
        rows.push(ui.action_button("save", "Save", None, Msg::Send("options".into())));
        El::stack(rows)
    }

    fn jobs(&self, ui: &mut UiFrame<Msg>) -> El {
        let count = if self.empty { 0 } else { 40 };
        let jobs: Vec<_> = (1..=count)
            .map(|id| Job(id, if self.tall == Some(id) { 3 } else { 1 }))
            .collect();
        let job = TableColumn::new("job", "Job", Job::search_haystack).render(|job| {
            let line = |_| El::text(job.search_haystack());
            El::stack((0..job.1).map(line).collect())
        });
        ui.table(&TableSpec::new("jobs", vec![job]), &jobs, |job| {
            Msg::Inspect(job.0)
        })
    }
}

fn picker(jobs: Vec<usize>) -> OverlaySpec<Msg> {
    let jobs: Vec<_> = jobs.into_iter().map(|id| Job(id, 1)).collect();
    OverlaySpec::Picker(PickerSpec::from_items(
        "Jobs",
        "Search",
        &jobs,
        |job| Msg::Picked(job.0),
        Msg::Close,
    ))
}

impl ModalApp for Desk {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "desk",
            title: "Desk",
            slug: "desk",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("name")
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Name(name) => self.name = name,
            Msg::Send(name) => self.sent.push(name),
            Msg::Form => ctx.open_modal(
                OverlayId::new("form"),
                CustomModalSpec::live("Form", Msg::Close, Self::form),
                "name",
            ),
            Msg::Pick(jobs) => ctx.replace_overlay(OverlayId::new("jobs"), picker(jobs)),
            Msg::Picked(job) => self.picked = Some(job),
            Msg::Inspect(job) => ctx.replace_overlay(
                OverlayId::new("job"),
                OverlaySpec::Drawer(DrawerSpec {
                    title: format!("Job {job}"),
                    active_tab: String::new(),
                    tabs: vec![],
                    fields: vec![],
                    body_text: None,
                    primary_action: Some(("Approve".into(), Msg::Approve(job))),
                    yank_payload: YankPayload::inline(job.to_string()),
                    on_dismiss: Msg::Close,
                }),
            ),
            Msg::Offer(action) => ctx.replace_overlay(
                OverlayId::new("job"),
                OverlaySpec::Drawer(DrawerSpec {
                    title: "Job 1".into(),
                    active_tab: String::new(),
                    tabs: vec![],
                    fields: vec![],
                    body_text: None,
                    primary_action: Some((action.into(), Msg::Send(action.into()))),
                    yank_payload: YankPayload::inline("1"),
                    on_dismiss: Msg::Close,
                }),
            ),
            Msg::Refund(who, action) => ctx.replace_overlay(
                OverlayId::new("refund"),
                OverlaySpec::CustomModal(CustomModalSpec::new(
                    format!("Ticket for {who}"),
                    Msg::Close,
                    move |ui| {
                        El::stack(vec![
                            ui.vim_field("reason", "Reason", "", false, Msg::Name),
                            ui.toggle("notify", "Also notify", false, Msg::Send("notify".into())),
                            ui.action_button(
                                "refund",
                                action,
                                None,
                                Msg::Send(format!("{action} {who}")),
                            ),
                        ])
                    },
                )),
            ),
            Msg::Keyed(who) => ctx.replace_overlay(
                OverlayId::new("keyed"),
                OverlaySpec::CustomModal(CustomModalSpec::new(
                    format!("Ticket for {who}"),
                    Msg::Close,
                    move |ui| {
                        let jobs = [Job(who.len(), 0)];
                        let name = TableColumn::new("job", "Job", Job::search_haystack);
                        let notify = Msg::Send(format!("notify {who}"));
                        El::stack(vec![
                            ui.toggle(format!("notify:{who}"), "Also notify", false, notify),
                            ui.table(&TableSpec::new("orders", vec![name]), &jobs, move |_| {
                                Msg::Send(format!("open {who}"))
                            }),
                        ])
                    },
                )),
            ),
            Msg::Step(4) => {
                self.sent.push("finished".into());
                ctx.close_overlay(OverlayId::new("steps"));
            }
            Msg::Step(step) => ctx.replace_overlay(
                OverlayId::new("steps"),
                OverlaySpec::CustomModal(CustomModalSpec::new(
                    format!("Step {step} of 3"),
                    Msg::Close,
                    move |ui| {
                        let label = if step < 3 { "Next" } else { "Finish" };
                        ui.action_button("next", label, None, Msg::Step(step + 1))
                    },
                )),
            ),
            Msg::Tall(job) => self.tall = Some(job),
            Msg::Options => ctx.open_modal(
                OverlayId::new("options"),
                CustomModalSpec::live("Options", Msg::Close, Self::long_form),
                "o0",
            ),
            Msg::Option(n) => self.options.push(n),
            Msg::Nested => ctx.push_overlay(
                OverlayId::new("nested"),
                OverlaySpec::CustomModal(CustomModalSpec::live("Jobs", Msg::Close, Self::jobs)),
            ),
            Msg::Approve(job) => self.picked = Some(job),
            Msg::Empty => self.empty = true,
            Msg::Leave => ctx.close_overlay(OverlayId::new("form")),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let form = self.form(ui);
        let table = self.jobs(ui);
        El::padded_fill(El::fill_stack(vec![form, table]))
    }
}

fn desk() -> ShellTestHarness<Desk> {
    ShellTestHarness::with_viewport(Desk::default(), 640., 420.)
}

#[test]
fn a_click_after_typing_sends_what_was_typed() {
    for dialog in [false, true] {
        let mut h = desk();
        if dialog {
            h.dispatch_app_msg(Msg::Form);
        }
        h.dispatch_key_tokens("i A n n a");
        h.click_target("send");
        h.read_app(|a| assert_eq!(a.sent, ["Anna"], "dialog={dialog}"));
        h.click_target("send");
        h.read_app(|a| assert_eq!(a.sent, ["Anna", "Anna"]));
    }
}

#[test]
fn a_click_faster_than_a_frame_also_sends_what_was_typed() {
    let mut h = desk();
    h.dispatch_key_tokens("i A n n a");
    let (x, y) = h.assert_target_visible("send").center();
    h.quick_click_at(x, y);
    h.read_app(|a| assert_eq!(a.sent, ["Anna"]));
}

#[test]
fn a_reply_during_the_press_does_not_change_what_is_sent() {
    let mut h = desk();
    h.dispatch_key_tokens("i A n n a");
    let (x, y) = h.assert_target_visible("send").center();
    h.press_at(x, y);
    h.dispatch_app_msg(Msg::Name("Eli".into()));
    h.release_at(x, y);
    h.read_app(|a| assert_eq!(a.sent, ["Anna"]));
}

#[test]
fn a_count_moves_that_many_rows_even_when_the_table_scrolls() {
    let mut h = desk();
    h.click_target("jobs:row:1");
    for (keys, row) in [
        ("9 j", 10),
        ("1 0 j", 20),
        ("ctrl-d", 26),
        ("1 5 k", 11),
        ("ctrl-u", 5),
        ("3 0 j", 35),
        ("shift-g", 40),
        ("9 9 k", 1),
    ] {
        h.dispatch_key_tokens(keys);
        let id = format!("jobs:row:{row}");
        assert_eq!(h.observe().focused_id, id, "{keys}");
        h.assert_target_visible(&id);
    }
}

#[test]
fn a_key_that_takes_no_count_drops_it() {
    for keys in [
        "5 shift-g g g j",
        "3 c c j",
        "4 n j",
        "2 ctrl-l j",
        "6 escape j",
        "0 j",
    ] {
        let mut h = desk();
        h.click_target("jobs:row:1");
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, "jobs:row:2", "{keys}");
    }
}

#[test]
fn a_range_takes_a_count() {
    let mut h = desk();
    h.click_target("jobs:row:2");
    h.dispatch_key_tokens("v 1 2 j enter");
    assert_eq!(h.observe().focused_id, "jobs:row:14");
    assert_eq!(h.observe().selection_counts["jobs"], 13);
    h.dispatch_key_tokens("X v 3 j j enter");
    assert_eq!(h.observe().selection_counts["jobs"], 5);
    h.dispatch_key_tokens("X v 3 escape v j enter");
    assert_eq!(h.observe().selection_counts["jobs"], 2);
}

#[test]
fn a_picker_keeps_its_highlight_on_the_same_item() {
    for (query, jobs, expected) in [
        ("", vec![9, 1, 2, 3], 2),
        ("j o b space", vec![9, 8, 1, 2, 3], 2),
    ] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Pick(vec![1, 2, 3]));
        if !query.is_empty() {
            h.dispatch_key_tokens(query);
        }
        h.dispatch_key_tokens("down");
        h.dispatch_app_msg(Msg::Pick(jobs));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.picked, Some(expected), "{query}"));
    }
}

#[test]
fn a_picker_that_loses_its_highlight_waits_for_a_new_choice() {
    for (keys, expected) in [
        ("down enter", 3),
        ("up enter", 1),
        ("j o b space 1 enter", 1),
        ("ctrl-u enter", 1),
    ] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Pick(vec![1, 2, 3, 4]));
        h.dispatch_key_tokens("down");
        h.dispatch_app_msg(Msg::Pick(vec![1, 3, 4]));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.picked, None));
        assert_eq!(h.observe().status_msg, "That choice is gone");
        h.dispatch_app_msg(Msg::Pick(vec![1, 3, 4, 5]));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.picked, None));
        h.dispatch_key_tokens(keys);
        h.read_app(|a| assert_eq!(a.picked, Some(expected), "{keys}"));
    }
}

#[test]
fn an_action_that_changes_in_a_drawer_does_not_take_a_pending_enter() {
    for (next, sent) in [("Delete", vec![]), ("Approve", vec!["Approve"])] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Offer("Approve"));
        while h.observe().focused_id != "drawer:act:primary" {
            h.dispatch_key_tokens("tab");
        }
        h.dispatch_app_msg(Msg::Offer(next));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.sent, sent));
    }
}

#[test]
fn a_replaced_dialog_does_not_take_a_pending_enter() {
    for (who, action, sent) in [
        ("Bob", "Refund", vec![]),
        ("Ann", "Delete", vec![]),
        ("Ann", "Refund", vec!["Refund Ann"]),
    ] {
        for covered in [false, true] {
            let mut h = desk();
            h.dispatch_app_msg(Msg::Refund("Ann", "Refund"));
            while h.observe().focused_id != "refund" {
                h.dispatch_key_tokens("tab");
            }
            if covered {
                h.dispatch_app_msg(Msg::Pick(vec![1]));
            }
            h.dispatch_app_msg(Msg::Refund(who, action));
            if covered {
                h.dispatch_key_tokens("escape");
            }
            h.dispatch_key_tokens("enter");
            h.read_app(|a| assert_eq!(a.sent, sent, "{who} {action} covered={covered}"));
        }
    }
}

#[test]
fn an_enter_already_on_its_way_does_not_close_a_replaced_dialog() {
    for covered in [false, true] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Refund("Ann", "Refund"));
        while h.observe().focused_id != "refund" {
            h.dispatch_key_tokens("tab");
        }
        if covered {
            h.dispatch_app_msg(Msg::Pick(vec![1]));
        }
        h.dispatch_app_msg(Msg::Refund("Bob", "Refund"));
        if covered {
            h.dispatch_key_tokens("escape");
        }
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().overlay_stack.len(), 1, "covered={covered}");
        assert_eq!(
            h.observe().status_msg,
            "The dialog changed · Enter again to close"
        );
        h.dispatch_key_tokens("enter");
        assert!(h.observe().overlay_stack.is_empty());
    }
    for keys in ["tab shift-tab enter", "escape"] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Refund("Ann", "Refund"));
        while h.observe().focused_id != "refund" {
            h.dispatch_key_tokens("tab");
        }
        h.dispatch_app_msg(Msg::Refund("Bob", "Refund"));
        h.dispatch_key_tokens(keys);
        assert!(h.observe().overlay_stack.is_empty(), "{keys}");
    }
    let mut h = desk();
    h.dispatch_app_msg(Msg::Refund("Ann", "Refund"));
    while h.observe().focused_id != "refund" {
        h.dispatch_key_tokens("tab");
    }
    h.dispatch_app_msg(Msg::Refund("Bob", "Refund"));
    h.click_target("custom:close");
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn a_toggle_needs_a_second_key_after_its_dialog_is_replaced() {
    for key in ["enter", "x"] {
        for covered in [false, true] {
            let mut h = desk();
            h.dispatch_app_msg(Msg::Refund("Ann", "Refund"));
            while h.observe().focused_id != "notify" {
                h.dispatch_key_tokens("tab");
            }
            if covered {
                h.dispatch_app_msg(Msg::Pick(vec![1]));
            }
            h.dispatch_app_msg(Msg::Refund("Bob", "Refund"));
            if covered {
                h.dispatch_key_tokens("escape");
            }
            h.dispatch_key_tokens(key);
            h.read_app(|a| assert!(a.sent.is_empty(), "{key} covered={covered}"));
            assert!(h.observe().status_msg.starts_with("The dialog changed"));
            h.dispatch_key_tokens(key);
            h.read_app(|a| assert_eq!(a.sent, ["notify"], "{key} covered={covered}"));
        }
    }
}

#[test]
fn a_replaced_dialog_asks_again_even_when_the_focused_control_is_gone() {
    for target in ["notify:Ann", "orders:row:3"] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Keyed("Ann"));
        h.click_target(target);
        let sent = h.read_app(|a| a.sent.clone());
        h.dispatch_app_msg(Msg::Keyed("Robert"));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.sent, sent, "{target}"));
        assert_eq!(h.observe().overlay_stack, ["keyed"]);
        assert!(h.observe().status_msg.starts_with("The dialog changed"));
    }
    let mut h = desk();
    h.dispatch_app_msg(Msg::Keyed("Ann"));
    h.click_target("notify:Ann");
    h.dispatch_app_msg(Msg::Keyed("Robert"));
    h.dispatch_key_tokens("tab tab");
    while h.observe().focused_id != "notify:Robert" {
        h.dispatch_key_tokens("tab");
    }
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.sent, ["notify Ann", "notify Robert"]));
}

#[test]
fn a_dialog_the_user_steps_through_keeps_its_button() {
    let mut h = desk();
    h.dispatch_app_msg(Msg::Step(1));
    while h.observe().focused_id != "next" {
        h.dispatch_key_tokens("tab");
    }
    h.dispatch_key_tokens("enter enter");
    assert_eq!(h.overlay_heading(), "Step 3 of 3");
    assert_eq!(h.observe().focused_id, "next");
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.sent, ["finished"]));
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn a_replaced_dialog_keeps_the_field_in_use() {
    let mut h = desk();
    h.dispatch_app_msg(Msg::Refund("Ann", "Refund"));
    h.click_target("reason");
    h.dispatch_key_tokens("l a");
    h.dispatch_app_msg(Msg::Refund("Bob", "Refund"));
    h.dispatch_key_tokens("t e");
    assert_eq!(h.observe().focused_id, "reason");
    assert_eq!(h.observe().mode_badge, "INSERT");
}

#[test]
fn a_dialog_taller_than_its_space_scrolls_to_the_focused_control() {
    for (w, height) in [(320., 360.), (1440., 840.)] {
        for (key, back) in [("j", "k"), ("tab", "shift-tab")] {
            let mut h = ShellTestHarness::with_viewport(Desk::default(), w, height);
            h.dispatch_app_msg(Msg::Options);
            for _ in 0..20 {
                h.dispatch_key_tokens(key);
                let id = h.observe().focused_id;
                h.assert_target_visible(&id);
                h.assert_invariants(key);
            }
            assert_eq!(h.observe().focused_id, "save");
            for _ in 0..20 {
                h.dispatch_key_tokens(back);
            }
            assert_eq!(h.observe().focused_id, "o0");
            h.assert_target_visible("o0");
        }
    }
}

#[test]
fn page_keys_scroll_a_tall_dialog_and_it_reopens_at_the_top() {
    let mut h = ShellTestHarness::with_viewport(Desk::default(), 320., 360.);
    h.dispatch_app_msg(Msg::Options);
    let top = h.target_bounds("o0").y;
    h.dispatch_key_tokens("ctrl-d");
    assert!(h.target_bounds("o0").y < top);
    let id = h.observe().focused_id;
    h.assert_target_visible(&id);
    h.dispatch_key_tokens("escape");
    h.dispatch_app_msg(Msg::Options);
    assert_eq!(h.target_bounds("o0").y, top);
}

#[test]
fn a_row_that_grows_above_the_view_moves_no_visible_row() {
    for inside in [false, true] {
        let mut h = desk();
        h.click_target("jobs:row:1");
        h.dispatch_key_tokens("3 0 j");
        if !inside {
            h.click_target("send");
        }
        let shown = |h: &mut ShellTestHarness<Desk>| {
            let mut rows: Vec<_> = h
                .observe()
                .target_bounds
                .into_iter()
                .filter(|(id, b)| id.starts_with("jobs:row:") && b.fully_visible)
                .map(|(id, b)| (id, b.bounds.y.round() as i32))
                .collect();
            rows.sort();
            rows
        };
        let before = shown(&mut h);
        assert!(before.len() > 3);
        h.dispatch_app_msg(Msg::Tall(3));
        assert_eq!(shown(&mut h), before, "inside={inside}");
        h.dispatch_app_msg(Msg::Tall(5));
        assert_eq!(shown(&mut h), before, "inside={inside}");
    }
}

#[test]
fn a_table_repeated_in_a_dialog_is_reported() {
    let mut h = desk();
    h.dispatch_app_msg(Msg::Nested);
    let errors = h.observe().invariant_errors;
    assert!(
        errors.iter().any(|e| e.contains("[FRAME-DUP-TABLE]")),
        "{errors:?}"
    );
}

#[test]
fn a_drawer_for_another_record_does_not_take_a_pending_enter() {
    for (next, expected) in [(2, None), (1, Some(1))] {
        let mut h = desk();
        h.dispatch_app_msg(Msg::Inspect(1));
        while h.observe().focused_id != "drawer:act:primary" {
            h.dispatch_key_tokens("tab");
        }
        h.dispatch_app_msg(Msg::Inspect(next));
        h.dispatch_key_tokens("enter");
        h.read_app(|a| assert_eq!(a.picked, expected));
    }
}

#[test]
fn backspace_removes_one_space_after_returning_to_a_field() {
    let mut h = desk();
    h.dispatch_key_tokens("i a space space space escape escape i backspace X escape escape");
    h.read_app(|a| assert_eq!(a.name, "a  X"));
}

#[test]
fn a_picker_that_opens_over_a_search_does_not_take_its_enter() {
    for open in ["space space j o", "/ j o", ": s o"] {
        let mut h = desk();
        h.dispatch_key_tokens(open);
        h.dispatch_app_msg(Msg::Pick(vec![1, 2, 3]));
        h.dispatch_key_tokens("3 enter");
        h.read_app(|a| assert_eq!(a.picked, None, "{open}"));
        assert_eq!(h.observe().overlay_stack.last().unwrap(), "jobs");
    }
}

#[test]
fn typing_that_continues_after_a_form_closes_never_runs_as_commands() {
    let mut h = desk();
    h.click_target("jobs:row:2");
    h.dispatch_app_msg(Msg::Form);
    h.dispatch_key_tokens("i M a y a");
    h.dispatch_app_msg(Msg::Leave);
    for _ in 0..12 {
        h.advance_time(std::time::Duration::from_millis(250));
        h.dispatch_key_tokens("x");
        assert!(h.observe().selection_counts.values().all(|n| *n == 0));
    }
    h.advance_time(std::time::Duration::from_secs(1));
    h.click_target("jobs:row:2");
    h.dispatch_key_tokens("x");
    assert_eq!(h.observe().selection_counts["jobs"], 1);
}

#[test]
fn a_function_key_is_not_lost_typing() {
    let mut h = desk();
    h.dispatch_app_msg(Msg::Form);
    h.dispatch_key_tokens("i M a y a");
    h.dispatch_app_msg(Msg::Leave);
    h.dispatch_key_tokens("f8");
    let status = h.observe().status_msg;
    assert!(!status.contains("while you typed"), "{status}");
}

#[test]
fn delete_and_undo_say_when_the_app_has_neither() {
    let mut h = desk();
    for target in ["send", "jobs:row:2"] {
        h.click_target(target);
        h.dispatch_key_tokens("d d");
        assert_eq!(h.observe().status_msg, "Nothing to delete here", "{target}");
    }
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().status_msg, "Nothing to undo");
    h.dispatch_app_msg(Msg::Empty);
    h.click_target("send");
    h.dispatch_key_tokens("d d");
    assert_eq!(h.observe().status_msg, "Nothing to delete here");
}
