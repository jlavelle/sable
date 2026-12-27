//! A key that waits for the next one, such as `,`, a count or `d`, and the
//! command palette and the `:` line, which wait for a whole command.
#![cfg(feature = "testkit")]

use std::{cell::Cell, rc::Rc};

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
        format!("Row {}.", self.0)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Kind {
    #[default]
    List,
    Live,
    /// A long page with a button at each end.
    Page,
}

#[derive(Default)]
struct App {
    kind: Kind,
    rows: Vec<Row>,
    log: Vec<String>,
    follows: Cell<bool>,
    /// Offers a command to close it.
    is_open: bool,
    has_no_links: bool,
}

type Ctx = ShellCtx<&'static str, Msg>;

type Change = dyn Fn(&mut App, &mut Ctx);

#[derive(Clone)]
enum Msg {
    Do(Rc<Change>),
    Log(String),
}

fn act(change: impl Fn(&mut App, &mut Ctx) + 'static) -> Msg {
    Msg::Do(Rc::new(change))
}

impl ModalApp for App {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        ["list", "other"]
            .map(|id| ScreenSpec {
                id,
                slug: id,
                title: id,
                has_sidebar: false,
                default_bottom_open: false,
            })
            .into()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('c', "Which 7", which()).unwrap();
        for (key, label, msg) in [
            ('b', "Leave", focus("top")),
            ('r', "Reply", act(|_, ctx| ctx.type_in_field("reply"))),
            ('d', "Ask", act(|_, ctx| ask(ctx))),
            ('s', "Other", act(|_, ctx| ctx.switch_screen("other"))),
            ('t', "Top", act(|_, ctx| ctx.scroll_to_top("page"))),
            ('e', "End", act(|_, ctx| ctx.scroll_to_end("page"))),
        ] {
            keys.bind(key, label, msg).unwrap();
        }
        if self.is_open {
            keys.bind('o', "Close", Msg::Log("closed".into())).unwrap();
        }
        keys
    }
    fn leader_keymap(&self) -> LeaderKeymap<Msg> {
        let mut keys = LeaderKeymap::new();
        keys.bind("x", "Everywhere 8", which()).unwrap();
        if self.is_open {
            keys.bind("o", "Close", Msg::Log("closed".into())).unwrap();
        }
        keys
    }
    fn ex_commands(&self) -> Vec<ExCommandSpec<Msg>> {
        vec![ExCommandSpec {
            command: "which",
            description: "Which",
            on_run: |line| (line == "which").then(which),
        }]
    }
    fn on_delete_selected(&self, _: &'static str, keys: &[String]) -> Option<Msg> {
        Some(Msg::Log(format!("delete {}", keys.join(" "))))
    }
    fn on_fold_row(&self, _: &'static str, key: &str, _: Fold) -> Option<Msg> {
        Some(Msg::Log(format!("fold {key}")))
    }
    fn update(&mut self, msg: Msg, ctx: &mut Ctx) {
        match msg {
            Msg::Do(change) => change(self, ctx),
            Msg::Log(line) => self.log.push(line),
        }
    }
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let mut button = |id: &str| ui.action_button(id, id, None, Msg::Log(id.into()));
        if screen == "other" {
            return button("elsewhere");
        }
        if self.kind == Kind::Page {
            return ui.scroll_area("page", |ui| {
                let [first, last] =
                    ["first", "last"].map(|id| ui.action_button(id, id, None, Msg::Log(id.into())));
                let part = ui.region("part", El::text("Part"));
                let text = || El::text("More\n".repeat(60));
                El::stack(vec![first, text(), part, text(), last])
            });
        }
        let top = button("top");
        let spec = TableSpec::new("doc", vec![]);
        let row = |row: &Row, ui: &mut UiFrame<'_, Msg>| {
            let id = row.0;
            let mut parts = vec![El::text(row.search_haystack())];
            if !self.has_no_links {
                parts.push(ui.action_button(
                    format!("link:{id}"),
                    "Link",
                    None,
                    Msg::Log(format!("link {id}")),
                ));
            }
            El::stack(parts)
        };
        let open = |row: &Row| Msg::Log(format!("open {}", row.0));
        let options = TableOptions::default();
        let list = if self.kind == Kind::Live {
            let log = ui.live_list_with(&spec, &self.rows, options, row, open);
            self.follows.set(log.following);
            log.body
        } else {
            ui.list_with(&spec, &self.rows, options, row, open)
        };
        let save = |text| Msg::Log(format!("reply {text}"));
        let reply = ui.vim_editor("reply", "").single_line(ui, "Reply", save);
        El::fill_stack(vec![top, list, reply])
    }
}

type Harness = ShellTestHarness<App>;

fn focus(id: impl Into<String>) -> Msg {
    let id = id.into();
    act(move |_, ctx| ctx.focus_control(id.clone()))
}

fn which() -> Msg {
    act(|app, ctx| {
        let row = ctx.current_row("doc").map(str::to_owned);
        app.log
            .push(row.map_or_else(|| ctx.focused_id().into(), |row| format!("on {row}")));
    })
}

fn ask(ctx: &mut Ctx) {
    let stay = Msg::Log("stay".into());
    let spec = CustomModalSpec::new("Sure?", stay, |ui| ui.dismiss_button("ok", "OK"));
    ctx.open_modal(OverlayId::new("sure"), spec, "ok");
}

fn open(kind: Kind, count: usize, id: &str) -> Harness {
    let app = App {
        kind,
        rows: (0..count).map(Row).collect(),
        ..App::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 700., 520.);
    h.dispatch_app_msg(focus(id));
    assert_eq!(h.observe().focused_id, id);
    h
}

fn log(h: &mut Harness) -> Vec<String> {
    h.read_app(|app| app.log.clone())
}

/// Where the user is: the focus, the mode, and the rows and buttons in view.
fn place(h: &mut Harness) -> String {
    let seen = h.observe();
    let shown = seen.target_bounds.iter().filter(|(_, b)| b.fully_visible);
    let shown: Vec<_> = shown
        .map(|(id, b)| (id, b.bounds.y.round() as i32))
        .collect();
    assert_eq!(seen.invariant_errors, Vec::<String>::new());
    format!(
        "{} {} {:?} {shown:?}",
        seen.focused_id, seen.mode_badge, seen.overlay_stack
    )
}

const GONE: &str = "Target changed · command cancelled";

/// What an update does while a key waits, and whether it takes the row away.
const UPDATES: [(&str, bool); 17] = [
    ("removed", true),
    ("removed, then the end", true),
    ("replaced", true),
    ("filtered", true),
    ("dialog", true),
    ("screen", true),
    ("filtered around it", false),
    ("added above", false),
    ("added below", false),
    ("reversed", false),
    ("top", false),
    ("end", false),
    ("reveal", false),
    ("focus", false),
    ("focus elsewhere", false),
    ("type", false),
    ("focus, then the end", false),
];

fn update(name: &'static str) -> Msg {
    act(move |app, ctx| match name {
        "removed" => app.rows.retain(|row| row.0 != 20),
        "removed, then the end" => {
            app.rows.retain(|row| row.0 != 20);
            ctx.scroll_to_end("doc");
        }
        "replaced" => app.rows = (1000..1025).map(Row).collect(),
        "filtered" => ctx.set_table_filter("doc", "Row 3"),
        "filtered around it" => ctx.set_table_filter("doc", "Row 2"),
        "added above" => drop(app.rows.splice(0..0, (1000..1005).map(Row))),
        "added below" => app.rows.extend((1000..1005).map(Row)),
        "reversed" => app.rows.reverse(),
        "top" => ctx.scroll_to_top("doc"),
        "end" => ctx.scroll_to_end("doc"),
        "reveal" => ctx.reveal_row("doc", "5", ScrollAlign::Top),
        "focus" => ctx.focus_control("doc:row:5"),
        "focus elsewhere" => ctx.focus_control("top"),
        "type" => ctx.type_in_field("reply"),
        "focus, then the end" => {
            ctx.focus_control("link:5");
            ctx.scroll_to_end("doc");
        }
        "dialog" => ask(ctx),
        "screen" => ctx.switch_screen("other"),
        _ => unreachable!(),
    })
}

/// One window for many cases, because a new one costs more than a case.
struct Shared {
    h: Harness,
    rows: Vec<Row>,
    row: usize,
    start: String,
}

impl Shared {
    fn new(kind: Kind, rows: Vec<Row>, row: usize) -> Self {
        let h = open(kind, 0, "top");
        let start = String::new();
        let mut shared = Self {
            h,
            rows,
            row,
            start,
        };
        shared.reset();
        shared.start = place(&mut shared.h);
        shared
    }

    fn reset(&mut self) {
        let (h, rows, row) = (&mut self.h, self.rows.clone(), self.row);
        let seen = h.observe();
        if seen.mode_badge == "INSERT" {
            h.dispatch_key_tokens("escape escape");
        }
        if seen.screen_id != "list" || !seen.overlay_stack.is_empty() {
            // Typing that lost its place waits for a pause.
            h.advance_time(std::time::Duration::from_secs(1));
        }
        h.dispatch_app_msg(act(move |app, ctx| {
            app.rows = rows.clone();
            app.log.clear();
            ctx.close_overlay(OverlayId::new("sure"));
            ctx.switch_screen("list");
            ctx.set_table_filter("doc", "");
            ctx.reveal_row("doc", row.to_string(), ScrollAlign::Center);
            ctx.focus_control(format!("doc:row:{row}"));
            ctx.set_status("");
        }));
        h.cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    }

    /// The window as it was at the start, with the focus on the row.
    fn again(&mut self) -> &mut Harness {
        self.reset();
        assert_eq!(place(&mut self.h), self.start);
        &mut self.h
    }
}

/// The palette and the line, which take a whole command.
const LONG: [&str; 3] = ["space space 7", "space space 8", ": w"];

/// The live list is short enough to be laid out whole, the other is not.
fn rows_of(kind: Kind) -> Vec<Row> {
    let few = (0..6).chain(17..26).map(Row);
    if kind == Kind::Live {
        few.collect()
    } else {
        (0..120).map(Row).collect()
    }
}

fn acts_on_its_row(kind: Kind, takes_row: bool) {
    let mut shared = Shared::new(kind, rows_of(kind), 20);
    let keys = [
        (",", "c", "on 20"),
        ("space m", "c", "on 20"),
        ("space", "x", "on 20"),
        ("d", "d", "delete 20"),
        ("z", "o", "fold 20"),
        ("y", "y", "Row 20."),
        ("3", "enter", "open 20"),
        ("3", "j", ""),
        ("g", "g", ""),
    ];
    let long = LONG.map(|first| (first, "enter", "on 20"));
    for (name, _) in UPDATES.into_iter().filter(|(_, takes)| *takes == takes_row) {
        for (first, second, wanted) in keys.into_iter().chain(long) {
            let covers = ["dialog", "screen"].contains(&name);
            let is_long = LONG.contains(&first);
            if is_long && (name == "dialog" || covers && first.starts_with(':')) {
                continue;
            }
            let case = format!("{kind:?} {name}: {first} {second}");
            let h = shared.again();
            h.dispatch_key_tokens(first);
            h.dispatch_app_msg(update(name));
            let before = place(h);
            if name == "screen" && is_long {
                // The change of screen first takes what is still typed.
                h.advance_time(std::time::Duration::from_secs(1));
            }
            h.dispatch_key_tokens(second);
            let did = log(h).into_iter().chain(h.clipboard_text());
            let did = did.collect::<Vec<_>>().concat();
            if takes_row {
                assert_eq!(did, "", "{case}");
                assert_eq!(h.observe().status_msg, GONE, "{case}");
                if name != "removed, then the end" && !is_long {
                    assert_eq!(place(h), before, "{case}");
                }
                continue;
            }
            assert_eq!(did.trim_end(), wanted, "{case}");
            let rows = h.read_app(|app| app.rows.iter().map(|row| row.0).collect::<Vec<_>>());
            let at = rows.iter().position(|id| *id == 20).unwrap();
            let shown: Vec<_> = if name == "filtered around it" {
                let of_two = |id: &&usize| id.to_string().starts_with('2');
                rows.iter().filter(of_two).copied().collect()
            } else {
                rows
            };
            let moved = match second {
                "j" if name == "filtered around it" => Some(shown[4]),
                "j" => Some(shown[at + 3]),
                "g" => Some(shown[0]),
                _ => None,
            };
            if let Some(row) = moved {
                assert_eq!(h.observe().focused_id, format!("doc:row:{row}"), "{case}");
            }
        }
    }
}

#[test]
fn the_next_key_acts_on_the_row_that_the_first_was_pressed_on() {
    acts_on_its_row(Kind::List, false);
}

#[test]
fn the_next_key_acts_on_its_row_in_a_live_list_too() {
    acts_on_its_row(Kind::Live, false);
}

#[test]
fn the_next_key_does_nothing_without_its_row() {
    acts_on_its_row(Kind::List, true);
}

#[test]
fn the_next_key_does_nothing_without_its_row_in_a_live_list_too() {
    acts_on_its_row(Kind::Live, true);
}

fn goes_on(kind: Kind, takes_row: bool) {
    let mut shared = Shared::new(kind, rows_of(kind), 20);
    for (name, _) in UPDATES.into_iter().filter(|(_, takes)| *takes == takes_row) {
        let h = shared.again();
        h.dispatch_app_msg(update(name));
        let wanted = place(h);
        // In a dialog, Escape belongs to the dialog.
        let covers = ["dialog", "screen"].contains(&name);
        for first in [
            ",",
            "3",
            "d",
            "g",
            "z",
            "f",
            "space",
            "space space",
            ":",
            ": w h",
        ] {
            if covers && ["f", "space space", ":", ": w h"].contains(&first) {
                continue;
            }
            // Under a layer, a filter keeps the focus near its old row.
            if name == "filtered" && first == "space space" {
                continue;
            }
            let h = shared.again();
            h.dispatch_key_tokens(first);
            h.dispatch_app_msg(update(name));
            h.dispatch_key_tokens(if covers { "j" } else { "escape" });
            assert_eq!(place(h), wanted, "{kind:?} {name}: {first}");
        }
        for (first, second) in [(",", "c"), (LONG[0], "enter"), (LONG[2], "enter")] {
            if takes_row {
                continue;
            }
            let h = shared.again();
            h.dispatch_key_tokens(first);
            h.dispatch_app_msg(update(name));
            h.dispatch_key_tokens(second);
            assert_eq!(place(h), wanted, "{kind:?} {name}: {first} {second}");
        }
    }
}

#[test]
fn what_waited_then_goes_on_as_if_no_key_had_been_pressed() {
    goes_on(Kind::List, false);
}

#[test]
fn what_waited_in_a_live_list_goes_on_too() {
    goes_on(Kind::Live, false);
}

#[test]
fn what_waited_goes_on_without_the_row() {
    goes_on(Kind::List, true);
}

#[test]
fn what_waited_in_a_live_list_goes_on_without_the_row() {
    goes_on(Kind::Live, true);
}

#[test]
fn a_command_that_needs_no_row_runs_without_it() {
    for (keys, screen, zoom, query) in [
        (
            "space space s w i t c h space t o space o enter",
            "other",
            100,
            "",
        ),
        ("space space z o o m space i enter", "list", 110, ""),
        (": o t h e r enter", "other", 100, ""),
        (
            ": f i l t e r space R o w space 3 enter",
            "list",
            100,
            "Row 3",
        ),
    ] {
        let (first, last) = keys.rsplit_once(' ').unwrap();
        let mut h = open(Kind::List, 120, "doc:row:20");
        h.dispatch_key_tokens(first);
        h.dispatch_app_msg(update("removed"));
        h.dispatch_key_tokens(last);
        let seen = h.observe();
        assert_eq!(
            (&*seen.screen_id, seen.zoom_percent),
            (screen, zoom),
            "{keys}"
        );
        assert_ne!(seen.status_msg, GONE, "{keys}");
        let shown = seen
            .table_scroll_status
            .get("doc")
            .map(|doc| doc.total_rows);
        let wanted = match (screen, query) {
            ("other", _) => None,
            (_, "") => Some(119),
            _ => Some(11),
        };
        assert_eq!(shown, wanted, "{keys}");
    }
}

#[test]
fn a_command_given_outside_the_list_is_not_held_to_a_row() {
    for first in [LONG[0], LONG[1], LONG[2], ","] {
        let mut h = open(Kind::List, 120, "top");
        h.dispatch_key_tokens(first);
        h.dispatch_app_msg(update("replaced"));
        h.dispatch_key_tokens(if first == "," { "c" } else { "enter" });
        assert_eq!(log(&mut h), ["top"], "{first}");
    }
}

#[test]
fn a_command_belongs_to_the_link_that_had_the_focus() {
    for first in [LONG[0], LONG[1], LONG[2], ","] {
        for link_goes in [false, true] {
            let mut h = open(Kind::List, 120, "link:20");
            h.dispatch_key_tokens(first);
            h.dispatch_app_msg(act(move |app, _| {
                app.has_no_links = link_goes;
                app.rows.retain(|row| row.0 != 5);
            }));
            h.dispatch_key_tokens(if first == "," { "c" } else { "enter" });
            let did: &[&str] = if link_goes { &[] } else { &["on 20"] };
            assert_eq!(log(&mut h), did, "{first} {link_goes}");
            assert_eq!(h.observe().status_msg == GONE, link_goes, "{first}");
        }
    }
}

#[test]
fn a_row_that_comes_back_is_not_the_one_that_was_meant() {
    for first in [LONG[0], LONG[2], ","] {
        let mut h = open(Kind::List, 120, "doc:row:20");
        h.dispatch_key_tokens(first);
        h.dispatch_app_msg(update("removed"));
        h.dispatch_app_msg(act(|app, _| app.rows.insert(20, Row(20))));
        h.dispatch_key_tokens(if first == "," { "c" } else { "enter" });
        assert_eq!(log(&mut h), Vec::<String>::new(), "{first}");
        assert_eq!(h.observe().status_msg, GONE, "{first}");
    }
}

#[test]
fn a_click_in_the_palette_is_held_to_the_row_too() {
    for (name, did) in [("removed", None), ("end", Some("on 20"))] {
        let mut h = open(Kind::List, 120, "doc:row:20");
        h.dispatch_key_tokens(LONG[0]);
        h.dispatch_app_msg(update(name));
        h.click_target("picker:option:local:c");
        assert_eq!(log(&mut h), Vec::from_iter(did), "{name}");
        assert_eq!(h.observe().status_msg == GONE, did.is_none(), "{name}");
        let row = if did.is_some() { 119 } else { 21 };
        assert_eq!(h.observe().focused_id, format!("doc:row:{row}"), "{name}");
    }
}

#[test]
fn what_the_command_asks_for_wins_over_what_waited() {
    for (key, focused) in [
        ("b", "top"),
        ("s", "elsewhere"),
        ("d", "ok"),
        ("r", "reply"),
    ] {
        let mut h = open(Kind::List, 300, "doc:row:20");
        h.dispatch_key_tokens(",");
        h.dispatch_app_msg(update("focus"));
        h.dispatch_key_tokens(key);
        assert_eq!(h.observe().focused_id, focused, "{key}");
    }
}

#[test]
fn the_focus_returns_to_the_row_of_a_control_that_went_away() {
    for kind in [Kind::List, Kind::Live] {
        for (id, count) in [("link:20", 26), ("link:100", 120), ("doc:row:100", 120)] {
            for (cover, back) in [
                ("dialog", "escape"),
                ("dialog", ""),
                ("space space", "escape"),
                (":", "escape"),
                ("screen", ""),
            ] {
                for row_goes in [true, false] {
                    let case = format!("{kind:?} {id} {cover} {back} {row_goes}");
                    let mut h = open(kind, count, id);
                    match cover {
                        "dialog" | "screen" => h.dispatch_app_msg(update(cover)),
                        keys => h.dispatch_key_tokens(keys),
                    }
                    let row = id.rsplit(':').next().unwrap().parse::<usize>().unwrap();
                    let returns = back.is_empty();
                    h.dispatch_app_msg(act(move |app, ctx| {
                        app.has_no_links = !row_goes;
                        app.rows.retain(|old| !row_goes || old.0 != row);
                        if returns {
                            ctx.close_overlay(OverlayId::new("sure"));
                            ctx.switch_screen("list");
                        }
                    }));
                    h.dispatch_key_tokens(back);
                    let row = row + usize::from(row_goes);
                    let id = format!("doc:row:{row}");
                    assert_eq!(h.observe().focused_id, id, "{case}");
                    h.assert_target_visible(&id);
                    h.dispatch_key_tokens("d d");
                    let did = log(&mut h);
                    assert_eq!(did.last(), Some(&format!("delete {row}")), "{case}");
                }
            }
        }
    }
}

#[test]
fn a_palette_that_the_app_closes_ends_the_wait() {
    for (name, wanted) in [("focus", "doc:row:5"), ("focus elsewhere", "top")] {
        let mut h = open(Kind::List, 120, "doc:row:20");
        h.dispatch_key_tokens("space space");
        h.dispatch_app_msg(update(name));
        h.dispatch_app_msg(act(|_, ctx| ctx.close_overlay(OverlayId::new("palette"))));
        assert_eq!(h.observe().focused_id, wanted, "{name}");
        h.dispatch_key_tokens("x");
        assert_eq!(h.observe().focused_id, wanted, "{name}");
    }
}

#[test]
fn a_field_that_opens_over_a_waiting_key_takes_what_is_typed_after_a_pause() {
    for first in [",", "3", "d", "space", "f"] {
        for (pause, name) in [(0, "ello"), (1, "hello"), (20, "hello")] {
            let mut h = open(Kind::List, 120, "doc:row:20");
            h.dispatch_key_tokens(first);
            h.dispatch_app_msg(act(|_, ctx| {
                let stay = Msg::Log("stay".into());
                let spec = CustomModalSpec::new("Name", stay, |ui| {
                    let save = |text| Msg::Log(format!("name {text}"));
                    ui.vim_editor("name", "").single_line(ui, "Name", save)
                });
                ctx.open_modal(OverlayId::new("name"), spec, "name");
                ctx.type_in_field("name");
            }));
            h.advance_time(std::time::Duration::from_secs(pause));
            h.dispatch_key_tokens("h e l l o escape escape");
            assert_eq!(log(&mut h), [format!("name {name}")], "{first} {pause}");
        }
    }
}

#[test]
fn a_command_that_the_app_retired_says_why() {
    for (first, second) in [
        (",", "o"),
        ("space", "o"),
        ("space space c l o s e", "enter"),
    ] {
        let mut h = open(Kind::List, 40, "doc:row:20");
        h.dispatch_app_msg(act(|app, _| app.is_open = true));
        h.dispatch_key_tokens(first);
        h.dispatch_app_msg(act(|app, ctx| {
            app.is_open = false;
            app.rows.retain(|row| row.0 != 20);
            ctx.expire_local_commands("Closed elsewhere");
        }));
        h.dispatch_key_tokens(second);
        assert_eq!(h.observe().status_msg, "Closed elsewhere", "{first}");
        assert_eq!(log(&mut h), Vec::<String>::new(), "{first}");
    }
}

#[test]
fn a_click_ends_the_wait() {
    for name in ["focus", "removed", "dialog"] {
        let mut h = open(Kind::List, 300, "doc:row:20");
        h.dispatch_key_tokens(",");
        h.dispatch_app_msg(update(name));
        let id = if name == "dialog" { "ok" } else { "top" };
        h.click_target(id);
        if name != "dialog" {
            assert_eq!(log(&mut h), ["top"], "{name}");
            assert_eq!(h.observe().focused_id, "top", "{name}");
        }
        h.dispatch_key_tokens(", b");
        assert_eq!(h.observe().focused_id, "top", "{name}");
    }
}

#[test]
fn a_page_does_not_move_under_a_key_that_waits() {
    for (from, ask) in [
        ("first", "end"),
        ("last", "top"),
        ("first", "align"),
        ("last", "align"),
        ("first", "reveal"),
        ("last", "reveal"),
    ] {
        let ask = act(move |_, ctx| match ask {
            "end" => ctx.scroll_to_end("page"),
            "top" => ctx.scroll_to_top("page"),
            "align" => ctx.align_region("part", ScrollAlign::Top),
            _ => ctx.reveal_region("part", ScrollAlign::Top),
        });
        let mut plain = open(Kind::Page, 0, from);
        plain.dispatch_app_msg(ask.clone());
        let wanted = place(&mut plain);
        for first in [",", "3", "f", ":"] {
            let mut h = open(Kind::Page, 0, from);
            h.dispatch_key_tokens(first);
            h.dispatch_app_msg(ask.clone());
            assert_eq!(h.observe().focused_id, from);
            h.dispatch_key_tokens(if first == "," { "c" } else { "escape" });
            if first == "," {
                assert_eq!(log(&mut h), [from]);
            }
            assert_eq!(place(&mut h), wanted, "{from} {first}");
        }
        // Its own command does move it.
        let (key, away) = if from == "last" {
            ("t", "first")
        } else {
            ("e", "last")
        };
        let mut h = open(Kind::Page, 0, from);
        h.dispatch_key_tokens(&format!(", {key}"));
        assert_eq!(h.observe().focused_id, away);
        h.assert_target_visible(away);
    }
}

fn goes_on_following(count: usize) {
    let mut shared = Shared::new(Kind::Live, (0..count).map(Row).collect(), count - 1);
    for new in [0, 1, 3] {
        for (first, second, follows) in [
            (",", "b", true),
            (",", "r", true),
            (",", "d", true),
            (",", "s", true),
            (",", "c", true),
            (",", "escape", true),
            ("f", "top", true),
            ("f", "reply", true),
            (":", "escape", true),
            ("space space", "escape", true),
            ("space space l e a v e", "enter", true),
            ("space space r e p l y", "enter", true),
            (LONG[2], "enter", true),
            ("space", "escape", true),
            ("3", "k", false),
            ("g", "g", false),
        ] {
            let case = format!("{count} {new}: {first} {second}");
            let h = shared.again();
            let add = |h: &mut Harness| {
                h.dispatch_app_msg(act(|app, _| {
                    let id = app.rows.len();
                    app.rows.push(Row(id));
                }));
            };
            h.dispatch_key_tokens(first);
            (0..new).for_each(|_| add(h));
            match second {
                "top" | "reply" => {
                    let label = h.observe().active_hints[second].clone();
                    for key in label.chars() {
                        h.dispatch_key_tokens(&key.to_string());
                    }
                }
                key => h.dispatch_key_tokens(key),
            }
            match h.observe().focused_id.as_str() {
                "reply" => {
                    assert_eq!(h.observe().mode_badge, "INSERT", "{case}");
                    h.dispatch_key_tokens("escape escape");
                }
                "ok" => h.dispatch_key_tokens("escape"),
                "elsewhere" => h.dispatch_app_msg(act(|_, ctx| ctx.switch_screen("list"))),
                _ => {}
            }
            for _ in 0..2 {
                add(h);
                assert_eq!(h.read_app(|app| app.follows.get()), follows, "{case}");
                let below = h.observe().table_scroll_status["doc"].remaining_below;
                assert_eq!(below == 0, follows, "{case}: {below}");
            }
        }
    }
}

#[test]
fn a_list_goes_on_following_after_a_key_that_waited() {
    goes_on_following(300);
}

#[test]
fn a_short_list_goes_on_following_too() {
    goes_on_following(12);
}
