#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Row(usize);
impl ModalItem for Row {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("Row {}", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Default)]
struct List {
    gone: Vec<usize>,
    restored: Vec<usize>,
    is_sending: bool,
}

#[derive(Clone)]
enum Msg {
    Delete(usize),
    Undo,
    Redo,
    Open,
    Close,
    Unmark,
    Send(bool),
    Nothing,
}

impl List {
    fn table(&self, id: &'static str, ui: &mut UiFrame<Msg>) -> El {
        let rows: Vec<_> = (1..=5)
            .filter(|n| !self.gone.contains(n))
            .map(Row)
            .collect();
        let columns = vec![TableColumn::new("name", "Name", Row::search_haystack)];
        ui.table(&TableSpec::new(id, columns), &rows, |_| Msg::Nothing)
    }
}

impl ModalApp for List {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "list",
            title: "List",
            slug: "list",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn on_delete_selected(&self, _: &'static str, keys: &[String]) -> Option<Msg> {
        Some(Msg::Delete(keys.first()?.parse().ok()?))
    }
    fn on_undo(&self) -> Option<Msg> {
        (!self.gone.is_empty()).then_some(Msg::Undo)
    }
    fn undoes_first(&self) -> bool {
        self.is_sending
    }
    fn on_redo(&self) -> Option<Msg> {
        (!self.restored.is_empty()).then_some(Msg::Redo)
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Delete(n) => {
                self.gone.push(n);
                self.restored.clear();
                ctx.record_change();
            }
            Msg::Undo => self.restored.extend(self.gone.pop()),
            Msg::Redo => self.gone.extend(self.restored.pop()),
            Msg::Open => ctx.open_modal(
                OverlayId::new("more"),
                CustomModalSpec::live("More", Msg::Close, |app: &List, ui| app.table("inner", ui)),
                "inner:row:5",
            ),
            Msg::Close => ctx.close_overlay(OverlayId::new("more")),
            Msg::Unmark => ctx.unmark("rows", 1),
            Msg::Send(is_sending) => self.is_sending = is_sending,
            Msg::Nothing => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        El::fill_stack(vec![
            ui.action_button("open", "Open", None, Msg::Open),
            self.table("rows", ui),
        ])
    }
}

fn list() -> ShellTestHarness<List> {
    let mut h = ShellTestHarness::with_viewport(List::default(), 600., 520.);
    h.click_target("rows:row:1");
    h
}

fn marks(h: &mut ShellTestHarness<List>, table: &str) -> usize {
    h.observe().selection_counts[table]
}

fn gone(h: &mut ShellTestHarness<List>) -> Vec<usize> {
    h.read_app(|a| a.gone.clone())
}

#[test]
fn undo_takes_back_marks_and_app_changes_newest_first() {
    let mut h = list();
    h.dispatch_key_tokens("d d d d j x");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), (vec![1, 2], 1));
    h.dispatch_key_tokens("u");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), (vec![1, 2], 0));
    h.dispatch_key_tokens("u u");
    assert!(gone(&mut h).is_empty());
    h.dispatch_key_tokens("ctrl-r");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), (vec![1], 0));
    h.dispatch_key_tokens("ctrl-r ctrl-r");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), (vec![1, 2], 1));
}

#[test]
fn undo_takes_back_a_change_that_waits_before_newer_marks() {
    let mut h = list();
    h.dispatch_key_tokens("d d d d j x j x");
    h.dispatch_app_msg(Msg::Send(true));
    h.dispatch_key_tokens("u");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), (vec![1], 2));
    h.dispatch_app_msg(Msg::Send(false));
    h.dispatch_key_tokens("u u");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), (vec![1], 0));
    h.dispatch_key_tokens("u");
    assert!(gone(&mut h).is_empty());
    h.dispatch_key_tokens("u");
    assert_eq!(h.observe().status_msg, "Nothing to undo");
}

#[test]
fn a_new_change_drops_what_could_be_redone() {
    let mut h = list();
    h.dispatch_key_tokens("d d u x ctrl-r");
    assert_eq!(h.observe().status_msg, "Nothing to redo");
    assert!(gone(&mut h).is_empty());
    assert_eq!(marks(&mut h, "rows"), 1);

    h.dispatch_key_tokens("x d d");
    let focused = gone(&mut h);
    h.dispatch_app_msg(Msg::Undo);
    h.dispatch_key_tokens("ctrl-r");
    assert_eq!(gone(&mut h), focused, "redo follows an Undo button");
}

#[test]
fn undo_in_a_dialog_leaves_the_page_alone() {
    let mut h = list();
    h.dispatch_key_tokens("x d d x");
    let page = (gone(&mut h), marks(&mut h, "rows"));
    h.dispatch_app_msg(Msg::Open);
    h.dispatch_key_tokens("u ctrl-r");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), page);
    assert_eq!(h.observe().status_msg, "Nothing to redo in this dialog");

    h.dispatch_key_tokens("x u");
    assert_eq!(marks(&mut h, "inner"), 0);
    h.dispatch_key_tokens("ctrl-r");
    assert_eq!(marks(&mut h, "inner"), 1);
    h.dispatch_key_tokens("X d d u");
    assert_eq!((gone(&mut h), marks(&mut h, "rows")), page);
    h.dispatch_key_tokens("escape");
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_key_tokens("u");
    assert_eq!(marks(&mut h, "inner"), 0);
    assert_eq!(marks(&mut h, "rows"), 0);
}

#[test]
fn undo_and_redo_never_bring_back_a_mark_the_app_removed() {
    let mut h = list();
    h.dispatch_key_tokens("v j enter x x");
    h.dispatch_app_msg(Msg::Unmark);
    assert_eq!(marks(&mut h, "rows"), 1);
    h.dispatch_key_tokens("u u u");
    assert_eq!(marks(&mut h, "rows"), 0);
    h.dispatch_key_tokens("ctrl-r ctrl-r ctrl-r g g y y");
    assert_eq!(marks(&mut h, "rows"), 1);
    assert_eq!(h.clipboard_text().unwrap().trim(), "Row 2");
}

#[test]
fn a_range_grows_from_either_end() {
    let mut h = list();
    h.dispatch_key_tokens("j j v j");
    assert_eq!(h.observe().visual_range, ["3", "4"]);
    h.dispatch_key_tokens("o k");
    assert_eq!(h.observe().visual_range, ["2", "3", "4"]);
    assert_eq!(h.observe().focused_id, "rows:row:2");
    h.dispatch_key_tokens("g g");
    assert_eq!(h.observe().visual_range, ["1", "2", "3", "4"]);
    h.dispatch_key_tokens("escape g v");
    assert_eq!(h.observe().visual_range, ["1", "2", "3", "4"]);
    h.dispatch_key_tokens("i e");
    assert_eq!(h.observe().visual_range.len(), 5);
    h.dispatch_key_tokens("v");
    assert_eq!(marks(&mut h, "rows"), 0);
}

#[test]
fn an_earlier_range_needs_both_of_its_ends() {
    let mut h = list();
    h.dispatch_key_tokens("g v");
    assert_eq!(h.observe().status_msg, "No earlier range here");
    h.dispatch_key_tokens("v j escape d d g v");
    assert_eq!(h.observe().status_msg, "No earlier range here");
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn clearing_marks_away_from_a_table_says_to_focus_a_row() {
    let mut h = list();
    h.dispatch_key_tokens("x");
    h.click_target("open");
    h.dispatch_key_tokens("escape");
    assert!(h.observe().overlay_stack.is_empty());
    h.dispatch_key_tokens("X");
    assert_eq!(h.observe().focused_id, "open");
    assert_eq!(h.observe().status_msg, "Focus a row first");
    assert_eq!(marks(&mut h, "rows"), 1);
}
