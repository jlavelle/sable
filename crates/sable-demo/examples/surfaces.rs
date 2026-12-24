//! Inspect background roles, then compare the grouping of two related values.
#[path = "surfaces/anatomy.rs"]
mod anatomy;
mod support;
#[cfg(test)]
#[path = "surfaces/tests.rs"]
mod tests;

use SableElement as El;
use SurfaceRole::*;
use TextRole::*;
use sable::prelude::*;

const GROUPS: [(&str, &str); 3] = [("plain", "Plain"), ("tiles", "Tiles"), ("inset", "Inset")];
const WIDTH: f32 = 708.;

#[derive(Clone, Copy, Default)]
enum Group {
    Plain,
    #[default]
    Tiles,
    Inset,
}

impl Group {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "plain" => Some(Self::Plain),
            "tiles" => Some(Self::Tiles),
            "inset" => Some(Self::Inset),
            _ => None,
        }
    }

    fn roles(self) -> [SurfaceRole; 3] {
        match self {
            Self::Plain => [Pane, Pane, Pane],
            Self::Tiles => [Pane, Card, Card],
            Self::Inset => [Card, Deep, Raised],
        }
    }
}

#[derive(Default)]
struct Surfaces {
    grouping: bool,
    flat: bool,
    message: Option<String>,
    group: Group,
    layers: bool,
    sent: bool,
}

#[derive(Clone)]
enum Msg {
    View(String),
    Update(String),
    Fills,
    Dialog,
    Dismiss,
    Group(String),
    Cycle,
    Layers,
    Review,
    Send,
    Cancel,
    Reset,
}

impl Surfaces {
    fn message(&self) -> &str {
        self.message
            .as_deref()
            .unwrap_or("IC 108 now leaves from platform 8.")
    }

    fn role(&self, ui: &UiFrame<Msg>, role: SurfaceRole) -> El {
        let color = role.color(&ui.theme().colors);
        El::typeset(Caption, format!("{}   {color}", role.token()))
    }

    fn panel(&self, ui: &UiFrame<Msg>, board: bool, role: SurfaceRole) -> El {
        let compact = ui.viewport_width() < 540.;
        let (id, title, value, note) = if board {
            if self.sent {
                ("board", "Departure board", "Platform 8", "Updated at 07:12")
            } else {
                (
                    "board",
                    "Departure board",
                    "Platform 4",
                    "Showing since 06:48",
                )
            }
        } else {
            ("dispatch", "Dispatch", "Platform 8", "Confirmed at 07:10")
        };
        let mut lines = vec![
            El::typeset(Label, title),
            El::typeset(if compact { Heading } else { Title }, value),
            El::typeset(Caption, note),
        ];
        if self.layers {
            lines.push(self.role(ui, role));
        }
        ui.feedback_region(
            id,
            El::surface(role, El::padded(El::spaced_stack(4., lines))),
        )
    }

    fn workspace(&self, ui: &UiFrame<Msg>) -> El {
        let short = ui.viewport_height() < 500.;
        let title = El::typeset(
            if ui.viewport_width() < 540. {
                Heading
            } else {
                Title
            },
            "IC 108 to Basel SBB",
        );
        let badge = if self.sent {
            El::badge("Sent", SableTone::Success)
        } else {
            El::badge("Failed", SableTone::Danger)
        };
        let header = ui.feedback_region(
            "departure",
            El::spaced_stack(
                3.,
                vec![
                    El::spread(title, badge),
                    El::typeset(Label, "Zürich HB   ·   07:18   ·   Platform update"),
                ],
            ),
        );
        let [outer, board, dispatch] = self.group.roles();
        let pair = El::grid(
            2,
            vec![self.panel(ui, true, board), self.panel(ui, false, dispatch)],
        );
        let mut group = vec![pair];
        if self.layers {
            group.push(self.role(ui, outer));
        }
        let comparison = ui.feedback_region(
            "comparison",
            El::surface(outer, El::padded(El::stack(group))),
        );
        let mut log = vec![
            El::typeset(
                Label,
                if self.sent {
                    "07:12   ·   Delivery confirmed"
                } else {
                    "07:11   ·   Update rejected"
                },
            ),
            El::typeset(
                Body,
                if self.sent {
                    "Both concourse displays now show platform 8."
                } else {
                    "Platform was sent as text. The corrected update is ready for both displays."
                },
            ),
        ];
        if self.layers {
            log.push(self.role(ui, Sunken));
        }
        let history = ui.feedback_region(
            "delivery",
            El::surface(Sunken, El::padded(El::spaced_stack(4., log))),
        );
        let mut body = vec![header, comparison, history];
        if self.layers {
            let c = &ui.theme().colors;
            let dialog = [
                ("overlay", c.overlay),
                ("overlay_border", c.overlay_border),
                ("scrim", c.scrim),
                ("shadow_overlay", c.shadow_overlay),
            ];
            let details = El::grid(
                2,
                dialog
                    .into_iter()
                    .map(|(name, color)| El::typeset(Caption, format!("{name}   {color}")))
                    .collect(),
            );
            body.push(ui.feedback_region(
                "layers",
                El::stack(vec![
                    self.role(ui, Pane),
                    El::typeset(Label, "Confirmation dialog"),
                    details,
                ]),
            ));
        }
        if short || ui.viewport_width() < 540. {
            El::centered(
                WIDTH - 4.,
                El::padded(El::spaced_stack(if short { 8. } else { 14. }, body)),
            )
        } else {
            El::measure(WIDTH, El::spaced_stack(16., body))
        }
    }
}

impl ModalApp for Surfaces {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "surfaces",
            slug: "surfaces",
            title: "Surfaces",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(if self.grouping { "review" } else { "dialog" })
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        if self.grouping {
            keys.bind('p', "Cycle surface treatments", Msg::Cycle)
                .unwrap();
            keys.bind('i', "Inspect surface roles", Msg::Layers)
                .unwrap();
            if !self.sent {
                keys.bind_shared_for(SharedAction::Review, "change", Msg::Review)
                    .unwrap();
            }
        } else {
            keys.bind('f', "Toggle group backgrounds", Msg::Fills)
                .unwrap();
        }
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::View(key) => self.grouping = key == "grouping",
            Msg::Update(message) => {
                self.message = Some(message);
                ctx.reveal_region("editor", ScrollAlign::Top);
            }
            Msg::Fills => self.flat = !self.flat,
            Msg::Dialog => ctx.push_overlay(OverlayId::new("anatomy-dialog"), Self::dialog()),
            Msg::Dismiss => {}
            Msg::Group(key) => {
                if let Some(group) = Group::from_key(&key) {
                    self.group = group;
                }
            }
            Msg::Cycle => {
                self.group = match self.group {
                    Group::Plain => Group::Tiles,
                    Group::Tiles => Group::Inset,
                    Group::Inset => Group::Plain,
                };
            }
            Msg::Layers => self.layers = !self.layers,
            Msg::Review if !self.sent => ctx.push_overlay(
                OverlayId::new("dispatch"),
                OverlaySpec::Confirm(ConfirmSpec::new(
                    "Send platform 8 for IC 108?",
                    "Both concourse displays will change from platform 4 to platform 8 for the 07:18 train to Basel SBB.",
                    "Send update",
                    Msg::Send,
                    Msg::Cancel,
                )),
            ),
            Msg::Review => {}
            Msg::Send => {
                self.sent = true;
                ctx.scroll_to_top("workspace");
                ctx.set_status("IC 108 updated on both displays");
            }
            Msg::Cancel => ctx.set_status("Cancelled · Still on platform 4"),
            Msg::Reset => {
                self.sent = false;
                ctx.scroll_to_top("workspace");
                ctx.set_status("Reset to 07:11");
            }
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let nav = ui.segmented(
            "view",
            "View",
            if self.grouping { "grouping" } else { "anatomy" },
            &[("anatomy", "Anatomy"), ("grouping", "Grouping")],
            Msg::View,
        );
        if !self.grouping {
            return self.anatomy(El::centered(WIDTH - 24., nav), ui);
        }
        let group = El::spread(
            ui.segmented(
                "group",
                "Grouping",
                self.feedback_view(),
                &GROUPS,
                Msg::Group,
            ),
            El::typeset(Caption, "Cycle  (,p)"),
        );
        let header = if ui.viewport_width() >= 540. {
            El::row(vec![nav, El::grow(group)])
        } else {
            El::stack(vec![nav, group])
        };
        let workspace = ui.scroll_area("workspace", |ui| self.workspace(ui));
        let action = if self.sent {
            ui.action_button("review", "Start over", None, Msg::Reset)
        } else {
            ui.styled_action_button(
                "review",
                "Review change",
                ButtonStyle::Primary,
                None,
                Msg::Review,
            )
        };
        let footer = El::spread(
            ui.toggle("inspect", "Show layers  (,i)", self.layers, Msg::Layers),
            action,
        );
        El::padded_fill(El::fill_stack(vec![
            El::centered(WIDTH - 24., header),
            El::limited_height(if self.layers { 525. } else { 345. }, workspace),
            El::centered(WIDTH - 24., footer),
        ]))
    }
    fn feedback_view(&self) -> &'static str {
        if !self.grouping {
            return "anatomy";
        }
        match self.group {
            Group::Plain => "plain",
            Group::Tiles => "tiles",
            Group::Inset => "inset",
        }
    }
    fn observe(&self) -> serde_json::Value {
        serde_json::json!({
            "view":self.feedback_view(), "layers":self.layers, "fills":!self.flat,
            "sent":self.sent, "board":if self.sent {8} else {4}, "edited":self.message.is_some()
        })
    }
}

fn main() {
    let mut app = Surfaces::default();
    for flag in std::env::args().skip(1) {
        if let Some(group) = flag.strip_prefix("--").and_then(Group::from_key) {
            app.group = group;
            app.grouping = true;
        } else if flag == "--grouping" {
            app.grouping = true;
        } else if flag == "--layers" {
            app.grouping = true;
            app.layers = true;
        }
    }
    support::run(app, "sable-surfaces");
}
