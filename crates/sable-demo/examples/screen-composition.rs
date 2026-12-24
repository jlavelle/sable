//! Give the passenger message room before allocating a second column.
mod support;
#[cfg(test)]
#[path = "screen-composition/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;

const INITIAL: &str = "IC 108 now leaves from platform 8.\nTake the east lift to reach sector C.\nPlease board by 07:16.";
const TRAIN: &str = "IC 108 to Basel SBB";
const LIMIT: usize = 160;
const DETAILS_WIDTH: f32 = 184.;

struct Notice {
    draft: String,
    saved: Option<String>,
    displayed: Option<String>,
    publications: usize,
}

impl Default for Notice {
    fn default() -> Self {
        Self {
            draft: INITIAL.into(),
            saved: None,
            displayed: None,
            publications: 0,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Edit(String),
    Focus,
    Save,
    Details,
    Review,
    Publish(String),
    Dismiss,
}

fn error(text: &str) -> Option<&'static str> {
    if text.trim().is_empty() {
        Some("Enter a message")
    } else if text.chars().count() > LIMIT {
        Some("Shorten the message")
    } else {
        None
    }
}

fn metadata(ui: &UiFrame<Msg>, inline: bool) -> El {
    let items = [
        ("Revision", "4 of 4"),
        ("Source", "Dispatch"),
        ("Edited by", "Lea Graf"),
        ("Template", "Platform change"),
    ]
    .map(|(key, value)| {
        let key = El::typeset(Caption, key);
        let value = El::typeset(Label, value);
        if inline {
            El::spaced_stack(0., vec![key, value])
        } else {
            El::spread(key, value)
        }
    });
    ui.region(
        "revision",
        El::surface(
            SurfaceRole::Sunken,
            El::padded(El::spaced_stack(
                if inline && ui.viewport_height() < 420. {
                    4.
                } else {
                    10.
                },
                items.into(),
            )),
        ),
    )
}

impl Notice {
    fn review_subtitle(&self) -> &'static str {
        if self.displayed.as_ref() == Some(&self.draft) {
            "Already on display  ·  Publishing sends it again"
        } else {
            "IC 108 to Basel SBB  ·  Zürich HB platform displays"
        }
    }

    fn header(&self, ui: &mut UiFrame<Msg>, text: &str, wide: bool) -> El {
        let state = if error(text).is_some() {
            El::badge("Invalid", SableTone::Danger)
        } else if self.displayed.as_deref() == Some(text) {
            El::badge("On display", SableTone::Success)
        } else if self.saved.as_deref() == Some(text) {
            El::badge("Saved", SableTone::Success)
        } else {
            El::badge("Draft", SableTone::Info)
        };
        let compact = ui.pane_width() < 370.;
        let (title, route) = if compact {
            (
                El::typeset(Label, "IC 108 · Basel"),
                El::typeset(Caption, "07:18 · Zürich HB · Platform displays"),
            )
        } else {
            (
                El::typeset(
                    if wide && ui.viewport_height() >= 450. {
                        Title
                    } else {
                        Heading
                    },
                    TRAIN,
                ),
                El::typeset(Label, "07:18 from Zürich HB   ·   Platform displays"),
            )
        };
        let mut actions = vec![El::grow(title), state];
        if !wide {
            actions.push(ui.action_button("details", "Details", None, Msg::Details));
        }
        ui.region(
            "subject",
            El::spaced_stack(2., vec![El::row(actions), route]),
        )
    }

    fn compose(&self, ui: &mut UiFrame<Msg>, field: &VimEditor<'_>, wide: bool) -> El {
        let short = ui.viewport_height() < 430.;
        let change = ui.region(
            "change",
            El::surface(
                SurfaceRole::Card,
                El::padded(El::spread(
                    El::typeset(Heading, "Platform 4 → 8"),
                    El::typeset(Caption, "Confirmed 06:52"),
                )),
            ),
        );
        let count = field.value().chars().count();
        let info = El::spread(
            El::typeset(
                Label,
                if ui.pane_width() < 370. {
                    "Message"
                } else {
                    "Passenger message"
                },
            ),
            El::typeset(Caption, format!("{count} / {LIMIT}")),
        );
        let rows = if short {
            3
        } else if ui.viewport_height() < 530. {
            6
        } else {
            8
        };
        let editor = field.multiline_rows(ui, "Passenger message", rows, Msg::Edit);
        let problem = error(field.value()).unwrap_or_default();
        let editor = El::spaced_stack(
            4.,
            vec![
                info,
                editor,
                ui.region("guidance", El::typeset(Caption, problem)),
            ],
        );
        let main = El::spaced_stack(if short { 6. } else { 12. }, vec![change, editor]);
        if wide {
            El::spread_top(
                El::grow(main),
                El::column(DETAILS_WIDTH, metadata(ui, true)),
            )
        } else {
            main
        }
    }
}

impl ModalApp for Notice {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "screen-composition",
            slug: "screen-composition",
            title: "Screen composition",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("message")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind_shared_for(SharedAction::Save, "draft", Msg::Save)
            .unwrap();
        keys.bind_shared_for(SharedAction::Review, "notice", Msg::Review)
            .unwrap();
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Edit(text) => self.draft = text,
            Msg::Focus => ctx.focus_control("message"),
            Msg::Save => {
                self.saved = Some(self.draft.clone());
                ctx.set_status("Draft saved");
            }
            Msg::Details => ctx.open_modal(
                OverlayId::new("details"),
                CustomModalSpec::new("Notice details", Msg::Focus, |ui| {
                    El::stack(vec![
                        metadata(ui, false),
                        ui.dismiss_button("back", "Back to notice"),
                    ])
                })
                .subtitle(TRAIN)
                .width_px(380.),
                "back",
            ),
            Msg::Review => {
                if error(&self.draft).is_some() {
                    ctx.enter_vim_field("message");
                    return;
                }
                ctx.scroll_to_top("proof");
                let message = self.draft.clone();
                ctx.open_modal(
                    OverlayId::new("review"),
                    CustomModalSpec::new("Review notice", Msg::Dismiss, move |ui| {
                        let text = ui.scroll_area("proof", |ui| {
                            ui.region("notice", El::typeset(Body, &message))
                        });
                        let buttons = El::spread(
                            ui.dismiss_button("cancel", "Cancel"),
                            ui.styled_action_button(
                                "publish",
                                "Publish",
                                ButtonStyle::Primary,
                                None,
                                Msg::Publish(message.clone()),
                            ),
                        );
                        El::fill_stack(vec![text, buttons])
                    })
                    .subtitle(self.review_subtitle()),
                    "cancel",
                );
            }
            Msg::Publish(text) => {
                if text == self.draft && error(&text).is_none() {
                    self.displayed = Some(text);
                    self.publications += 1;
                    ctx.set_status("Notice published");
                }
                ctx.close_overlay(OverlayId::new("review"));
            }
            Msg::Dismiss => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        // The editor needs room for a whole line and the mode indicator.
        let wide = ui.pane_width() >= 600.;
        let field = ui.vim_editor("message", &self.draft).required();
        let wrong = error(field.value());
        let field = field.error(wrong);
        let header = self.header(ui, field.value(), wide);
        let body = ui.scroll_area("work", |ui| self.compose(ui, &field, wide));
        let save = ui.action_button("save", "Save draft", None, Msg::Save);
        let review = ui.submit_button(
            "review",
            if wrong.is_some() {
                "Fix message"
            } else {
                "Review notice"
            },
            Msg::Review,
        );
        let actions = El::spread(save, El::column(126., review));
        El::centered_fill(
            784.,
            El::padded_fill(El::fill_stack(vec![
                header,
                El::limited_height(316., body),
                actions,
            ])),
        )
    }
    fn observe(&self) -> serde_json::Value {
        // Compare the entire original notice without exporting a user's edits.
        serde_json::json!({
            "characters": self.draft.chars().count(),
            "valid": error(&self.draft).is_none(),
            "original": self.draft == INITIAL,
            "matches_0715_notice": self.draft == INITIAL.replace("07:16", "07:15"),
            "saved": self.saved.as_ref() == Some(&self.draft),
            "on_display": self.displayed.as_ref() == Some(&self.draft),
            "publications": self.publications,
        })
    }
}

fn main() {
    support::run(Notice::default(), "sable-screen-composition");
}
