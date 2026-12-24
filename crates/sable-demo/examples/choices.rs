//! Navigate radio options, commit a destination and filter linked devices.
#[path = "support/delivery.rs"]
mod delivery;
#[path = "support/reminder.rs"]
mod reminder;
mod support;
#[cfg(test)]
#[path = "choices/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use delivery::*;
use reminder::*;
use sable::prelude::*;

impl Delivery {
    fn preview(self, ui: &UiFrame<Msg>, tag: &str) -> El {
        let alerts = if self.changes { "on" } else { "off" };
        let title = El::typeset(Heading, self.describe());
        ui.region(
            "preview",
            card(El::spaced_stack(
                8.,
                vec![
                    El::spread(
                        El::grow(title),
                        El::badge(
                            tag,
                            if tag == "Saved" {
                                SableTone::Success
                            } else {
                                SableTone::Info
                            },
                        ),
                    ),
                    El::typeset(
                        Body,
                        format!("Reminder at {}. Platform alerts are {alerts}.", time(10)),
                    ),
                ],
            )),
        )
    }
}

struct Choices {
    draft: Delivery,
    saved: Delivery,
    editing: bool,
    just_saved: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            draft: Delivery::default(),
            saved: Delivery::default(),
            editing: true,
            just_saved: false,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Select(String),
    Toggle,
    Open,
    Choose(Device),
    Dismiss,
    Save,
    Cancel,
    Edit,
}

impl ModalApp for Choices {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "choices",
            slug: "choices",
            title: "Choices",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(if self.editing {
            match self.draft.destination {
                "phone" => "delivery:phone",
                "both" => "delivery:both",
                _ => "delivery:desktop",
            }
        } else {
            "edit"
        })
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        if self.editing {
            keys.bind_shared_for(SharedAction::Save, "preferences", Msg::Save)
                .unwrap();
        }
        keys
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Edit => self.editing = true,
            _ if !self.editing => {}
            Msg::Select(id) => {
                if let Some(&(key, _)) = DESTINATIONS.iter().find(|(key, _)| *key == id) {
                    self.draft.destination = key;
                }
            }
            Msg::Toggle => self.draft.changes = !self.draft.changes,
            Msg::Open if self.draft.sends_to_phone() => {
                ctx.push_overlay(
                    OverlayId::new("phones"),
                    self.draft.picker(Msg::Choose, Msg::Dismiss),
                );
            }
            Msg::Choose(device) if self.draft.sends_to_phone() => self.draft.phone = device,
            Msg::Save => {
                self.saved = self.draft;
                self.editing = false;
                self.just_saved = true;
            }
            Msg::Cancel => {
                self.draft = self.saved;
                self.editing = false;
                self.just_saved = false;
            }
            Msg::Dismiss | Msg::Open | Msg::Choose(_) => {}
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let compact = ui.viewport_height() < 490.;
        page(ui.scroll_area("paper", |ui| {
            let mut rows = vec![heading("Reminder delivery", compact)];
            if self.editing {
                let options = ui.radio_group(
                    "delivery",
                    "Send reminder to",
                    self.draft.destination,
                    DESTINATIONS,
                    Msg::Select,
                );
                rows.push(El::spaced_stack(
                    7.,
                    vec![El::typeset(Label, "Send reminder to"), options],
                ));
                rows.push(El::row(vec![ui.toggle(
                    "changes",
                    "Also alert me to platform changes",
                    self.draft.changes,
                    Msg::Toggle,
                )]));
                if self.draft.sends_to_phone() {
                    let device = self.draft.phone;
                    rows.push(ui.picker_trigger(
                        "device",
                        device.name,
                        device.yank_item(),
                        Msg::Open,
                    ));
                }
                rows.push(self.draft.preview(ui, "Preview"));
                rows.push(El::spread(
                    ui.submit_button("save", "Save preferences", Msg::Save),
                    ui.styled_action_button(
                        "cancel",
                        "Cancel",
                        ButtonStyle::Ghost,
                        None,
                        Msg::Cancel,
                    ),
                ));
            } else {
                rows.push(
                    self.saved
                        .preview(ui, if self.just_saved { "Saved" } else { "Current" }),
                );
                rows.push(El::row(vec![ui.action_button(
                    "edit",
                    "Edit preferences",
                    None,
                    Msg::Edit,
                )]));
            }
            El::spaced_stack(if compact { 12. } else { 18. }, rows)
        }))
    }

    fn feedback_view(&self) -> &'static str {
        if self.editing {
            "preferences"
        } else {
            "summary"
        }
    }

    fn observe(&self) -> serde_json::Value {
        serde_json::json!({"view":self.feedback_view(),"draft":self.draft.observe(),"saved":self.saved.observe()})
    }
}

fn main() {
    support::run(Choices::default(), "sable-choices");
}
