//! Keep one ordered command list as buttons move between a strip and a menu.
mod support;
#[cfg(test)]
#[path = "adaptive-commands/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;

const TRIP: &str = "14 May · IC 108 · Zürich HB 07:18 → Basel SBB 08:11";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Msg {
    Show,
    Pdf,
    Share,
    Print,
    Reminder,
    Refund,
    Confirm,
    Reset,
    Close,
}

struct Command {
    key: char,
    id: &'static str,
    label: &'static str,
    msg: Msg,
    style: ButtonStyle,
}

#[derive(Default)]
struct Ticket {
    prints: usize,
    copies: usize,
    alarm: bool,
    refunded: bool,
    receipt: Option<String>,
}

impl Ticket {
    fn commands(&self) -> Vec<Command> {
        use ButtonStyle::*;
        let button = |key, id, label, msg, style| Command {
            key,
            id,
            label,
            msg,
            style,
        };
        if self.refunded {
            return vec![button('r', "reset", "Start over", Msg::Reset, Secondary)];
        }
        vec![
            button('s', "show", "Show ticket", Msg::Show, Primary),
            button('d', "pdf", "Save PDF", Msg::Pdf, Secondary),
            button('h', "share", "Share", Msg::Share, Secondary),
            button('p', "print", "Print", Msg::Print, Secondary),
            button(
                'a',
                "reminder",
                if self.alarm {
                    "Remove reminder"
                } else {
                    "Add reminder"
                },
                Msg::Reminder,
                Secondary,
            ),
            button('r', "refund", "Refund ticket", Msg::Refund, Danger),
        ]
    }

    fn itinerary(ui: &UiFrame<Msg>) -> El {
        let short = ui.viewport_height() < 420.;
        let station = |align, time, name, platform| {
            let value = |role, text: &str| {
                TypeStyle {
                    align,
                    figures: FigureStyle::Tabular,
                    ..TypeStyle::new(role)
                }
                .text(text)
            };
            El::grow(El::spaced_stack(
                0.,
                vec![
                    value(if short { Heading } else { Title }, time),
                    value(Body, name),
                    value(Caption, platform),
                ],
            ))
        };
        ui.region(
            "trip",
            El::surface(
                SurfaceRole::Sunken,
                El::padded(El::stack(vec![
                    El::spread(
                        El::typeset(Label, "IC 108   ·   14 May"),
                        El::typeset(Caption, "2nd class"),
                    ),
                    El::row(vec![
                        station(TypeAlign::Left, "07:18", "Zürich HB", "Platform 8"),
                        El::typeset(Caption, "53 min  →"),
                        station(TypeAlign::Right, "08:11", "Basel SBB", "Platform 5"),
                    ]),
                ])),
            ),
        )
    }
}

impl ModalApp for Ticket {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "ticket",
            slug: "adaptive-commands",
            title: "Adaptive commands",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(if self.refunded { "reset" } else { "show" })
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        for command in self.commands() {
            keys.bind(command.key, command.label, command.msg).unwrap();
        }
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Close => {}
            Msg::Reset if self.refunded => {
                *self = Self::default();
                ctx.focus_control("show");
            }
            _ if self.refunded => {}
            Msg::Show => ctx.open_modal(
                OverlayId::new("pass"),
                CustomModalSpec::new("Ticket 0815", Msg::Close, |ui| {
                    El::stack(vec![
                        El::typeset(Heading, "IC 108   ·   14 May   ·   07:18"),
                        El::typeset(Body, "Zürich HB → Basel SBB"),
                        El::typeset(Label, "Coach 3   ·   Seat 24   ·   2nd class"),
                        ui.dismiss_button("done", "Done"),
                    ])
                })
                .width_px(360.),
                "done",
            ),
            Msg::Share => ctx.open_modal(
                OverlayId::new("share-trip"),
                CustomModalSpec::new("Share itinerary", Msg::Close, |ui| {
                    El::stack(vec![
                        El::typeset(Body, TRIP),
                        El::spread(
                            ui.dismiss_button("back", "Back"),
                            ui.copy_button("copy", "Copy trip", TRIP),
                        ),
                    ])
                })
                .width_px(380.),
                "copy",
            ),
            Msg::Pdf => {
                self.copies += 1;
                self.receipt = Some(format!("PDF copy {} · Ticket 0815", self.copies));
            }
            Msg::Print => {
                self.prints += 1;
                self.receipt = Some(format!("Print job {} · Ticket 0815", self.prints));
            }
            Msg::Reminder => {
                self.alarm = !self.alarm;
                self.receipt = Some(
                    if self.alarm {
                        "Reminder set for 07:08"
                    } else {
                        "Reminder removed"
                    }
                    .into(),
                );
            }
            Msg::Refund => ctx.open_modal(
                OverlayId::new("refund-ticket"),
                CustomModalSpec::new("Refund ticket 0815?", Msg::Close, |ui| {
                    El::stack(vec![
                        El::typeset(Label, "IC 108 to Basel · 14 May · 07:18"),
                        El::typeset(Body, "This cancels the ticket and any reminder."),
                        El::spread(
                            ui.dismiss_button("cancel", "Keep ticket"),
                            ui.styled_action_button(
                                "confirm",
                                "Refund ticket",
                                ButtonStyle::Danger,
                                None,
                                Msg::Confirm,
                            ),
                        ),
                    ])
                })
                .width_px(420.),
                "cancel",
            ),
            Msg::Confirm => {
                self.alarm = false;
                self.refunded = true;
                self.receipt = Some("Ticket 0815 refunded".into());
                ctx.close_overlay(OverlayId::new("refund-ticket"));
                ctx.focus_control("reset");
            }
            Msg::Reset => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let short = ui.viewport_height() < 420.;
        let title = if short { Heading } else { Title };
        let status = if self.refunded {
            El::badge("Refunded", SableTone::Danger)
        } else {
            El::badge("Valid", SableTone::Success)
        };
        let bar = ui.command_bar(
            "more",
            self.commands().into_iter().map(|cmd| {
                let action = BarCommand::new(cmd.id, cmd.label, cmd.msg).style(cmd.style);
                if cmd.msg == Msg::Reminder {
                    action.reserve_label(if self.alarm {
                        "Add reminder"
                    } else {
                        "Remove reminder"
                    })
                } else {
                    action
                }
            }),
        );
        let info = ui.scroll_area("ticket", |ui| {
            let seat = if self.refunded {
                "Seat released"
            } else {
                "Coach 3   ·   Seat 24"
            };
            let detail = if self.alarm {
                "Reminder at 07:08"
            } else if self.refunded {
                ""
            } else {
                "Quiet carriage"
            };
            El::stack(vec![
                Self::itinerary(ui),
                El::spread(El::typeset(Label, seat), El::typeset(Caption, detail)),
            ])
        });
        let event = self.receipt.as_deref().unwrap_or("Ticket 0815");
        let result = ui.region("receipt", El::typeset(Label, event));
        El::centered_fill(
            680.,
            El::padded_fill(El::fill_stack(vec![
                El::spread(El::typeset(title, "Day ticket"), status),
                bar,
                El::limited_height(if short { 143. } else { 171. }, info),
                result,
            ])),
        )
    }
    fn observe(&self) -> serde_json::Value {
        serde_json::json!({"ticket":"0815","prints":self.prints,"copies":self.copies,"reminder":self.alarm,"refunded":self.refunded})
    }
}
fn main() {
    support::run(Ticket::default(), "sable-adaptive-commands");
}
