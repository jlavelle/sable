//! Edit a reminder without conflating an IME buffer, a draft and a saved value.
#[path = "support/minutes.rs"]
mod minutes;
#[path = "support/reminder.rs"]
mod reminder;
mod support;
#[cfg(test)]
#[path = "text-input/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use minutes::valid_minutes;
use reminder::*;
use sable::prelude::*;

#[derive(Clone)]
struct Reminder {
    minutes: u8,
    note: String,
}

impl Reminder {
    fn preview(&self) -> (&'static str, &str) {
        if self.note.trim().is_empty() {
            return ("Reminder text", "No message");
        }
        // Preserve indentation on the first nonblank line and every byte
        // in the saved message, even when the preview skips a blank screen.
        let skipped: usize = self
            .note
            .split_inclusive('\n')
            .take_while(|line| line.trim().is_empty())
            .map(str::len)
            .sum();
        if skipped > 0 {
            (
                "Reminder text   ·   Leading blank lines hidden",
                &self.note[skipped..],
            )
        } else {
            ("Reminder text", &self.note)
        }
    }
}

struct Editor {
    saved: Reminder,
    minutes: String,
    note: String,
    editing: bool,
    just_saved: bool,
}

impl Default for Editor {
    fn default() -> Self {
        let note = String::from("IC 108 leaves from platform 8.");
        Self {
            saved: Reminder {
                minutes: 5,
                note: note.clone(),
            },
            minutes: "90".into(),
            note,
            editing: true,
            just_saved: false,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Minutes(String),
    Note(String),
    Review,
    Save,
    Dismiss,
    Cancel,
    Edit,
}

impl Editor {
    fn form(&self, ui: &mut UiFrame<Msg>, field: &VimEditor<'_>) -> El {
        let compact = ui.viewport_height() < 490.;
        let displayed = field.value();
        let minutes = field.single_line(ui, "Minutes before departure", Msg::Minutes);
        let rows = if ui.viewport_height() < 390. {
            2
        } else if ui.viewport_height() < 420. {
            3
        } else {
            4
        };
        let note =
            ui.vim_editor("note", &self.note)
                .multiline_rows(ui, "Reminder text", rows, Msg::Note);
        let next = valid_minutes(displayed);
        let range = match next {
            Some(_) => El::typeset(Caption, "1–60"),
            None => El::badge("Use 1–60", SableTone::Danger),
        };
        let (line, tag, tone) = match next {
            Some(value) => (
                format!("Today at {}", time(value)),
                "Preview",
                SableTone::Info,
            ),
            None => (
                format!("Today at {}", time(self.saved.minutes)),
                "Current",
                SableTone::Neutral,
            ),
        };
        let role = if ui.pane_width() < 400. {
            Label
        } else {
            Heading
        };
        let preview = ui.region(
            "preview",
            card(El::spread(
                El::grow(El::typeset(role, line)),
                El::badge(tag, tone),
            )),
        );
        let controls = El::spread(
            ui.submit_button("review", "Review reminder", Msg::Review),
            ui.action_button("cancel", "Cancel", None, Msg::Cancel),
        );
        let rows = vec![
            heading("Edit reminder", compact),
            El::spaced_stack(
                6.,
                vec![
                    ui.region(
                        "minutes-label",
                        El::min_height(
                            20.,
                            El::spread(El::typeset(Label, "Minutes before departure"), range),
                        ),
                    ),
                    minutes,
                ],
            ),
            El::spaced_stack(6., vec![El::typeset(Label, "Reminder text"), note]),
            preview,
            controls,
        ];
        let gap = if ui.viewport_height() < 420. {
            4.
        } else if compact {
            10.
        } else {
            16.
        };
        El::spaced_stack(gap, rows)
    }

    fn review(&self, minutes: u8) -> ConfirmSpec<Msg> {
        let at = time(minutes);
        let moved = minutes != self.saved.minutes;
        let changed = self.note != self.saved.note;
        let (title, detail) = if moved {
            (
                format!("Set reminder for {at}?"),
                format!("This replaces the {} reminder.", time(self.saved.minutes)),
            )
        } else if changed {
            (
                format!("Update the {at} message?"),
                String::from("The time stays the same."),
            )
        } else {
            (
                format!("Keep the {at} reminder?"),
                String::from("The time and message are unchanged."),
            )
        };
        let message = &self.note;
        let preview = if message.trim().is_empty() {
            String::from("No message.")
        } else if message.lines().count() <= 2
            && message.chars().count() <= 56
            && message
                .split_whitespace()
                .all(|word| word.chars().count() <= 20)
        {
            format!("“{message}”")
        } else if !changed {
            String::from("The message stays the same.")
        } else {
            let lines = message.lines().count();
            if lines > 1 {
                format!("Includes your updated message ({lines} lines).")
            } else {
                String::from("Includes your updated message.")
            }
        };
        ConfirmSpec::new(
            title,
            format!("IC 108 leaves at 07:18. {detail}\n\n{preview}"),
            if changed && !moved {
                "Save message"
            } else {
                "Save reminder"
            },
            Msg::Save,
            Msg::Dismiss,
        )
    }

    fn summary(&self, ui: &mut UiFrame<Msg>) -> El {
        let label = if self.just_saved {
            "Saved reminder"
        } else {
            "Current reminder"
        };
        let (message_label, note) = self.saved.preview();
        let result = El::spaced_stack(
            6.,
            vec![
                El::typeset(Heading, format!("Today at {}", time(self.saved.minutes))),
                El::typeset(
                    Label,
                    format!("{} min before departure", self.saved.minutes),
                ),
            ],
        );
        let edit = ui.action_button("edit", "Edit reminder", None, Msg::Edit);
        let header = El::spaced_stack(
            16.,
            vec![
                heading(label, false),
                ui.region("result", card(El::spread(El::grow(result), edit))),
                El::typeset(Label, message_label),
            ],
        );
        let message = ui.scroll_area("message", |ui| {
            ui.region("message", El::typeset(Body, note))
        });
        El::fill_stack(vec![header, message])
    }
}

impl ModalApp for Editor {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "text-input",
            slug: "text-input",
            title: "Text input",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(if self.editing { "minutes" } else { "edit" })
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        if self.editing {
            keys.bind_shared_for(SharedAction::Review, "reminder", Msg::Review)
                .unwrap();
        }
        keys
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Edit if !self.editing => {
                self.editing = true;
                ctx.reveal_region("form", ScrollAlign::Top);
            }
            _ if !self.editing => {}
            Msg::Minutes(text) => {
                // Normalize valid numbers when leaving the field. An invalid
                // edit stays intact for correction, including separators.
                self.minutes = valid_minutes(&text).map(|m| m.to_string()).unwrap_or(text);
            }
            Msg::Note(text) => self.note = text,
            Msg::Review => {
                if let Some(minutes) = valid_minutes(&self.minutes) {
                    ctx.push_overlay(
                        OverlayId::new("save"),
                        OverlaySpec::Confirm(self.review(minutes)),
                    );
                } else {
                    ctx.enter_vim_field("minutes");
                }
            }
            Msg::Save => {
                if let Some(minutes) = valid_minutes(&self.minutes) {
                    self.saved = Reminder {
                        minutes,
                        note: self.note.clone(),
                    };
                    self.just_saved = true;
                    self.editing = false;
                    ctx.reveal_region("message", ScrollAlign::Top);
                }
            }
            Msg::Cancel => {
                self.just_saved = false;
                self.minutes = self.saved.minutes.to_string();
                self.note.clone_from(&self.saved.note);
                self.editing = false;
                ctx.reveal_region("message", ScrollAlign::Top);
            }
            Msg::Dismiss | Msg::Edit => {}
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if self.editing {
            let minutes = ui.vim_editor("minutes", &self.minutes).required();
            let wrong = valid_minutes(minutes.value()).is_none();
            let minutes = minutes.error(wrong.then_some("Use 1–60 whole minutes"));
            page(ui.scroll_area("paper", |ui| {
                let form = self.form(ui, &minutes);
                ui.region("form", form)
            }))
        } else {
            page(self.summary(ui))
        }
    }

    fn feedback_view(&self) -> &'static str {
        if self.editing { "editor" } else { "summary" }
    }

    fn observe(&self) -> serde_json::Value {
        serde_json::json!({"view":self.feedback_view(),"saved":time(self.saved.minutes),
            "preview":valid_minutes(&self.minutes).map(time),"digits":self.minutes.chars().count(),
            "changed_note":self.saved.note!=self.note,"lines":self.note.split('\n').count()})
    }
}

fn main() {
    support::run(Editor::default(), "sable-text-input")
}
