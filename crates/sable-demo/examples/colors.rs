//! See status and interaction cues together, then inspect the colors that paint them.
#[path = "colors/palette.rs"]
mod palette;
mod support;
#[cfg(test)]
#[path = "colors/tests.rs"]
mod tests;
#[path = "colors/updates.rs"]
mod updates;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;

const VIEWS: [(&str, &str); 3] = [
    ("updates", "Updates"),
    ("roles", "Roles"),
    ("contrast", "Contrast"),
];
const BASES: [(&str, &str); 6] = [
    ("pane", "Pane"),
    ("card", "Card"),
    ("raised", "Raised"),
    ("marked", "Marked"),
    ("range", "Range"),
    ("failure", "Failure"),
];
const EMPHASIS: [&str; 3] = ["A · Status", "B · Selection", "C · Failure"];
const WIDTH: f32 = 790.;

#[derive(Default)]
struct Colors {
    view: usize,
    open: usize,
    dots: bool,
    emphasis: usize,
    base: usize,
    focus: bool,
}

#[derive(Clone)]
enum Msg {
    View(String),
    Open(usize),
    Dots,
    Emphasis,
    ClearFilter,
    Base(String),
    Focus,
    Copy(String),
}

impl ModalApp for Colors {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "colors",
            slug: "colors",
            title: "Colors",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(["updates:row:ic109", "view:roles", "view:contrast"][self.view])
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        match self.feedback_view() {
            "updates" => {
                keys.bind(
                    'p',
                    "Cycle status, selection and failure emphasis",
                    Msg::Emphasis,
                )
                .unwrap();
                keys.bind('s', "Compare badges with status dots", Msg::Dots)
                    .unwrap();
            }
            "contrast" => {
                keys.bind('f', "Toggle the focus tint", Msg::Focus).unwrap();
            }
            _ => {}
        }
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::View(view) => {
                if let Some(i) = VIEWS.iter().position(|(name, _)| *name == view) {
                    self.view = i;
                }
            }
            Msg::ClearFilter => ctx.set_table_filter("updates", ""),
            Msg::Open(row) => self.open = row,
            Msg::Emphasis => self.emphasis = (self.emphasis + 1) % EMPHASIS.len(),
            Msg::Dots => self.dots = !self.dots,
            Msg::Base(key) => {
                if let Some(i) = BASES.iter().position(|(name, _)| *name == key) {
                    self.base = i;
                }
            }
            Msg::Focus => self.focus = !self.focus,
            Msg::Copy(text) => {
                ctx.yank(YankPayload::line(text));
                ctx.set_status("Copied theme colors");
            }
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let view = self.feedback_view();
        let controls = ui.segmented("view", "View", view, &VIEWS, Msg::View);
        let mut stack = vec![El::centered(WIDTH - 24., controls)];
        if view == "updates" {
            stack.push(self.updates(ui));
        } else {
            let (header, samples) = if view == "roles" {
                self.roles(ui)
            } else {
                self.contrast(ui)
            };
            stack.push(El::centered(WIDTH - 24., header));
            stack.push(ui.scroll_area(view, |_| El::measure(WIDTH, samples)));
        }
        El::padded_fill(El::fill_stack(stack))
    }
    fn feedback_view(&self) -> &'static str {
        VIEWS[self.view].0
    }
    fn observe(&self) -> serde_json::Value {
        serde_json::json!({"view":self.feedback_view(), "open":updates::TRAINS[self.open].id, "dots":self.dots, "emphasis":self.emphasis, "base":BASES[self.base].0, "focus_fill":self.focus})
    }
}

fn main() {
    let mut app = Colors::default();
    for flag in std::env::args().skip(1) {
        if let Some(view) = VIEWS.iter().position(|(id, _)| flag == format!("--{id}")) {
            app.view = view;
        }
    }
    support::run(app, "sable-colors");
}
