//! Six ways to inspect a departure notice. Every view keeps its own scroll position.
mod support;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;

#[path = "typography/samples.rs"]
mod samples;
use samples::*;

#[cfg(test)]
#[path = "typography/tests.rs"]
mod tests;
#[path = "typography/views.rs"]
mod views;

const VIEWS: [(&str, &str); 6] = [
    ("article", "Article"),
    ("scale", "Type scale"),
    ("fit", "Overflow"),
    ("inline", "Inline"),
    ("unicode", "Unicode"),
    ("layout", "Layout"),
];

#[derive(Default)]
struct Typography {
    view: usize,
    show_fonts: bool,
    same_words: bool,
    wrap_scripts: bool,
    compact: bool,
    file: usize,
    expanded: bool,
    wrap: bool,
    details: bool,
    updated: bool,
    narrow: bool,
}

#[derive(Clone)]
enum Msg {
    View(String),
    Fonts,
    SameWords,
    WrapScripts,
    Spacing,
    File(usize),
    Expand,
    Wrap,
    Details,
    Update,
    Measure,
}

fn text(role: TextRole, s: impl Into<String>) -> El {
    TypeStyle::new(role).text(s)
}

impl ModalApp for Typography {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "typography",
            slug: "typography",
            title: "Typography",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(
            [
                "view:article",
                "view:scale",
                "view:fit",
                "view:inline",
                "view:unicode",
                "view:layout",
            ][self.view],
        )
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut km = LocalKeymap::new();
        match self.feedback_view() {
            "scale" => {
                km.bind('f', "Toggle font details", Msg::Fonts).unwrap();
                km.bind('t', "Compare roles using the same words", Msg::SameWords)
                    .unwrap();
            }
            "unicode" => {
                km.bind('f', "Toggle font details", Msg::Fonts).unwrap();
                km.bind_shared(SharedAction::Narrow, Msg::WrapScripts)
                    .unwrap();
            }
            "fit" => {
                km.bind('d', "Switch departure", Msg::File(1 - self.file))
                    .unwrap();
                km.bind('r', "Reveal or collapse full filename", Msg::Expand)
                    .unwrap();
                km.bind_shared(SharedAction::Wrap, Msg::Wrap).unwrap();
            }
            "inline" => {
                km.bind('o', "Open or close platform details", Msg::Details)
                    .unwrap();
            }
            "layout" => {
                km.bind('u', "Update departures", Msg::Update).unwrap();
                km.bind_shared(SharedAction::Narrow, Msg::Measure).unwrap();
                km.bind('p', "Change paragraph and heading spacing", Msg::Spacing)
                    .unwrap();
            }
            _ => {}
        }
        km
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::View(view) => {
                if let Some(index) = VIEWS.iter().position(|(id, _)| *id == view) {
                    self.view = index;
                }
            }
            Msg::Fonts => self.show_fonts = !self.show_fonts,
            Msg::SameWords => self.same_words = !self.same_words,
            Msg::WrapScripts => self.wrap_scripts = !self.wrap_scripts,
            Msg::Spacing => {
                self.compact = !self.compact;
                ctx.reveal_region("spacing-example", ScrollAlign::Top);
            }
            Msg::File(index) => {
                self.file = index;
                self.expanded = false;
                ctx.reveal_region("filename", ScrollAlign::Top);
            }
            Msg::Expand => {
                self.expanded = !self.expanded;
                ctx.reveal_region("filename", ScrollAlign::Bottom);
            }
            Msg::Wrap => {
                self.wrap = !self.wrap;
                ctx.reveal_region("long-source", ScrollAlign::Top);
            }
            Msg::Details => {
                self.details = !self.details;
                ctx.reveal_region("directions", ScrollAlign::Bottom);
            }
            Msg::Update => {
                self.updated = !self.updated;
                ctx.reveal_region("proportional", ScrollAlign::Top);
            }
            Msg::Measure => {
                self.narrow = !self.narrow;
                ctx.reveal_region("normal-leading", ScrollAlign::Top);
            }
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let active = self.feedback_view();
        let width = ui.viewport_width();
        let nav = if width >= 590. {
            ui.segmented("view", "View", active, &VIEWS, Msg::View)
        } else {
            El::stack(vec![
                ui.segmented("view", "View", active, &VIEWS[..3], Msg::View),
                ui.segmented("view", "View", active, &VIEWS[3..], Msg::View),
            ])
        };
        let body = ui.scroll_area(active, |ui| {
            let content = match active {
                "article" => self.article(ui),
                "scale" => self.scale(ui),
                "fit" => self.fit(ui),
                "inline" => self.inline(ui),
                "unicode" => self.unicode(ui),
                "layout" => self.layout(ui),
                _ => unreachable!(),
            };
            El::reading_column(content)
        });
        El::padded_fill(El::fill_stack(vec![El::centered(656., nav), body]))
    }
    fn feedback_view(&self) -> &'static str {
        VIEWS[self.view].0
    }
    fn observe(&self) -> serde_json::Value {
        serde_json::json!({
            "view": self.feedback_view(),
            "show_scale": self.view == 1,
            "fonts": self.show_fonts,
            "same_words": self.same_words,
            "wrap_scripts": self.wrap_scripts,
            "compact": self.compact,
            "file": self.file,
            "expanded": self.expanded,
            "wrap": self.wrap,
            "details": self.details,
            "updated": self.updated,
            "narrow": self.narrow,
        })
    }
}

fn main() {
    let mut app = Typography::default();
    for arg in std::env::args() {
        if let Some(i) = VIEWS.iter().position(|(id, _)| arg == format!("--{id}")) {
            app.view = i;
        }
    }
    support::run(app, "sable-typography");
}
