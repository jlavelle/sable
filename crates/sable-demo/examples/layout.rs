//! Keep the trip, directions and next action together as the window changes.
mod support;
#[cfg(test)]
#[path = "layout/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;

struct Trip {
    stacked: bool,
    step_free: bool,
    reminder: bool,
}

impl Default for Trip {
    fn default() -> Self {
        Self {
            stacked: false,
            step_free: true,
            reminder: false,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Stack,
    Route,
    Review,
    Set(bool),
    Dismiss,
}

impl Trip {
    fn times(&self, ui: &UiFrame<Msg>) -> El {
        let times = if self.stacked {
            let stop = |time: &str, name: &str, platform: &str, duration: &str| {
                El::row(vec![
                    El::column(
                        62.,
                        El::spaced_stack(
                            0.,
                            vec![El::typeset(Heading, time), El::typeset(Caption, duration)],
                        ),
                    ),
                    El::grow(El::spaced_stack(
                        2.,
                        vec![El::typeset(Label, name), El::typeset(Caption, platform)],
                    )),
                ])
            };
            El::spaced_stack(
                6.,
                vec![
                    stop("07:18", "Zürich HB", "Platform 8 · Sector C", "53 min"),
                    stop("08:11", "Basel SBB", "Platform 5", ""),
                ],
            )
        } else {
            let station = |name, time, platform, align| {
                let line = |role, text: &str| {
                    TypeStyle {
                        align,
                        ..TypeStyle::new(role)
                    }
                    .text(text)
                };
                El::grow(El::spaced_stack(
                    4.,
                    vec![
                        line(Label, name),
                        line(Heading, time),
                        line(Caption, platform),
                    ],
                ))
            };
            let center = |role, text: &str| {
                TypeStyle {
                    align: TypeAlign::Center,
                    ..TypeStyle::new(role)
                }
                .text(text)
            };
            El::row(vec![
                station(
                    "Zürich HB",
                    "07:18",
                    "Platform 8 · Sector C",
                    TypeAlign::Left,
                ),
                El::column(
                    46.,
                    El::spaced_stack(2., vec![center(Caption, "53 min"), center(Heading, "→")]),
                ),
                station("Basel SBB", "08:11", "Platform 5", TypeAlign::Right),
            ])
        };
        ui.region("times", El::surface(SurfaceRole::Card, El::padded(times)))
    }

    fn directions(&self, ui: &mut UiFrame<Msg>) -> El {
        let (route, estimate) = if self.step_free {
            (
                "Take the lift by the ticket office. Exit at sector C.",
                "Allow 8 minutes",
            )
        } else {
            ("Use the north stairs. Exit at sector C.", "Allow 4 minutes")
        };
        let compact = ui.viewport_height() < 425.;
        let label = if compact {
            "Step-free to platform 8"
        } else {
            "Step-free route"
        };
        let toggle = ui.toggle("lift", label, self.step_free, Msg::Route);
        let mut rows = Vec::new();
        if !compact {
            rows.push(El::typeset(Heading, "Getting to platform 8"));
        }
        rows.extend([
            El::spread(toggle, ui.region("estimate", El::typeset(Label, estimate))),
            ui.region("route", El::typeset(Body, route)),
        ]);
        let content = El::spaced_stack(4., rows);
        ui.region(
            "directions",
            El::surface(SurfaceRole::Sunken, El::padded(content)),
        )
    }
}

impl ModalApp for Trip {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "layout",
            slug: "layout",
            title: "Layout",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("lift")
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('s', "Stack or align times", Msg::Stack).unwrap();
        keys.bind('r', "Change route", Msg::Route).unwrap();
        keys
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Stack => {
                self.stacked = !self.stacked;
                ctx.reveal_region("journey", ScrollAlign::Top);
            }
            Msg::Route => {
                self.step_free = !self.step_free;
                ctx.reveal_region("directions", ScrollAlign::Top);
            }
            Msg::Review => {
                let (title, action) = if self.reminder {
                    ("Remove the 07:08 reminder?", "Remove")
                } else {
                    ("Remind me at 07:08?", "Set reminder")
                };
                ctx.push_overlay(
                    OverlayId::new("reminder"),
                    OverlaySpec::Confirm(ConfirmSpec::new(
                        title,
                        "IC 108 to Basel SBB leaves at 07:18.",
                        action,
                        Msg::Set(!self.reminder),
                        Msg::Dismiss,
                    )),
                );
            }
            Msg::Set(enabled) => self.reminder = enabled,
            Msg::Dismiss => {}
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let wide = ui.viewport_width() >= 680.;
        let short = ui.viewport_height() < 492.;
        let stack = ui.toggle("stack", "Stack times  (,s)", self.stacked, Msg::Stack);
        let header = if short {
            El::spread(El::typeset(Heading, "IC 108 to Basel"), stack)
        } else {
            El::spaced_stack(
                4.,
                vec![
                    El::spread(
                        El::typeset(Label, "My trips   /   Today   /   IC 108"),
                        stack,
                    ),
                    El::typeset(Title, "Zürich HB to Basel SBB"),
                ],
            )
        };
        let body = ui.scroll_area("trip", |ui| {
            let times = self.times(ui);
            let directions = self.directions(ui);
            let summary = if wide {
                El::grid(2, vec![times, directions])
            } else if ui.viewport_height() < 380. {
                // In a very shallow window the route has priority over the timetable.
                El::spaced_stack(8., vec![directions, times])
            } else {
                El::spaced_stack(if short { 8. } else { 12. }, vec![times, directions])
            };
            let advice = El::spaced_stack(
                6.,
                vec![
                    El::typeset(Heading, "On board"),
                    El::typeset(
                        Body,
                        "The quiet coach is at the front of the train. The dining car is between coaches 4 and 5.",
                    ),
                ],
            );
            El::spaced_stack(16., vec![ui.region("journey", summary), ui.region("coach", advice)])
        });
        let (detail, action) = if self.reminder {
            ("IC 108   ·   Reminder at 07:08", "Remove reminder")
        } else {
            ("IC 108   ·   07:18   ·   Platform 8", "Set reminder")
        };
        let footer = El::spread(
            El::grow(ui.region("summary", El::typeset(Label, detail))),
            ui.styled_action_button(
                "reminder",
                action,
                if self.reminder {
                    ButtonStyle::Secondary
                } else {
                    ButtonStyle::Primary
                },
                None,
                Msg::Review,
            ),
        );
        El::centered_fill(
            784.,
            El::padded_fill(El::fill_stack(vec![header, body, footer])),
        )
    }

    fn feedback_view(&self) -> &'static str {
        if self.stacked { "stacked" } else { "aligned" }
    }

    fn observe(&self) -> serde_json::Value {
        serde_json::json!({"stacked":self.stacked,"step_free":self.step_free,
            "minutes":if self.step_free {8} else {4},"reminder":self.reminder})
    }
}

fn main() {
    support::run(
        Trip {
            stacked: std::env::args().any(|arg| arg == "--stacked"),
            ..Trip::default()
        },
        "sable-layout",
    )
}
