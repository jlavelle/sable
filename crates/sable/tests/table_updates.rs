#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};
use std::cell::RefCell;

#[derive(Clone)]
struct Task(usize);
impl ModalItem for Task {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("Task {}", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

struct Queue {
    ids: Vec<usize>,
    highlights: RefCell<Vec<(&'static str, usize)>>,
    archived: Vec<Vec<String>>,
}

#[derive(Clone)]
enum Msg {
    Review,
    Close,
    Replace(Vec<usize>),
    Archive(Vec<String>),
    Unmark(usize),
    ClearMarks,
    Clear(&'static str),
    Filter(&'static str, &'static str),
}

impl Queue {
    fn list(&self, id: &'static str, ui: &mut UiFrame<Msg>) -> El {
        let columns = if id == "later" {
            [("id", "Number"), ("number", "Due"), ("time", "Due")]
                .map(|(key, title)| {
                    TableColumn::new(key, title, Task::search_haystack)
                        .sortable(|a, b| a.0.cmp(&b.0))
                })
                .to_vec()
        } else {
            vec![TableColumn::new("task", "Task", Task::search_haystack)]
        };
        let spec = TableSpec::new(id, columns);
        let tasks: Vec<_> = self.ids.iter().copied().map(Task).collect();
        if id == "review" {
            return ui.table_with_options(
                &spec,
                &tasks,
                TableOptions {
                    checkboxes: true,
                    ..Default::default()
                },
                |_| Msg::Close,
            );
        }
        ui.table_with_tone(
            &spec,
            &tasks,
            |task, state| {
                if state.in_range {
                    self.highlights.borrow_mut().push((id, task.0));
                }
                None
            },
            |_| Msg::Review,
        )
    }
}

impl ModalApp for Queue {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "queue",
            title: "Tasks",
            slug: "tasks",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("new:row:1")
    }
    fn replacement_focus(&self, _: Self::Screen, lost: &str, _: Option<&str>) -> Option<String> {
        (lost == "later:row:4").then(|| "later:row:3".to_owned())
    }
    fn on_delete_selected(&self, table: &'static str, keys: &[String]) -> Option<Msg> {
        (table == "new").then(|| Msg::Archive(keys.to_vec()))
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Replace(ids) => self.ids = ids,
            Msg::Archive(keys) => self.archived.push(keys),
            Msg::Unmark(id) => ctx.unmark("new", id),
            Msg::ClearMarks => ctx.clear_selection("new"),
            Msg::Clear(id) => ctx.set_table_filter(id, ""),
            Msg::Filter(id, query) => ctx.set_table_filter(id, query),
            Msg::Review => ctx.open_modal(
                OverlayId::new("review"),
                CustomModalSpec::live("Review", Msg::Close, |app: &Queue, ui| {
                    let mut content = vec![app.list("review", ui)];
                    if ui.table_filter("review").is_some() {
                        content.push(ui.table_filter_reset(
                            "review",
                            "reset-review",
                            "Clear",
                            Msg::Clear("review"),
                        ));
                    }
                    El::fill_stack(content)
                }),
                "review:row:1",
            ),
            Msg::Close => ctx.close_overlay(OverlayId::new("review")),
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        self.highlights.borrow_mut().clear();
        let mut content = vec![];
        for table in ["new", "later"] {
            if ui.table_filter(table).is_some() {
                content.push(ui.table_filter_reset(
                    table,
                    format!("reset-{table}"),
                    "Clear",
                    Msg::Clear(table),
                ));
            }
            content.push(self.list(table, ui));
        }
        if self.ids.is_empty() {
            content.push(ui.table_action_button(
                "new",
                "reload",
                "Reload",
                ButtonStyle::Secondary,
                Msg::Close,
            ));
        }
        El::fill_stack(content)
    }
}

fn tasks() -> ShellTestHarness<Queue> {
    ShellTestHarness::with_viewport(
        Queue {
            ids: vec![1, 2, 3, 4],
            highlights: RefCell::default(),
            archived: Vec::new(),
        },
        620.,
        640.,
    )
}

#[test]
fn a_typed_sort_prefers_keys_and_rejects_ambiguous_headings() {
    let mut h = tasks();
    h.click_target("later:row:2");
    h.dispatch_key_tokens(": s o r t space n u m b e r enter");
    assert!(h.target_label("later:col:number").contains('▲'));
    h.dispatch_key_tokens(": s o r t space d u e enter");
    assert_eq!(h.observe().status_msg, "Cannot sort by due");
    assert!(h.target_label("later:col:number").contains('▲'));
    h.dispatch_key_tokens(": f i l t e r space 2 enter");
    assert_eq!(h.observe().focused_id, "later:row:2");
    h.click_target("reset-later");
    assert_eq!(h.observe().status_msg, "Cleared :filter on later");
}

#[test]
fn dd_keeps_hidden_marks_and_sends_only_matching_tasks_in_view_order() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x : f i l t e r space 2 enter d d");
    h.read_app(|a| assert_eq!(a.archived, [vec!["2"]]));
    assert_eq!(h.observe().selection_counts["new"], 1);
    // All remaining marks are hidden. Never fall back to deleting the focused row.
    h.dispatch_key_tokens("d d");
    h.read_app(|a| assert_eq!(a.archived.len(), 1));
    assert_eq!(h.observe().status_msg, "No marked rows in this view");
    h.dispatch_key_tokens(": f i l t e r space c l e a r enter x");
    h.dispatch_app_msg(Msg::Replace(vec![4, 3, 2, 1]));
    h.dispatch_key_tokens("d d");
    h.read_app(|a| assert_eq!(a.archived, [vec!["2"], vec!["2", "1"]]));
    h.dispatch_key_tokens("k d d");
    h.read_app(|a| assert_eq!(a.archived[2], ["3"]));
}

#[test]
fn empty_results_offer_their_own_reset_even_with_two_filtered_tables() {
    let mut h = tasks();
    h.dispatch_key_tokens(": f i l t e r space 1 enter");
    h.click_target("later:row:2");
    h.dispatch_key_tokens(": f i l t e r space q enter");
    assert_eq!(h.observe().focused_id, "reset-later");
    h.assert_target_visible("reset-later");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "later:row:1");
    assert!(h.has_target("later:row:2"));
    assert!(!h.has_target("new:row:2"));
    h.click_target("reset-new");
    assert_eq!(h.observe().focused_id, "new:row:1");
    assert!(h.has_target("new:row:2"));
}

#[test]
fn correcting_an_empty_filter_restores_row_commands_in_the_original_table() {
    for name in ["new", "later"] {
        let mut h = tasks();
        h.click_target(&format!("{name}:row:2"));
        h.dispatch_key_tokens(": f i l t e r space q q enter");
        assert!(!h.has_target(&format!("{name}:row:2")));
        h.dispatch_key_tokens(": f i l t e r space 4 enter");
        assert_eq!(h.observe().focused_id, format!("{name}:row:4"));
        h.dispatch_key_tokens("x");
        assert_eq!(h.observe().selection_counts[name], 1);
    }
}

#[test]
fn intentionally_moving_to_another_table_cancels_the_return() {
    let mut h = tasks();
    h.dispatch_key_tokens(": f i l t e r space q q enter");
    h.click_target("later:row:2");
    h.dispatch_key_tokens("space s c");
    assert!(h.has_target("new:row:1"));
    assert_eq!(h.observe().focused_id, "later:row:2");
}

#[test]
fn highlights_are_local_and_copy_follows_the_updated_order() {
    let mut h = tasks();
    h.dispatch_key_tokens("v j");
    h.read_app(|a| assert_eq!(a.highlights.borrow().as_slice(), [("new", 1), ("new", 2)]));
    h.dispatch_app_msg(Msg::Replace(vec![4, 3, 2, 1]));
    h.read_app(|a| assert_eq!(a.highlights.borrow().as_slice(), [("new", 2), ("new", 1)]));
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().unwrap().trim(), "Task 2\nTask 1");
}

#[test]
fn a_changed_membership_abandons_the_proposed_range_without_removing_marks() {
    for replacement in [vec![2, 3, 4], vec![1, 3, 4], vec![1, 3, 2, 4]] {
        let mut h = tasks();
        h.dispatch_key_tokens("x v j");
        h.dispatch_app_msg(Msg::Replace(replacement));
        assert_eq!(h.observe().mode_kind, "UiNormal");
        assert!(h.observe().visual_range.is_empty());
        h.read_app(|a| assert!(a.highlights.borrow().is_empty()));
        assert_eq!(h.observe().selection_counts["new"], 1);
    }
}

#[test]
fn a_dialog_table_and_the_covered_tables_own_separate_marks() {
    let mut h = tasks();
    h.dispatch_key_tokens("x enter");
    let row = h.assert_target_visible("review:row:1");
    h.click_at(row.x + 15., row.center().1);
    assert_eq!(h.observe().selection_counts["review"], 1);
    h.dispatch_key_tokens("x");
    assert_eq!(h.observe().selection_counts["review"], 0);
    h.dispatch_key_tokens("v j");
    assert_eq!(h.observe().visual_range, ["1", "2"]);
    h.read_app(|a| assert!(a.highlights.borrow().is_empty()));
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().selection_counts["review"], 2);
    h.dispatch_key_tokens("X");
    assert_eq!(h.observe().selection_counts["review"], 0);
    h.dispatch_key_tokens("escape");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.observe().selection_counts["new"], 1);
}

#[test]
fn returning_from_review_does_not_send_row_commands_to_another_filtered_table() {
    for (query, expected) in [("2", "reset-later"), ("t a s k", "later:row:3")] {
        let mut h = tasks();
        h.dispatch_key_tokens(": f i l t e r space 1 enter");
        h.click_target("later:row:2");
        h.dispatch_key_tokens(&format!(": f i l t e r space {query} enter"));
        assert_eq!(h.observe().focused_id, "later:row:2");
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().overlay_stack, ["review"]);
        h.dispatch_app_msg(Msg::Replace(vec![1, 3, 4]));
        h.dispatch_key_tokens("escape");
        let target = h.observe().focused_id;
        h.dispatch_key_tokens("d d");
        h.read_app(|a| assert!(a.archived.is_empty(), "{target} archived {:?}", a.archived));
        assert_eq!(target, expected);
    }
}

#[test]
fn returning_from_a_dialog_prefers_a_surviving_row_over_the_first_match() {
    for query in ["", ": f i l t e r space t a s k enter"] {
        let mut h = tasks();
        h.click_target("later:row:2");
        h.dispatch_key_tokens(query);
        h.dispatch_key_tokens("enter");
        h.dispatch_app_msg(Msg::Replace(vec![1, 4, 2]));
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "later:row:2");
    }
}

#[test]
fn a_vanished_row_keeps_commands_in_its_own_table_even_without_a_filter() {
    for (before, removed, neighbor) in [
        ("", 2, "later:row:3"),
        ("x v j", 3, "later:row:4"),
        (": f i l t e r space t a s k enter", 2, "later:row:3"),
    ] {
        let mut h = tasks();
        h.click_target("later:row:2");
        h.dispatch_key_tokens(before);
        h.dispatch_app_msg(Msg::Replace((1..=4).filter(|&n| n != removed).collect()));
        let target = h.observe().focused_id;
        h.dispatch_key_tokens("d d");
        h.read_app(|a| assert!(a.archived.is_empty(), "{target} archived {:?}", a.archived));
        assert_eq!(target, neighbor);
        h.assert_invariants("after incoming removal");
    }
}

#[test]
fn a_mounted_explicit_replacement_wins_over_the_neighbor() {
    for (ids, expected) in [(vec![1, 3, 2], "later:row:3"), (vec![1, 2], "later:row:2")] {
        let mut h = tasks();
        h.click_target("later:row:4");
        h.dispatch_app_msg(Msg::Replace(ids));
        assert_eq!(h.observe().focused_id, expected);
        h.dispatch_key_tokens("d d");
        h.read_app(|a| assert!(a.archived.is_empty()));
    }
}

#[test]
fn a_pending_archive_cannot_follow_a_substitute_row_or_a_changed_set() {
    for (before, archived) in [
        ("j", "3"),
        ("x j x j", "1"),
        (": f i l t e r space t a s k enter j", "3"),
    ] {
        let mut h = tasks();
        h.dispatch_key_tokens(before);
        h.dispatch_key_tokens("d");
        h.dispatch_app_msg(Msg::Replace(vec![1, 3, 4]));
        h.dispatch_key_tokens("d");
        h.read_app(|a| assert!(a.archived.is_empty(), "{before}: {:?}", a.archived));
        assert!(h.observe().status_msg.contains("changed"));
        h.dispatch_key_tokens("d d");
        h.read_app(|a| assert_eq!(a.archived, [vec![archived]]));
        assert!(!h.observe().status_msg.contains("changed"));
    }
}

#[test]
fn an_archive_retires_the_count_of_marks_it_consumed() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x");
    assert_eq!(h.observe().status_msg, "2 selected");
    h.dispatch_key_tokens("d d");
    h.read_app(|a| assert_eq!(a.archived, [vec!["1", "2"]]));
    assert_eq!(
        h.observe()
            .selection_counts
            .get("new")
            .copied()
            .unwrap_or(0),
        0
    );
    assert!(!h.observe().status_msg.contains("2 selected"));
}

#[test]
fn a_recent_mark_count_follows_worker_updates() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x");
    assert_eq!(h.observe().status_msg, "2 selected");
    h.dispatch_app_msg(Msg::Unmark(1));
    assert_eq!(h.observe().status_msg, "1 selected");
    h.dispatch_app_msg(Msg::ClearMarks);
    assert_eq!(h.observe().status_msg, "0 selected");
}

#[test]
fn a_lost_archive_target_never_suggests_repeating_it_on_the_replacement() {
    let mut h = tasks();
    h.dispatch_key_tokens("j d");
    h.dispatch_app_msg(Msg::Replace(vec![1, 3, 4]));
    h.dispatch_key_tokens("d");
    assert_eq!(h.observe().status_msg, "Target changed · command cancelled");
    h.read_app(|a| assert!(a.archived.is_empty()));
}

#[test]
fn replacing_the_yank_target_leaves_the_clipboard_untouched() {
    let mut h = tasks();
    h.write_clipboard_text("keep");
    h.dispatch_key_tokens("j y");
    h.dispatch_app_msg(Msg::Replace(vec![1, 3, 4]));
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("keep"));
    h.dispatch_key_tokens("y y");
    assert_eq!(h.clipboard_text().unwrap().trim(), "Task 3");
}

#[test]
fn a_reorder_keeps_the_same_operator_target() {
    let mut h = tasks();
    h.dispatch_key_tokens("j d");
    h.dispatch_app_msg(Msg::Replace(vec![4, 3, 2, 1]));
    h.dispatch_key_tokens("d");
    h.read_app(|a| assert_eq!(a.archived, [vec!["2"]]));
}

#[test]
fn a_selection_count_belongs_to_one_table() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x");
    assert_eq!(h.observe().status_msg, "2 selected");
    h.click_target("later:row:1");
    assert!(!h.observe().status_msg.contains("2 selected"));
    h.dispatch_key_tokens("x");
    assert_eq!(h.observe().status_msg, "1 selected");
    assert_eq!(h.observe().selection_counts["new"], 2);
}

#[test]
fn a_dialog_mark_count_cannot_become_a_filter_count_after_close() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x enter x");
    assert_eq!(h.observe().status_msg, "1 selected");
    h.dispatch_app_msg(Msg::Close);
    let o = h.observe();
    assert!(o.overlay_stack.is_empty());
    assert_eq!(o.focused_id, "new:row:2");
    assert_eq!(o.selection_counts["new"], 2);
    assert!(!o.status_msg.contains("1 selected"));
    assert!(!o.status_msg.contains("in filter"), "{}", o.status_msg);
}

#[test]
fn escape_at_zero_matches_undoes_the_filter_before_touching_marks() {
    let mut h = tasks();
    h.dispatch_key_tokens("x");
    h.click_target("later:row:1");
    h.dispatch_key_tokens("x : f i l t e r space q enter");
    assert_eq!(h.observe().focused_id, "reset-later");
    h.dispatch_key_tokens("escape");
    assert!(!h.has_target("reset-later"));
    assert_eq!(h.observe().focused_id, "later:row:1");
    assert_eq!(h.observe().selection_counts["new"], 1);
    assert_eq!(h.observe().selection_counts["later"], 1);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().selection_counts["new"], 1);
    assert_eq!(h.observe().selection_counts["later"], 1);
}

#[test]
fn escape_in_a_dialog_undoes_an_empty_filter_before_closing() {
    let mut h = tasks();
    h.dispatch_key_tokens("enter x");
    h.dispatch_app_msg(Msg::Filter("review", "q"));
    assert_eq!(h.observe().focused_id, "reset-review");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().overlay_stack, ["review"]);
    assert!(h.has_target("review:row:1"));
    assert_eq!(h.observe().selection_counts["review"], 1);
}

#[test]
fn clearing_marks_takes_the_focused_table_and_its_hidden_rows() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x");
    h.click_target("later:row:1");
    h.dispatch_key_tokens("x j x : f i l t e r space 1 enter");
    assert_eq!(h.observe().selection_counts["later"], 2);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().selection_counts["later"], 2);
    h.dispatch_key_tokens("X");
    assert_eq!(h.observe().selection_counts["later"], 0);
    assert_eq!(h.observe().selection_counts["new"], 2);
    h.click_target("new:row:1");
    h.dispatch_key_tokens("d d");
    h.read_app(|a| assert_eq!(a.archived, [vec!["1", "2"]]));

    h.dispatch_key_tokens("x");
    h.click_target("later:row:1");
    h.dispatch_key_tokens("x space s c");
    assert_eq!(h.observe().selection_counts["new"], 1);
    assert_eq!(h.observe().selection_counts["later"], 1);
    assert!(h.has_target("later:row:2"));
}

#[test]
fn escape_keeps_marks_when_the_app_hides_every_row() {
    let mut h = tasks();
    h.dispatch_key_tokens("x j x");
    h.dispatch_app_msg(Msg::Replace(Vec::new()));
    h.click_target("reload");
    assert_eq!(h.observe().focused_id, "reload");
    h.dispatch_key_tokens("escape escape");
    h.dispatch_app_msg(Msg::Replace(vec![1, 2, 3, 4]));
    assert_eq!(h.observe().selection_counts["new"], 2);
}

#[test]
fn focus_stays_beside_a_row_that_leaves() {
    let mut h = tasks();
    h.click_target("new:row:3");
    h.dispatch_app_msg(Msg::Replace(vec![1, 2, 4]));
    assert_eq!(h.observe().focused_id, "new:row:4");
    h.dispatch_app_msg(Msg::Replace(vec![1, 2]));
    assert_eq!(h.observe().focused_id, "new:row:2");

    // A typed filter is a new list.
    h.dispatch_app_msg(Msg::Replace(vec![11, 2, 13]));
    h.dispatch_key_tokens(": f i l t e r space 1 enter");
    assert_eq!(h.observe().focused_id, "new:row:11");
}

#[test]
fn escape_after_an_empty_filter_ignores_rows_from_older_filters() {
    let mut h = tasks();
    h.click_target("new:row:3");
    h.dispatch_key_tokens(": f i l t e r space q enter");
    h.click_target("reset-new");
    h.click_target("later:row:2");
    h.dispatch_key_tokens(": f i l t e r space q enter escape");
    assert_eq!(h.observe().focused_id, "later:row:2");

    let mut h = tasks();
    h.click_target("new:row:3");
    h.dispatch_key_tokens(": f i l t e r space q enter");
    h.dispatch_key_tokens(": f i l t e r space t a s k enter g g k");
    assert_eq!(h.observe().focused_id, "reset-new");
    h.dispatch_key_tokens(": f i l t e r space q enter escape");
    assert_ne!(h.observe().focused_id, "new:row:3");
}

#[test]
fn correcting_an_empty_filter_still_returns_to_the_original_row() {
    let mut h = tasks();
    h.click_target("new:row:3");
    h.dispatch_key_tokens(": f i l t e r space q enter");
    h.dispatch_key_tokens(": f i l t e r space z enter escape");
    assert_eq!(h.observe().focused_id, "new:row:3");
}

#[test]
fn a_row_removed_under_a_dialog_passes_focus_to_its_neighbor() {
    for open in ["space space", "?"] {
        let mut h = tasks();
        h.dispatch_app_msg(Msg::Replace((1..=6).collect()));
        h.click_target("new:row:3");
        h.dispatch_key_tokens(open);
        h.dispatch_app_msg(Msg::Replace(vec![1, 2, 4, 5, 6]));
        h.dispatch_app_msg(Msg::Replace(vec![1, 2, 5, 6]));
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "new:row:5", "{open}");
        h.dispatch_key_tokens(open);
        h.dispatch_app_msg(Msg::Replace(vec![1, 2]));
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "new:row:2", "{open}");
    }
}

#[test]
fn an_app_can_search_for_any_word() {
    for word in ["all", "clear"] {
        let mut h = tasks();
        h.dispatch_app_msg(Msg::Filter("new", word));
        assert!(!h.has_target("new:row:1"));
        h.dispatch_app_msg(Msg::Clear("new"));
        assert!(h.has_target("new:row:1"));
    }
}

fn scrolled_beside_focus() -> ShellTestHarness<Queue> {
    let queue = Queue {
        ids: (1..60).collect(),
        highlights: RefCell::default(),
        archived: Vec::new(),
    };
    let mut h = ShellTestHarness::with_viewport(queue, 640., 700.);
    h.click_target("later:row:1");
    let list = h.target_bounds("new:row:1");
    h.scroll_at(list.x + 40., list.y + 10., 0., -400.);
    assert!(h.observe().focused_id.starts_with("later:"));
    h
}

fn top_row(h: &mut ShellTestHarness<Queue>, ids: &[usize]) -> usize {
    let shown = h.observe().target_bounds;
    *ids.iter()
        .find(|i| {
            shown
                .get(&format!("new:row:{i}"))
                .is_some_and(|b| b.fully_visible)
        })
        .unwrap()
}

fn shown(h: &mut ShellTestHarness<Queue>) -> Vec<(usize, f32)> {
    let bounds = h.observe().target_bounds;
    (0..61)
        .filter_map(|i| {
            let row = bounds.get(&format!("new:row:{i}"))?;
            row.fully_visible.then_some((i, row.bounds.y))
        })
        .collect()
}

#[test]
fn an_arrival_leaves_every_row_under_the_pointer() {
    for focused in [false, true] {
        for wheel in [-5., -17., -31., -48., -200.] {
            let mut h = scrolled_beside_focus();
            let (row, _) = shown(&mut h)[2];
            let (x, y) = h.target_bounds(&format!("new:row:{row}")).center();
            if focused {
                h.click_target(&format!("new:row:{row}"));
            }
            h.scroll_at(x, y, 0., wheel);
            let before = shown(&mut h);
            assert!(before.len() > 3 && before[0].0 > 6);
            for next in [0..60, 0..61, 3..61, 1..60] {
                h.dispatch_app_msg(Msg::Replace(next.collect()));
                assert_eq!(shown(&mut h), before, "{focused} {wheel}");
            }
        }
    }
}

#[test]
fn removing_the_row_at_the_top_holds_the_next_one() {
    let mut h = scrolled_beside_focus();
    let before = shown(&mut h);
    let (gone, _) = before[0];
    let left = (1..60).filter(|i| *i != gone && *i + 1 != gone).collect();
    h.dispatch_app_msg(Msg::Replace(left));
    assert!(shown(&mut h).contains(&before[1]));

    let mut h = scrolled_beside_focus();
    let before = shown(&mut h);
    let (first, _) = before[0];
    let swapped = (0..60)
        .filter(|i| *i != first && *i + 1 != first)
        .chain([60])
        .collect();
    h.dispatch_app_msg(Msg::Replace(swapped));
    assert!(shown(&mut h).contains(&before[1]));
}

#[test]
fn a_shorter_list_stays_near_the_rows_that_were_showing() {
    let mut h = scrolled_beside_focus();
    let (first, _) = shown(&mut h)[0];
    h.dispatch_app_msg(Msg::Replace((1..first - 1).collect()));
    let left = shown(&mut h);
    assert_eq!(left.last().unwrap().0, first - 2);
}

#[test]
fn the_focused_row_stays_in_view_when_it_moves_past_the_edge() {
    let mut h = scrolled_beside_focus();
    let (first, _) = shown(&mut h)[1];
    let (last, _) = *shown(&mut h).last().unwrap();
    let id = format!("new:row:{last}");
    h.click_target(&id);
    let between = (1..=first).chain([60, 0]).chain(first + 1..60).collect();
    h.dispatch_app_msg(Msg::Replace(between));
    h.assert_target_visible(&id);

    let mut h = scrolled_beside_focus();
    h.click_target(&id);
    h.dispatch_app_msg(Msg::Replace((0..60).collect()));
    let mut next: Vec<usize> = (0..60).collect();
    next.swap(last, last + 1);
    h.dispatch_app_msg(Msg::Replace(next));
    assert_eq!(h.observe().focused_id, id);
    h.assert_target_visible(&id);
}

#[test]
fn rows_arriving_at_the_top_of_an_unscrolled_table_are_shown() {
    let mut h = scrolled_beside_focus();
    let (row, _) = shown(&mut h)[1];
    let (x, y) = h.target_bounds(&format!("new:row:{row}")).center();
    h.scroll_at(x, y, 0., 5000.);
    assert_eq!(shown(&mut h)[0].0, 1);
    h.dispatch_app_msg(Msg::Replace((0..60).collect()));
    assert_eq!(shown(&mut h)[0].0, 0);
}

#[test]
fn a_new_order_keeps_the_scroll_position() {
    let ids: Vec<usize> = (1..60).collect();
    let mut h = scrolled_beside_focus();
    let at = top_row(&mut h, &ids) - 1;
    let reversed: Vec<usize> = ids.iter().rev().copied().collect();
    h.dispatch_app_msg(Msg::Replace(reversed.clone()));
    assert_eq!(top_row(&mut h, &reversed), reversed[at]);
}

#[test]
fn a_filter_set_from_elsewhere_starts_at_its_first_result() {
    let mut h = scrolled_beside_focus();
    h.dispatch_app_msg(Msg::Filter("new", "Task 1"));
    let matches: Vec<usize> = [1].into_iter().chain(10..20).collect();
    assert_eq!(top_row(&mut h, &matches), 1);
}
