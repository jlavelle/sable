#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Bag(usize);
impl ModalItem for Bag {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn search_haystack(&self) -> String {
        format!("Bag {}", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Rows,
    Bar,
    Report,
    Panes,
    Aside,
}

#[derive(Default)]
struct Counter {
    page: Page,
    bags: Vec<usize>,
    archived: Vec<Vec<String>>,
    picked: Vec<usize>,
    shown: bool,
}

#[derive(Clone)]
enum Msg {
    Bags(Vec<usize>),
    Archive(Vec<String>),
    ShowPart,
    Shown,
    List(Vec<usize>),
    Open(usize),
    Ask(&'static str, &'static str),
    Cover,
    Pick(usize),
    Nothing,
}

fn id(name: &str) -> OverlayId {
    OverlayId::new(name)
}

impl ModalApp for Counter {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "counter",
            slug: "counter",
            title: "Counter",
            has_sidebar: matches!(self.page, Page::Panes | Page::Aside),
            default_bottom_open: matches!(self.page, Page::Panes | Page::Aside),
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn on_delete_selected(&self, _: &'static str, keys: &[String]) -> Option<Msg> {
        Some(Msg::Archive(keys.to_vec()))
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Bags(bags) => self.bags = bags,
            Msg::Archive(keys) => self.archived.push(keys),
            Msg::ShowPart => ctx.align_region("part", ScrollAlign::Top),
            Msg::Shown => self.shown = true,
            Msg::List(bags) => {
                let bags: Vec<_> = bags.into_iter().map(Bag).collect();
                let list = PickerSpec::from_items(
                    "Bags",
                    "Search",
                    &bags,
                    |bag| Msg::Pick(bag.0),
                    Msg::Nothing,
                );
                ctx.replace_overlay(id("list"), OverlaySpec::Picker(list));
            }
            Msg::Open(bag) => ctx.replace_overlay(
                id("bag"),
                OverlaySpec::Drawer(DrawerSpec {
                    title: format!("Bag {bag}"),
                    active_tab: String::new(),
                    tabs: vec![],
                    fields: vec![],
                    body_text: None,
                    primary_action: Some(("Return".into(), Msg::Pick(bag))),
                    yank_payload: YankPayload::inline(bag.to_string()),
                    on_dismiss: Msg::Nothing,
                }),
            ),
            Msg::Ask(summary, confirm) => ctx.replace_overlay(
                id("ask"),
                OverlaySpec::Confirm(ConfirmSpec::new(
                    "Return the bag?",
                    summary,
                    confirm,
                    Msg::Pick(1),
                    Msg::Nothing,
                )),
            ),
            Msg::Cover => ctx.open_confirmation(
                id("cover"),
                ConfirmSpec::new(
                    "Close?",
                    "It is 22:00.",
                    "Close",
                    Msg::Nothing,
                    Msg::Nothing,
                ),
            ),
            Msg::Pick(bag) => self.picked.push(bag),
            Msg::Nothing => {}
        }
    }
    fn view_pane(
        &self,
        screen: Self::Screen,
        pane: PaneId,
        ui: &mut UiFrame<'_, Msg>,
    ) -> Option<El> {
        match pane {
            PaneId::Main => Some(self.view(screen, ui)),
            PaneId::Sidebar if self.page == Page::Aside => {
                Some(ui.action_button("left", "Left", None, Msg::Nothing))
            }
            PaneId::Bottom if self.page == Page::Aside => Some(El::text("Nothing to do")),
            PaneId::Sidebar | PaneId::Inspector
                if (self.page == Page::Panes && pane == PaneId::Sidebar)
                    || (self.page == Page::Aside && pane == PaneId::Inspector) =>
            {
                Some(El::stack(
                    (0..14)
                        .map(|i| {
                            ui.action_button(
                                format!("place:{i}"),
                                format!("Place {i}"),
                                None,
                                Msg::Nothing,
                            )
                        })
                        .collect(),
                ))
            }
            PaneId::Bottom if self.page == Page::Panes => {
                Some(ui.action_button("lower", "Lower", None, Msg::Nothing))
            }
            _ => None,
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        match self.page {
            Page::Rows => {
                let bags: Vec<_> = self.bags.iter().copied().map(Bag).collect();
                let spec = TableSpec::new(
                    "bags",
                    vec![TableColumn::new("bag", "Bag", Bag::search_haystack)],
                );
                let table = ui.table(&spec, &bags, |_| Msg::Nothing);
                El::padded_fill(El::fill_stack(vec![table]))
            }
            Page::Panes | Page::Aside => ui.action_button("upper", "Upper", None, Msg::Nothing),
            Page::Bar => {
                let commands = ["Show ticket", "Save PDF", "Print", "Share ticket"]
                    .map(|label| BarCommand::new(label.replace(' ', "-"), label, Msg::Nothing));
                El::padded_fill(El::fill_stack(vec![ui.command_bar("more", commands)]))
            }
            Page::Report => {
                let body = ui.scroll_area("report", |ui| {
                    let mut parts = vec![El::text("Before the trip. ".repeat(60))];
                    parts.push(ui.region("part", El::text("Platform change")));
                    parts.push(El::text("On the day. ".repeat(60)));
                    parts.push(ui.action_button("sign", "Sign", None, Msg::Nothing));
                    parts.push(El::text("After the trip. ".repeat(120)));
                    El::stack(parts)
                });
                let mut parts = vec![body];
                if !self.shown {
                    parts.insert(
                        0,
                        ui.action_button("show", "Show change", None, Msg::ShowPart),
                    );
                }
                El::padded_fill(El::fill_stack(parts))
            }
        }
    }
}

fn rows(bags: impl IntoIterator<Item = usize>) -> ShellTestHarness<Counter> {
    let app = Counter {
        bags: bags.into_iter().collect(),
        ..Default::default()
    };
    ShellTestHarness::with_viewport(app, 640., 420.)
}

fn page(page: Page, width: f32, height: f32) -> ShellTestHarness<Counter> {
    let app = Counter {
        page,
        ..Default::default()
    };
    ShellTestHarness::with_viewport(app, width, height)
}

#[test]
fn an_arrival_holds_a_table_scrolled_by_less_than_a_row() {
    for wheel in [-3., -12., -19.] {
        let mut h = rows(1..60);
        h.click_target("bags:row:4");
        let (x, y) = h.target_bounds("bags:row:4").center();
        h.scroll_at(x, y, 0., wheel);
        let before = h.target_bounds("bags:row:4");
        assert!(before.y < y);
        h.dispatch_app_msg(Msg::Bags((0..60).collect()));
        assert_eq!(h.target_bounds("bags:row:4"), before, "{wheel}");
    }
}

#[test]
fn marks_that_leave_and_return_cancel_a_pending_archive() {
    let mut h = rows(1..5);
    h.click_target("bags:row:2");
    h.dispatch_key_tokens("x k x d");
    h.dispatch_app_msg(Msg::Bags(vec![1, 3, 4]));
    h.dispatch_app_msg(Msg::Bags(vec![1, 2, 3, 4]));
    h.dispatch_key_tokens("d");
    h.read_app(|a| assert!(a.archived.is_empty(), "{:?}", a.archived));
    assert_eq!(h.observe().status_msg, "Target changed · command cancelled");
}

#[test]
fn a_search_counts_a_visible_match_before_naming_one_in_more() {
    let mut h = page(Page::Bar, 320., 360.);
    assert!(h.has_target("Show-ticket") && !h.has_target("Share-ticket"));
    h.dispatch_key_tokens("/ t i c k e t");
    assert_eq!(h.observe().focused_id, "Show-ticket");
    assert!(
        h.observe().status_msg.contains("1 match"),
        "{}",
        h.observe().status_msg
    );
}

#[test]
fn focus_stays_on_screen_when_a_reply_removes_the_button_that_showed_a_part() {
    let mut h = page(Page::Report, 320., 300.);
    h.click_target("show");
    h.assert_region_visible("part");
    h.dispatch_app_msg(Msg::Shown);
    assert_eq!(h.observe().focused_id, "sign");
    h.assert_target_visible("sign");
}

#[test]
fn a_filtered_picker_keeps_its_highlight_on_the_same_item() {
    let mut h = rows([]);
    h.dispatch_app_msg(Msg::List(vec![1, 20, 3, 21, 22]));
    h.dispatch_key_tokens("2 down");
    h.dispatch_app_msg(Msg::List(vec![5, 1, 20, 3, 21, 22]));
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.picked, [21]));
}

#[test]
fn a_picker_keeps_what_was_typed_when_its_items_change() {
    let mut h = rows([]);
    h.dispatch_app_msg(Msg::List(vec![1, 2, 3]));
    h.dispatch_key_tokens("3");
    h.dispatch_app_msg(Msg::List(vec![1, 2, 3, 4]));
    h.dispatch_key_tokens("ctrl-u 4 enter");
    h.read_app(|a| assert_eq!(a.picked, [4]));
    h.dispatch_app_msg(Msg::List((1..30).collect()));
    h.dispatch_key_tokens("2");
    h.dispatch_app_msg(Msg::List((1..30).collect()));
    h.dispatch_key_tokens("7 enter");
    h.read_app(|a| assert_eq!(a.picked, [4, 27]));
}

#[test]
fn a_highlight_pushed_down_a_long_picker_stays_in_view() {
    let mut h = rows([]);
    h.dispatch_app_msg(Msg::List((40..80).collect()));
    h.dispatch_key_tokens("down down");
    h.dispatch_app_msg(Msg::List((0..80).collect()));
    let shown = h.observe();
    let row = shown
        .target_bounds
        .iter()
        .find(|(id, _)| id.ends_with(":42"))
        .map(|(id, b)| (id.clone(), b.fully_visible));
    assert!(
        row.as_ref().is_some_and(|r| r.1),
        "{row:?} {:?}",
        shown.target_bounds.keys()
    );
}

#[test]
fn a_drawer_changed_under_a_dialog_does_not_take_a_pending_enter() {
    for (next, expected) in [(2, vec![]), (1, vec![1])] {
        let mut h = rows([]);
        h.dispatch_app_msg(Msg::Open(1));
        while h.observe().focused_id != "drawer:act:primary" {
            h.dispatch_key_tokens("tab");
        }
        h.dispatch_app_msg(Msg::Cover);
        h.dispatch_app_msg(Msg::Open(next));
        h.dispatch_key_tokens("escape enter");
        h.read_app(|a| assert_eq!(a.picked, expected));
    }
}

#[test]
fn a_decision_with_other_details_or_another_verb_returns_to_cancel() {
    for (summary, confirm, focus) in [
        ("To Maya", "Return", "confirm:accept"),
        ("To Eli", "Return", "confirm:cancel"),
        ("To Maya", "Destroy", "confirm:cancel"),
    ] {
        let mut h = rows([]);
        h.dispatch_app_msg(Msg::Ask("To Maya", "Return"));
        h.dispatch_key_tokens("l");
        assert_eq!(h.observe().focused_id, "confirm:accept");
        h.dispatch_app_msg(Msg::Ask(summary, confirm));
        assert_eq!(h.observe().focused_id, focus, "{summary} {confirm}");
    }
}

#[test]
fn a_count_left_in_one_range_does_not_move_the_next() {
    let mut h = rows(1..20);
    h.click_target("bags:row:2");
    h.dispatch_key_tokens("v 3");
    h.click_target("bags:row:5");
    h.dispatch_key_tokens("v j enter");
    assert_eq!(h.observe().focused_id, "bags:row:6");
    assert_eq!(h.observe().selection_counts["bags"], 2);
}

#[test]
fn a_pane_key_leads_to_the_pane_level_with_the_focused_button() {
    let mut h = page(Page::Panes, 1200., 800.);
    let regions = ["upper", "lower"].map(|id| h.target_bounds(id));
    for i in [0, 13] {
        let id = format!("place:{i}");
        let y = h.assert_target_visible(&id).center().1;
        h.click_target(&id);
        h.dispatch_key_tokens("ctrl-l");
        let expected = if y < regions[1].y { "upper" } else { "lower" };
        assert_eq!(h.observe().focused_id, expected, "{id} at {y} {regions:?}");
    }
    assert!(h.target_bounds("lower").y > 0.);
}

#[test]
fn a_pane_key_passes_a_pane_that_is_not_level_with_the_focused_button() {
    let mut h = page(Page::Aside, 1400., 800.);
    let id = "place:13";
    h.click_target(id);
    h.dispatch_key_tokens("ctrl-h");
    let (main, y) = (
        h.observe().target_bounds["upper"].bounds,
        h.target_bounds(id).y,
    );
    assert_eq!(h.observe().focused_id, "left", "{main:?} {y}");
}
