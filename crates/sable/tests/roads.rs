//! What an app asks for in a list ends the same by a key, from the palette or a
//! dialog, and on the way to another screen.
#![cfg(feature = "testkit")]

use std::rc::Rc;

use SableElement as El;
use sable::{
    prelude::*,
    testkit::{ShellTestHarness, draw_all_rows},
};

type Ctx = ShellCtx<&'static str, Msg>;

#[derive(Clone)]
enum Msg {
    Do(Rc<dyn Fn(&mut Ctx)>),
    Run,
    Log(String),
    Nothing,
}

fn act(run: impl Fn(&mut Ctx) + 'static) -> Msg {
    Msg::Do(Rc::new(run))
}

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

struct App {
    is_live: bool,
    rows: usize,
    run: fn(&mut Ctx),
    log: Vec<String>,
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
        keys.bind('r', "Run it", Msg::Run).unwrap();
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut Ctx) {
        match msg {
            Msg::Do(run) => run(ctx),
            Msg::Run => (self.run)(ctx),
            Msg::Log(line) => self.log.push(line),
            Msg::Nothing => {}
        }
    }
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if screen == "other" {
            return ui.action_button("elsewhere", "Elsewhere", None, Msg::Nothing);
        }
        let rows: Vec<_> = (0..self.rows).map(Row).collect();
        let spec = TableSpec::new("doc", vec![]);
        let options = TableOptions::default();
        let draw = |row: &Row, ui: &mut UiFrame<'_, Msg>| {
            let id = format!("link:{}", row.0);
            let log = Msg::Log(id.clone());
            let text = El::text(row.search_haystack() + &"\nmore".repeat(row.0 * 7 % 4));
            El::stack(vec![text, ui.action_button(id, "Link", None, log)])
        };
        let open = |row: &Row| Msg::Log(format!("row:{}", row.0));
        let list = if self.is_live {
            ui.live_list_with(&spec, &rows, options, draw, open).body
        } else {
            ui.list_with(&spec, &rows, options, draw, open)
        };
        let top = ui.action_button("top", "Top", None, Msg::Log("top".into()));
        El::fill_stack(vec![list, top])
    }
}

type Harness = ShellTestHarness<App>;

const ROADS: [&str; 9] = [
    "key",
    "range",
    "update",
    "palette",
    "dialog, close first",
    "dialog, close last",
    "under a dialog",
    "screen first",
    "screen last",
];

fn dialog(button: Msg) -> Msg {
    act(move |ctx| {
        let button = button.clone();
        let spec = CustomModalSpec::new("Go", Msg::Nothing, move |ui| {
            ui.action_button("go", "Go", None, button.clone())
        });
        ctx.open_modal(OverlayId::new("go"), spec, "go");
    })
}

fn take(h: &mut Harness, road: &str, run: fn(&mut Ctx)) {
    let close = |ctx: &mut Ctx| ctx.close_overlay(OverlayId::new("go"));
    match road {
        "key" => h.dispatch_key_tokens(", r"),
        "update" => h.dispatch_app_msg(Msg::Run),
        "range" => {
            if h.observe().focused_id.starts_with("doc:row") {
                h.dispatch_key_tokens("v");
            }
            h.dispatch_key_tokens(", r");
        }
        "palette" => {
            h.dispatch_key_tokens("space space");
            h.simulate_input("run it");
            h.dispatch_key_tokens("enter");
        }
        "dialog, close first" => {
            h.dispatch_app_msg(dialog(act(move |ctx| {
                close(ctx);
                run(ctx);
            })));
            h.dispatch_key_tokens("enter");
        }
        "dialog, close last" => {
            h.dispatch_app_msg(dialog(act(move |ctx| {
                run(ctx);
                close(ctx);
            })));
            h.dispatch_key_tokens("enter");
        }
        "under a dialog" => {
            h.dispatch_app_msg(dialog(Msg::Nothing));
            h.dispatch_app_msg(Msg::Run);
            h.dispatch_app_msg(Msg::Nothing);
            h.dispatch_key_tokens("escape");
        }
        "screen first" => {
            h.dispatch_app_msg(act(|ctx| ctx.switch_screen("other")));
            h.dispatch_app_msg(act(move |ctx| {
                ctx.switch_screen("list");
                run(ctx);
            }));
        }
        _ => {
            h.dispatch_app_msg(act(|ctx| ctx.switch_screen("other")));
            h.dispatch_app_msg(act(move |ctx| {
                run(ctx);
                ctx.switch_screen("list");
            }));
        }
    }
}

fn outcome(h: &mut Harness) -> String {
    let seen = h.observe();
    let focus = seen.focused_id.clone();
    let place = seen.target_bounds.get(&focus).map(|at| at.bounds.y as i32);
    let above = seen.table_scroll_status["doc"].remaining_above;
    h.dispatch_key_tokens("enter");
    let log = h.read_app(|app| app.log.clone());
    let errors = seen.invariant_errors;
    format!("{focus} at {place:?}, {above} above, enter {log:?} {errors:?}")
}

type Action = (&'static str, fn(&mut Ctx));

const ACTIONS: [Action; 16] = [
    ("reveal", |ctx| {
        ctx.reveal_row("doc", "60", ScrollAlign::Center)
    }),
    ("reveal last", |ctx| {
        ctx.reveal_row("doc", "119", ScrollAlign::Top)
    }),
    ("focus", |ctx| ctx.focus_control("doc:row:60")),
    ("focus link", |ctx| ctx.focus_control("link:60")),
    ("top", |ctx| ctx.scroll_to_top("doc")),
    ("end", |ctx| ctx.scroll_to_end("doc")),
    ("reveal, focus it", |ctx| {
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
        ctx.focus_control("doc:row:60");
    }),
    ("focus it, reveal", |ctx| {
        ctx.focus_control("doc:row:60");
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
    }),
    ("reveal, focus link", |ctx| {
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
        ctx.focus_control("link:60");
    }),
    ("focus link, reveal", |ctx| {
        ctx.focus_control("link:60");
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
    }),
    ("reveal, focus other", |ctx| {
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
        ctx.focus_control("doc:row:20");
    }),
    ("focus other, reveal", |ctx| {
        ctx.focus_control("doc:row:20");
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
    }),
    ("reveal, focus top", |ctx| {
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
        ctx.focus_control("top");
    }),
    ("focus top, reveal", |ctx| {
        ctx.focus_control("top");
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
    }),
    ("reveal, top", |ctx| {
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
        ctx.scroll_to_top("doc");
    }),
    ("end, reveal", |ctx| {
        ctx.scroll_to_end("doc");
        ctx.reveal_row("doc", "60", ScrollAlign::Center);
    }),
];

/// What each road leads to where it isn't what the key does.
fn differences(is_live: bool, from: &'static str) -> Vec<String> {
    let mut wrong = Vec::new();
    for (name, run) in ACTIONS {
        // On its way to the second place a key also moves the focus.
        let is_double = ["reveal, top", "end, reveal"].contains(&name);
        if is_double && !["top", "doc:row:119"].contains(&from) {
            continue;
        }
        let mut wanted = None;
        // A request for the focus counts for the dialog or screen that is open.
        let roads = ROADS.iter().filter(|road| {
            let is_later = ["dialog, close last", "under a dialog", "screen last"];
            // A dialog that closes shows all of the row below it.
            let is_cut = name == "top" && from == "link:3" && **road == "under a dialog";
            !is_cut && (!name.contains("focus") || !is_later.contains(road))
        });
        for (road, whole) in [(&"key", true)]
            .into_iter()
            .chain(roads.map(|road| (road, false)))
        {
            draw_all_rows(whole);
            let app = App {
                is_live,
                rows: 120,
                run,
                log: Vec::new(),
            };
            let mut h = ShellTestHarness::with_viewport(app, 700., 520.);
            h.dispatch_app_msg(act(move |ctx| ctx.focus_control(from)));
            take(&mut h, road, run);
            let is = outcome(&mut h);
            let wanted = wanted.get_or_insert_with(|| is.clone());
            if is != *wanted {
                wrong.push(format!(
                    "live {is_live}, {name} from {from}, {road}, whole {whole}:\n  {is}\n  {wanted}"
                ));
            }
        }
    }
    wrong
}

#[test]
fn every_road_leads_to_the_same_place() {
    let froms = ["link:3", "link:60", "doc:row:119", "top"];
    let starts = [false, true].map(|is_live| froms.map(|from| (is_live, from)));
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let runs = starts.as_flattened().iter();
        let runs = runs.map(|&(is_live, from)| scope.spawn(move || differences(is_live, from)));
        let runs: Vec<_> = runs.collect();
        runs.into_iter()
            .flat_map(|run| run.join().unwrap())
            .collect()
    });
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_text_that_was_read_there_before_does_not_hold_the_list() {
    draw_all_rows(false);
    let app = App {
        is_live: false,
        rows: 120,
        run: |_| {},
        log: Vec::new(),
    };
    let mut h = ShellTestHarness::with_viewport(app, 700., 520.);
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_app_msg(act(|ctx| ctx.switch_screen("other")));
    h.dispatch_app_msg(act(|ctx| {
        ctx.switch_screen("list");
        ctx.reveal_row("doc", "60", ScrollAlign::Top);
    }));
    assert_eq!(h.observe().focused_id, "doc:row:60");
    h.assert_target_visible("doc:row:60");
}
