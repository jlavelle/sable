#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Parcel(usize);
impl ModalItem for Parcel {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
    fn search_haystack(&self) -> String {
        format!("Parcel {}", self.0)
    }
}

#[derive(Default)]
struct Depot {
    did: Vec<String>,
    note: String,
    gone: Vec<String>,
    weighing: bool,
    peeks: bool,
    keeps_marks: bool,
    waiting: Option<usize>,
    is_busy: bool,
    news: Option<String>,
    title: Option<String>,
}

#[derive(Clone)]
enum Msg {
    Do(&'static str),
    Write(String),
    Open(usize),
    Peek(String),
    AskRemove(Vec<String>),
    Remove(Vec<String>),
    PutBack,
    Keep,
    Weighed,
    Waiting(Option<usize>),
    News(Option<&'static str>),
    Title(Option<&'static str>),
}

impl ModalApp for Depot {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        let screens = [
            ("arrivals", "Arrivals"),
            ("sent", "Sent parcels"),
            ("drivers", "Drivers on the road"),
            ("lost", "Lost"),
            ("returns", "Returns"),
        ];
        let shown = if self.is_busy { 5 } else { 3 };
        screens[..shown]
            .iter()
            .map(|&(id, title)| ScreenSpec {
                id,
                slug: id,
                title,
                has_sidebar: false,
                default_bottom_open: false,
            })
            .collect()
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('p', "Print the list", Msg::Do("print")).unwrap();
        keys
    }

    fn leader_keymap(&self) -> LeaderKeymap<Msg> {
        let mut keys = LeaderKeymap::new();
        keys.bind("n", "New parcel", Msg::Do("new")).unwrap();
        keys.bind("w o", "Open in a new window", Msg::Do("window"))
            .unwrap();
        keys.bind("a t", "Archive today's list", Msg::Do("archive"))
            .unwrap();
        if self.weighing {
            keys.bind("g", "Weigh parcel 3", Msg::Do("weigh")).unwrap();
        }
        keys
    }

    fn screen_count(&self, screen: Self::Screen) -> Option<usize> {
        self.waiting
            .filter(|_| self.is_busy || screen == "arrivals")
    }

    fn toolbar_text(&self) -> Option<String> {
        self.news.clone()
    }

    fn window_title(&self) -> Option<String> {
        self.title.clone()
    }

    fn on_delete_selected(&self, _: &'static str, keys: &[String]) -> Option<Msg> {
        Some(Msg::AskRemove(keys.to_vec()))
    }

    fn keeps_marks_on_delete(&self, _: &'static str) -> bool {
        self.keeps_marks
    }

    fn on_undo(&self) -> Option<Msg> {
        (!self.gone.is_empty()).then_some(Msg::PutBack)
    }

    fn on_open_row(&self, table: &'static str, key: &str) -> Option<(&'static str, Msg)> {
        (self.peeks && table == "parcels").then(|| ("peek", Msg::Peek(key.to_owned())))
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Do(what) => self.did.push(what.into()),
            Msg::Write(text) => self.note = text,
            Msg::Open(n) => self.did.push(format!("open {n}")),
            Msg::Peek(key) => self.did.push(format!("peek {key}")),
            Msg::AskRemove(keys) => ctx.open_confirmation(
                OverlayId::new("remove"),
                ConfirmSpec::new(
                    "Remove parcels?",
                    keys.join(", "),
                    "Remove",
                    Msg::Remove(keys),
                    Msg::Keep,
                ),
            ),
            Msg::Remove(keys) => {
                ctx.record_change();
                for key in &keys {
                    ctx.unmark("parcels", key);
                }
                self.did.push(format!("remove {}", keys.join(" ")));
                self.gone.extend(keys);
            }
            Msg::PutBack => {
                self.gone.pop();
            }
            Msg::Keep => {}
            Msg::Weighed => {
                self.weighing = false;
                ctx.expire_local_commands("Parcel 3 left the scale");
            }
            Msg::Waiting(n) => self.waiting = n,
            Msg::News(text) => self.news = text.map(str::to_owned),
            Msg::Title(text) => self.title = text.map(str::to_owned),
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let rows: Vec<_> = (1..=5)
            .filter(|n| !self.gone.contains(&n.to_string()))
            .map(Parcel)
            .collect();
        let name = TableColumn::new("name", "Name", Parcel::search_haystack);
        let table = ui.table(&TableSpec::new("parcels", vec![name]), &rows, |p| {
            Msg::Open(p.0)
        });
        El::fill_stack(vec![
            ui.vim_field("note", "Note", &self.note, false, Msg::Write),
            table,
        ])
    }
}

fn depot(app: Depot) -> ShellTestHarness<Depot> {
    let mut h = ShellTestHarness::with_viewport(app, 744., 520.);
    h.click_target("parcels:row:1");
    h.dispatch_key_tokens("escape");
    h.update_shell(|shell, _| shell.app.did.clear());
    h
}

fn did(h: &mut ShellTestHarness<Depot>) -> Vec<String> {
    h.update_shell(|shell, _| std::mem::take(&mut shell.app.did))
}

fn marks(h: &mut ShellTestHarness<Depot>) -> usize {
    h.observe().selection_counts["parcels"]
}

fn refusal(binds: &[(&str, &str)]) -> String {
    let mut keys = LeaderKeymap::new();
    for (key, label) in binds {
        if let Err(error) = keys.bind(key, *label, ()) {
            return error.to_string();
        }
    }
    panic!("accepted {binds:?}");
}

#[test]
fn app_keys_after_space_run_once_on_every_screen() {
    let mut h = depot(Depot::default());
    for screen in ["1", "2", "3"] {
        h.dispatch_key_tokens(&format!("space {screen}"));
        h.dispatch_key_tokens("space n");
        assert_eq!(did(&mut h), ["new"], "screen {screen}");
        h.dispatch_key_tokens("space w o");
        assert_eq!(did(&mut h), ["window"], "screen {screen}");
        h.dispatch_key_tokens("space a t");
        assert_eq!(did(&mut h), ["archive"], "screen {screen}");
        h.dispatch_key_tokens("n o");
        assert!(
            did(&mut h)
                .iter()
                .all(|what| what != "new" && what != "window")
        );
        h.assert_invariants(screen);
    }
}

#[test]
fn ctrl_or_alt_after_space_closes_the_menu() {
    let mut h = depot(Depot::default());
    for keys in ["space ctrl-n", "space alt-n", "space w ctrl-o"] {
        h.dispatch_key_tokens(keys);
        assert!(did(&mut h).is_empty(), "{keys}");
        h.dispatch_key_tokens("j");
        assert_eq!(h.observe().focused_id, "parcels:row:2", "{keys}");
        h.dispatch_key_tokens("k");
    }
}

#[test]
fn app_keys_are_listed_where_sables_own_are() {
    let mut h = depot(Depot::default());
    h.dispatch_key_tokens("space 2 space");
    let menu = h.observe().leader_menu.unwrap();
    assert_eq!(menu["n"], "New parcel");
    assert_eq!(menu["w"], "window/split");
    h.dispatch_key_tokens("w");
    let menu = h.observe().leader_menu.unwrap();
    assert_eq!(menu["o"], "Open in a new window");
    assert_eq!(menu["m"], "Maximize pane");
    h.dispatch_key_tokens("escape");
    assert!(h.observe().leader_menu.is_none());

    let help = h.leader_help();
    for (keys, label) in [("SPC n", "New parcel"), ("SPC w o", "Open in a new window")] {
        assert!(help.contains(&(keys.into(), label.into())), "{help:?}");
    }

    h.dispatch_key_tokens("space space");
    h.simulate_input("new window");
    h.dispatch_key_tokens("enter");
    assert_eq!(did(&mut h), ["window"]);

    h.dispatch_key_tokens("space space");
    h.simulate_input("lead");
    h.dispatch_key_tokens("enter");
    assert!(did(&mut h).is_empty());
}

#[test]
fn a_dialog_and_a_text_field_keep_the_app_keys_away() {
    let mut h = depot(Depot::default());
    h.dispatch_key_tokens("x d d");
    assert_eq!(h.observe().overlay_stack, ["remove"]);
    h.dispatch_key_tokens("space");
    assert!(!h.observe().leader_menu.unwrap().contains_key("n"));
    h.dispatch_key_tokens("n");
    assert!(did(&mut h).is_empty());
    h.dispatch_key_tokens("escape");

    h.click_target("note");
    h.simulate_input("van n");
    h.dispatch_key_tokens("space n escape");
    assert!(did(&mut h).is_empty());
    h.dispatch_key_tokens("escape");
    assert_eq!(h.read_app(|a| a.note.clone()), "van n n");
}

#[test]
fn a_command_that_ended_while_its_menu_was_open_does_not_run() {
    let mut h = depot(Depot {
        weighing: true,
        ..Depot::default()
    });
    h.dispatch_key_tokens("space");
    h.dispatch_app_msg(Msg::Weighed);
    assert!(!h.observe().leader_menu.unwrap().contains_key("g"));
    h.dispatch_key_tokens("g");
    assert!(did(&mut h).is_empty());
    assert_eq!(h.observe().status_msg, "Parcel 3 left the scale");
}

#[test]
fn clashing_app_keys_are_refused_by_name() {
    for (binds, named) in [
        (
            vec![("1", "First")],
            ["`SPC 1`", "`SPC 1` (Switch to Screen 1)"],
        ),
        (
            vec![("w", "Window")],
            ["`SPC w`", "`SPC w h` (Focus pane left)"],
        ),
        (
            vec![("t t x", "Tally")],
            ["`SPC t t x`", "`SPC t t` (Toggle dark/light theme)"],
        ),
        (
            vec![("m", "Mail")],
            ["`SPC m`", "`SPC m` (Commands of this screen)"],
        ),
        (
            vec![("n", "New"), ("n", "Next")],
            ["`SPC n`", "`SPC n` (New)"],
        ),
        (
            vec![("g o", "Go"), ("g", "Gather")],
            ["`SPC g`", "`SPC g o` (Go)"],
        ),
        (vec![("wo", "Window")], ["\"wo\"", "\"w o\""]),
    ] {
        let error = refusal(&binds);
        for name in named {
            assert!(error.contains(name), "{name} is not in {error}");
        }
    }
}

#[test]
fn o_can_do_something_else_than_enter() {
    let mut h = depot(Depot {
        peeks: true,
        ..Depot::default()
    });
    h.dispatch_key_tokens("j o");
    assert_eq!(did(&mut h), ["peek 2"]);
    h.dispatch_key_tokens("enter");
    assert_eq!(did(&mut h), ["open 2"]);
    assert!(
        h.observe()
            .status_msg
            .contains("Enter open · x mark · o peek")
    );

    let mut h = depot(Depot::default());
    h.dispatch_key_tokens("o enter");
    assert_eq!(did(&mut h), ["open 1", "open 1"]);
    assert!(h.observe().status_msg.contains("Enter or o open"));
}

#[test]
fn cancelling_a_removal_keeps_the_marks() {
    let mut h = depot(Depot {
        keeps_marks: true,
        ..Depot::default()
    });
    h.dispatch_key_tokens("x j x j x");
    h.dispatch_key_tokens("d d escape");
    assert_eq!(marks(&mut h), 3);
    assert!(did(&mut h).is_empty());
    h.dispatch_key_tokens("d d");
    h.click_target("confirm:accept");
    assert_eq!(did(&mut h), ["remove 1 2 3"]);
    assert_eq!(marks(&mut h), 0);

    let mut h = depot(Depot::default());
    h.dispatch_key_tokens("x j x d d escape");
    assert_eq!(marks(&mut h), 0);
}

#[test]
fn undo_after_a_cancelled_removal_takes_back_the_mark() {
    for cancelled in ["x d d escape", "x v j d escape"] {
        let mut h = depot(Depot {
            keeps_marks: true,
            ..Depot::default()
        });
        h.dispatch_key_tokens("d d");
        h.click_target("confirm:accept");
        assert_eq!(h.read_app(|a| a.gone.clone()), ["1"]);
        h.click_target("parcels:row:2");
        h.dispatch_key_tokens(cancelled);
        assert!(h.observe().overlay_stack.is_empty());
        assert_eq!(marks(&mut h), 1);
        h.dispatch_key_tokens("u");
        assert_eq!(marks(&mut h), 0, "{cancelled}");
        assert_eq!(h.read_app(|a| a.gone.clone()), ["1"]);
        h.dispatch_key_tokens("u");
        assert!(h.read_app(|a| a.gone.is_empty()));
    }
}

#[test]
fn counts_on_every_tab_never_cover_a_tab_or_a_button() {
    let tabs = ["arrivals", "sent", "drivers", "lost", "returns"];
    let mut hidden = 0;
    let mut shown = 0;
    for waiting in [4, 22, 1204] {
        for width in (320..=1200).step_by(40) {
            let app = Depot {
                waiting: Some(waiting),
                is_busy: true,
                ..Depot::default()
            };
            let mut h = ShellTestHarness::with_viewport(app, width as f32, 400.);
            let at = format!("{waiting} at {width}");
            let regions = h.observe().regions;
            let mut end = 0.;
            for tab in tabs {
                let bounds = h.assert_target_visible(&format!("nav:screen:{tab}"));
                assert!(bounds.x >= end, "{tab} is covered, {at}");
                end = bounds.x + bounds.w;
                let name = format!("count:{tab}");
                if regions.contains_key(&name) {
                    let count = h.assert_region_visible(&name);
                    assert_eq!(bounds.intersection(count), Some(count), "{tab}, {at}");
                    shown += 1;
                } else {
                    hidden += 1;
                }
            }
            assert!(h.assert_target_visible("nav:btn:palette").x >= end, "{at}");
            h.assert_target_visible("nav:btn:help");
        }
    }
    assert!(
        hidden > 0 && shown > hidden,
        "{shown} shown, {hidden} hidden"
    );
}

#[test]
fn the_top_bar_shows_a_count_and_a_text_only_while_the_app_gives_them() {
    let mut h = depot(Depot::default());
    let regions = |h: &mut ShellTestHarness<Depot>| -> Vec<String> {
        h.observe().regions.into_keys().collect()
    };
    assert!(regions(&mut h).is_empty());
    let tab = h.target_bounds("nav:screen:arrivals");

    h.dispatch_app_msg(Msg::Waiting(Some(4)));
    h.dispatch_app_msg(Msg::News(Some("Van 2 is late")));
    assert_eq!(h.region_text("count:arrivals"), "4");
    assert_eq!(h.region_text("toolbar"), "Van 2 is late");
    let count = h.assert_region_visible("count:arrivals");
    let text = h.assert_region_visible("toolbar");
    assert!(h.target_bounds("nav:screen:arrivals").intersection(count) == Some(count));
    for id in ["nav:screen:drivers", "nav:btn:palette", "nav:btn:help"] {
        let button = h.assert_target_visible(id);
        assert!(button.intersection(text).is_none(), "{id} covers the text");
    }

    h.dispatch_app_msg(Msg::Waiting(Some(12)));
    h.dispatch_app_msg(Msg::News(Some("Van 2 arrived")));
    assert_eq!(h.region_text("count:arrivals"), "12");
    assert_eq!(h.region_text("toolbar"), "Van 2 arrived");
    h.dispatch_app_msg(Msg::Waiting(None));
    h.dispatch_app_msg(Msg::News(None));
    assert!(regions(&mut h).is_empty());
    assert_eq!(h.target_bounds("nav:screen:arrivals"), tab);
}

#[test]
fn a_new_count_does_not_cancel_a_press_on_its_tab() {
    let mut h = depot(Depot::default());
    h.dispatch_app_msg(Msg::Waiting(Some(4)));
    h.dispatch_key_tokens("space 2");
    let (x, y) = h.target_bounds("nav:screen:arrivals").center();
    h.press_at(x, y);
    h.dispatch_app_msg(Msg::Waiting(Some(5)));
    h.release_at(x, y);
    assert_eq!(h.observe().screen_id, "arrivals");
}

#[test]
fn a_long_top_bar_text_leaves_the_tabs_and_buttons_in_reach() {
    for width in [320., 400., 744., 1440.] {
        let mut h = ShellTestHarness::with_viewport(
            Depot {
                waiting: Some(1204),
                news: Some("Van 2 is late because the bridge at Muttenz is closed".into()),
                ..Depot::default()
            },
            width,
            400.,
        );
        for id in [
            "nav:screen:arrivals",
            "nav:screen:sent",
            "nav:screen:drivers",
            "nav:btn:palette",
            "nav:btn:theme",
            "nav:btn:help",
        ] {
            h.assert_target_visible(id);
        }
        h.assert_invariants("long text");
    }
}

#[test]
fn the_window_title_follows_the_app() {
    let mut h = depot(Depot::default());
    let first = h.window_title();
    h.dispatch_app_msg(Msg::Title(Some("4 waiting")));
    assert_eq!(h.window_title().as_deref(), Some("4 waiting"));
    h.dispatch_app_msg(Msg::Title(Some("3 waiting")));
    assert_eq!(h.window_title().as_deref(), Some("3 waiting"));
    h.dispatch_app_msg(Msg::Title(None));
    assert_eq!(
        h.window_title().unwrap_or_default(),
        first.unwrap_or_default()
    );
}
