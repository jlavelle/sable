//! Retry an in-memory save. Only a reply to the current request may change the alert.
#[path = "support/reminder.rs"]
mod reminder;
mod support;
#[cfg(test)]
#[path = "actions/tests.rs"]
mod tests;

use SableElement as El;
use SableTone::*;
use TextRole::*;
use reminder::*;
use sable::prelude::*;
use std::time::Duration;

const ORIGINAL: u8 = 5;
const PROPOSED: u8 = 10;

#[derive(Clone, Copy, Default, PartialEq)]
enum Phase {
    #[default]
    Failed,
    Saving(u64),
    Cancelled,
    Saved,
    Undone,
    Discarded,
    Done,
}

#[derive(Clone)]
enum Msg {
    Retry,
    Reply(u64, bool),
    Cancel,
    Discard,
    Undo,
    Redo,
    Done,
    Restart,
}

struct Actions {
    phase: Phase,
    active: u8,
    requests: u64,
    manual: bool,
}

impl Default for Actions {
    fn default() -> Self {
        Self {
            phase: Phase::Failed,
            active: ORIGINAL,
            requests: 0,
            manual: false,
        }
    }
}

impl Actions {
    fn has_draft(&self) -> bool {
        matches!(
            self.phase,
            Phase::Failed | Phase::Saving(_) | Phase::Cancelled
        )
    }

    fn comparison(&self, ui: &UiFrame<Msg>) -> El {
        let column = |minutes, other| {
            El::spaced_stack(
                4.,
                vec![
                    El::typeset(
                        Label,
                        if self.active == minutes {
                            "Active reminder"
                        } else {
                            other
                        },
                    ),
                    El::typeset(Title, time(minutes)),
                    El::typeset(Caption, format!("{minutes} min before")),
                ],
            )
        };
        let old = column(ORIGINAL, "Previous reminder");
        let new = column(
            PROPOSED,
            if self.has_draft() {
                "Draft reminder"
            } else if self.phase == Phase::Discarded {
                "Discarded draft"
            } else {
                "Previous reminder"
            },
        );
        ui.region("times", card(El::grid(2, vec![old, new])))
    }

    fn result(&self, ui: &UiFrame<Msg>) -> El {
        let (badge, tone, title, detail) = match self.phase {
            Phase::Failed => (
                "Save failed",
                Danger,
                "Couldn’t reach the server",
                "Your 07:13 reminder is still active. We kept your draft.",
            ),
            Phase::Saving(_) => (
                "Saving",
                Info,
                "Moving your reminder",
                "Your 07:13 reminder stays active until the change is saved.",
            ),
            Phase::Cancelled => (
                "Cancelled",
                Neutral,
                "Save cancelled",
                "Your 07:13 reminder is still active. You can try again.",
            ),
            Phase::Saved => (
                "Saved",
                Success,
                "Reminder moved to 07:08",
                "You’ll get one alert, ten minutes before departure.",
            ),
            Phase::Done => (
                "Saved",
                Success,
                "Reminder set for 07:08",
                "You’re all set.",
            ),
            Phase::Undone => (
                "Undone",
                Neutral,
                "Back to 07:13",
                "Your original reminder is active again.",
            ),
            Phase::Discarded => (
                "Discarded",
                Neutral,
                "Draft discarded",
                "Your 07:13 reminder hasn’t changed.",
            ),
        };
        ui.region(
            "result",
            El::spaced_stack(
                7.,
                vec![
                    El::spread(
                        El::grow(El::typeset(Heading, title)),
                        El::badge(badge, tone),
                    ),
                    El::typeset(Body, detail),
                ],
            ),
        )
    }

    fn controls(&self, ui: &mut UiFrame<Msg>) -> El {
        let hint = El::typeset(Caption, "IC 108   ·   07:18");
        let action = |ui: &mut UiFrame<Msg>, id, label, style, msg| {
            ui.styled_action_button(id, label, style, None, msg)
        };
        use ButtonStyle::*;
        match self.phase {
            Phase::Failed | Phase::Cancelled => El::spread(
                action(ui, "discard", "Discard change", Ghost, Msg::Discard),
                action(ui, "save", "Try again", Primary, Msg::Retry),
            ),
            Phase::Saving(_) => El::spread(
                action(ui, "cancel", "Cancel save", Secondary, Msg::Cancel),
                El::typeset(Label, "Saving"),
            ),
            Phase::Saved => El::spread(
                action(ui, "undo", "Undo change   (u)", Ghost, Msg::Undo),
                action(ui, "done", "Done", Primary, Msg::Done),
            ),
            Phase::Done => El::spread(
                action(ui, "restart", "Start over", Secondary, Msg::Restart),
                hint,
            ),
            Phase::Discarded | Phase::Undone => El::spread(
                hint,
                action(ui, "restart", "Start over", Secondary, Msg::Restart),
            ),
        }
    }
}

impl ModalApp for Actions {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "actions",
            slug: "actions",
            title: "Actions",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(match self.phase {
            Phase::Failed | Phase::Cancelled => "save",
            Phase::Saving(_) => "cancel",
            Phase::Saved => "done",
            _ => "restart",
        })
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        match self.phase {
            Phase::Failed | Phase::Cancelled => {
                keys.bind_shared_for(SharedAction::Save, "change", Msg::Retry)
                    .unwrap();
            }
            Phase::Saving(id) => {
                keys.bind('e', "Finish save", Msg::Reply(id, true)).unwrap();
                keys.bind('f', "Fail save", Msg::Reply(id, false)).unwrap();
            }
            _ => {}
        }
        keys
    }

    fn on_undo(&self) -> Option<Msg> {
        (self.phase == Phase::Saved).then_some(Msg::Undo)
    }

    fn on_redo(&self) -> Option<Msg> {
        (self.phase == Phase::Undone).then_some(Msg::Redo)
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        let Phase::Saving(id) = self.phase else {
            return vec![];
        };
        if self.manual {
            return vec![];
        }
        vec![Subscription::thread(
            format!("save-{id}"),
            move |out| {
                std::thread::sleep(Duration::from_secs(4));
                let _ = out.emit(id);
            },
            |id| Msg::Reply(id, true),
        )]
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        use Phase::*;
        match (self.phase, msg) {
            (Failed | Cancelled, Msg::Retry) => {
                self.requests += 1;
                self.phase = Saving(self.requests);
            }
            (Saving(id), Msg::Reply(reply, ok)) if id == reply => {
                if ok {
                    self.active = PROPOSED;
                    self.phase = Saved;
                } else {
                    self.phase = Failed;
                }
            }
            (Saving(_), Msg::Cancel) => self.phase = Cancelled,
            (Failed | Cancelled, Msg::Discard) => self.phase = Discarded,
            (Saved, Msg::Undo) => {
                self.active = ORIGINAL;
                self.phase = Undone;
            }
            (Undone, Msg::Redo) => {
                self.active = PROPOSED;
                self.phase = Saved;
            }
            (Saved, Msg::Done) => self.phase = Done,
            (Done | Undone | Discarded, Msg::Restart) => {
                self.active = ORIGINAL;
                self.phase = Failed;
            }
            _ => return,
        }
        ctx.reveal_region("result", ScrollAlign::Center);
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let compact = ui.viewport_height() < 470.;
        page(ui.scroll_area("paper", |ui| {
            El::spaced_stack(
                if compact { 10. } else { 18. },
                vec![
                    heading("Change reminder", compact),
                    self.comparison(ui),
                    self.result(ui),
                    self.controls(ui),
                ],
            )
        }))
    }

    fn feedback_view(&self) -> &'static str {
        match self.phase {
            Phase::Failed => "failed",
            Phase::Saving(_) => "saving",
            Phase::Cancelled => "cancelled",
            Phase::Saved => "saved",
            Phase::Done => "done",
            Phase::Undone => "undone",
            Phase::Discarded => "discarded",
        }
    }

    fn observe(&self) -> serde_json::Value {
        serde_json::json!({"phase":self.feedback_view(), "requests":self.requests,
            "active":time(self.active), "draft":self.has_draft().then(||time(PROPOSED))})
    }
}

fn main() {
    support::run(
        Actions {
            manual: std::env::args().any(|arg| arg == "--manual"),
            ..Actions::default()
        },
        "sable-actions",
    )
}
