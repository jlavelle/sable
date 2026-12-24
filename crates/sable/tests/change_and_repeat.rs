#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone, Debug, PartialEq)]
struct Bag {
    key: &'static str,
    name: String,
}

impl ModalItem for Bag {
    type Key = &'static str;
    fn item_key(&self) -> &'static str {
        self.key
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.name.clone())
    }
    fn search_haystack(&self) -> String {
        self.name.clone()
    }
}

struct Desk {
    open: usize,
    notes: [String; 2],
    count: String,
    memo: String,
    line: String,
    urgent: bool,
    bags: Vec<Bag>,
    locked: bool,
}

impl Default for Desk {
    fn default() -> Self {
        let bag = |key, name: &str| Bag {
            key,
            name: name.into(),
        };
        Self {
            open: 0,
            notes: ["Blue tag".into(), String::new()],
            count: "10".into(),
            memo: "Ask Mira\nthen call".into(),
            line: "ground".into(),
            urgent: false,
            bags: vec![bag("a", "Backpack"), bag("b", "Case"), bag("c", "Keys")],
            locked: false,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Note(String),
    Count(String),
    Memo(String),
    Line(String),
    Rename(&'static str, String),
    Urgent,
    Next,
    Lock,
    Ask,
    Noop,
}

impl ModalApp for Desk {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "desk",
            slug: "desk",
            title: "Desk",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("count")
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Note(note) => self.notes[self.open] = note,
            Msg::Count(n) if n.trim().parse::<i32>().is_ok() => self.count = n.trim().into(),
            Msg::Count(_) => ctx.set_status("Use a number"),
            Msg::Memo(memo) => self.memo = memo,
            Msg::Line(line) => self.line = line,
            Msg::Rename(key, name) => {
                self.bags.iter_mut().find(|b| b.key == key).unwrap().name = name;
            }
            Msg::Urgent => self.urgent = !self.urgent,
            Msg::Next => self.open = 1 - self.open,
            Msg::Lock => self.locked = true,
            Msg::Ask => ctx.open_modal(
                OverlayId::new("ask"),
                CustomModalSpec::live("Ask", Msg::Noop, |app: &Desk, ui| {
                    ui.vim_field("reply", "Reply", &app.memo, true, Msg::Memo)
                }),
                "reply",
            ),
            Msg::Noop => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let lines = [("ground", "Ground"), ("first", "First"), ("top", "Top")];
        let spec = TableSpec::new(
            "bags",
            vec![
                TableColumn::new("key", "Tag", |bag: &Bag| bag.key.to_owned()),
                TableColumn::new("name", "Bag", |bag: &Bag| bag.name.clone()).editable(
                    |bag| bag.name.clone(),
                    |bag, name| Msg::Rename(bag.key, name),
                ),
            ],
        );
        let count = if self.locked {
            El::text(self.count.clone())
        } else {
            ui.vim_field("count", "Count", &self.count, false, Msg::Count)
        };
        El::stack(vec![
            count,
            ui.vim_field("note", "Note", &self.notes[self.open], false, Msg::Note),
            ui.vim_field("memo", "Memo", &self.memo, true, Msg::Memo),
            ui.segmented("line", "Line", &self.line, &lines, Msg::Line),
            ui.toggle("urgent", "Urgent", self.urgent, Msg::Urgent),
            ui.action_button("next", "Next bag", None, Msg::Next),
            El::column(300., ui.table(&spec, &self.bags, |_| Msg::Noop)),
        ])
    }
}

type Harness = ShellTestHarness<Desk>;

fn desk() -> Harness {
    ShellTestHarness::with_viewport(Desk::default(), 600., 700.)
}

fn focus(h: &mut Harness, id: &str) {
    h.dispatch_key_tokens("shift-f");
    let tag = h.hint_keys_for(id).unwrap();
    h.dispatch_key_tokens(&tag);
    assert_eq!(h.observe().focused_id, id);
}

fn names(h: &mut Harness) -> Vec<String> {
    h.read_app(|a| a.bags.iter().map(|b| b.name.clone()).collect())
}

#[test]
fn numbers_step_at_the_cursor_with_a_count() {
    let mut h = desk();
    for (keys, count) in [
        ("ctrl-a", "11"),
        ("5 ctrl-x", "6"),
        ("u", "11"),
        ("ctrl-r", "6"),
        ("9 ctrl-x", "-3"),
        ("1 3 ctrl-a", "10"),
        ("e 0 escape ctrl-a", "11"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.read_app(|a| a.count.clone()), count, "{keys}");
    }
    h.dispatch_key_tokens("enter 5 enter");
    assert_eq!(h.read_app(|a| a.count.clone()), "115");
}

#[test]
fn a_rejected_value_leaves_nothing_to_undo() {
    let mut h = desk();
    h.dispatch_key_tokens("ctrl-a d d");
    assert_eq!(h.observe().status_msg, "Use a number");
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.count.clone()), "10");
}

#[test]
fn a_field_empties_and_comes_back_with_its_line_breaks() {
    let mut h = desk();
    focus(&mut h, "memo");
    h.dispatch_key_tokens("d d");
    assert_eq!(h.read_app(|a| a.memo.clone()), "");
    assert_eq!(h.observe().focused_id, "memo");
    focus(&mut h, "count");
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.memo.clone()), "Ask Mira\nthen call");
    assert_eq!(h.observe().focused_id, "memo");
    h.dispatch_key_tokens("ctrl-r");
    assert_eq!(h.read_app(|a| a.memo.clone()), "");
}

#[test]
fn typed_edits_undo_one_visit_at_a_time() {
    let mut h = desk();
    focus(&mut h, "note");
    h.dispatch_key_tokens("enter 1 enter enter 2 enter u");
    assert_eq!(h.read_app(|a| a.notes[0].clone()), "Blue tag1");
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.notes[0].clone()), "Blue tag");
}

#[test]
fn a_retyped_cell_repeats_on_the_next_row_only() {
    let mut h = desk();
    focus(&mut h, "bags:row:a");
    h.dispatch_key_tokens("c c");
    assert_eq!(
        h.observe().status_msg,
        "Press w to reach a cell you can edit"
    );
    h.dispatch_key_tokens("w w c c shift-b o x enter j .");
    assert_eq!(names(&mut h), ["Box", "Box", "Keys"]);
    h.dispatch_key_tokens("u u");
    assert_eq!(names(&mut h), ["Backpack", "Case", "Keys"]);
    assert_eq!(h.observe().focused_id, "bags:cell:a:name");
}

#[test]
fn undo_reaches_a_cell_from_another_column() {
    let mut h = desk();
    focus(&mut h, "bags:row:b");
    h.dispatch_key_tokens("w w c c shift-b o x enter 0 k u");
    assert_eq!(names(&mut h), ["Backpack", "Case", "Keys"]);
}

#[test]
fn a_paste_keeps_one_line_in_a_one_line_field() {
    let mut h = desk();
    focus(&mut h, "memo");
    h.dispatch_key_tokens("y y");
    focus(&mut h, "note");
    h.dispatch_key_tokens("p");
    assert_eq!(
        h.read_app(|a| a.notes[0].clone()),
        "Blue tagAsk Mira then call"
    );
    h.dispatch_key_tokens("u e 0 escape 2 p");
    assert_eq!(
        h.read_app(|a| a.notes[0].clone()),
        "BAsk Mira then callAsk Mira then calllue tag"
    );
    focus(&mut h, "bags:row:c");
    h.dispatch_key_tokens("w w p");
    assert_eq!(names(&mut h)[2], "KeysAsk Mira then call");
}

#[test]
fn a_pasted_value_survives_clearing_the_old_one() {
    let mut h = desk();
    focus(&mut h, "note");
    h.dispatch_key_tokens("y y");
    focus(&mut h, "memo");
    h.dispatch_key_tokens("d d p");
    assert_eq!(h.read_app(|a| a.memo.clone()), "Blue tag");
}

#[test]
fn choices_step_and_stop_at_the_ends() {
    let mut h = desk();
    focus(&mut h, "line:top");
    for (keys, line) in [
        ("ctrl-a", "first"),
        ("3 ctrl-a", "top"),
        ("ctrl-a", "top"),
        ("u", "first"),
        ("ctrl-x", "ground"),
        (".", "ground"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.read_app(|a| a.line.clone()), line, "{keys}");
        assert_eq!(h.observe().focused_id, format!("line:{line}"), "{keys}");
    }
    assert_eq!(h.observe().status_msg, "Already the first option");
}

#[test]
fn repeat_flips_marks_and_switches_and_refuses_elsewhere() {
    let mut h = desk();
    focus(&mut h, "bags:row:a");
    h.dispatch_key_tokens("x j .");
    assert_eq!(h.observe().selection_counts["bags"], 2);
    focus(&mut h, "urgent");
    h.dispatch_key_tokens(".");
    assert!(h.read_app(|a| a.urgent));
    focus(&mut h, "next");
    h.dispatch_key_tokens(".");
    assert_eq!(h.observe().status_msg, "Nothing here to flip");
    assert_eq!(h.read_app(|a| a.open), 0);
}

#[test]
fn a_button_takes_none_of_the_change_keys() {
    let mut h = desk();
    focus(&mut h, "next");
    for (keys, why) in [
        ("c c", "Not a field or an editable cell"),
        (".", "Nothing to repeat yet"),
        ("p", "Not a field or an editable cell"),
        ("ctrl-a", "No number or choice here to step"),
        ("d d", "Nothing to delete here"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().status_msg, why, "{keys}");
        assert_eq!(h.read_app(|a| a.open), 0);
        assert_eq!(h.observe().mode_kind, "UiNormal");
    }
}

#[test]
fn emptying_a_field_never_repeats_as_a_deletion() {
    let mut h = desk();
    focus(&mut h, "note");
    h.dispatch_key_tokens("d d");
    focus(&mut h, "bags:row:a");
    h.dispatch_key_tokens(".");
    assert_eq!(h.observe().status_msg, "Not a field");
    assert_eq!(names(&mut h).len(), 3);
}

#[test]
fn a_command_drops_when_its_field_changes_first() {
    for second in ["d", "c"] {
        let mut h = desk();
        focus(&mut h, "note");
        h.dispatch_key_tokens(second);
        h.dispatch_app_msg(Msg::Note("From the desk".into()));
        h.dispatch_key_tokens(second);
        assert_eq!(h.read_app(|a| a.notes[0].clone()), "From the desk");
        assert_eq!(h.observe().status_msg, "Target changed · command cancelled");
    }
}

#[test]
fn undo_never_writes_into_the_next_record() {
    let mut h = desk();
    focus(&mut h, "note");
    h.dispatch_key_tokens("d d");
    focus(&mut h, "next");
    h.dispatch_key_tokens("enter u");
    h.read_app(|a| assert_eq!(a.notes, ["", ""]));
    assert_eq!(h.observe().status_msg, "Nothing to undo");
}

#[test]
fn undo_leaves_a_newer_value_alone() {
    let mut h = desk();
    focus(&mut h, "note");
    h.dispatch_key_tokens("c c shift-a enter");
    h.dispatch_app_msg(Msg::Note("From the desk".into()));
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.notes[0].clone()), "From the desk");
    assert_eq!(
        h.observe().status_msg,
        "Note has changed since · Left as it is"
    );
}

#[test]
fn undo_says_when_the_field_is_gone() {
    let mut h = desk();
    h.dispatch_key_tokens("ctrl-a");
    h.dispatch_app_msg(Msg::Lock);
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.count.clone()), "11");
    assert_eq!(
        h.observe().status_msg,
        "The changed field is no longer here · Left as it is"
    );
}

#[test]
fn a_dialog_undoes_its_own_fields_only() {
    let mut h = desk();
    focus(&mut h, "note");
    h.dispatch_key_tokens("d d");
    h.dispatch_app_msg(Msg::Ask);
    h.dispatch_key_tokens("d d u");
    assert_eq!(h.read_app(|a| a.memo.clone()), "Ask Mira\nthen call");
    h.dispatch_key_tokens("u");
    assert_eq!(h.read_app(|a| a.notes[0].clone()), "");
    assert_eq!(h.observe().status_msg, "Nothing to undo in this dialog");
}
