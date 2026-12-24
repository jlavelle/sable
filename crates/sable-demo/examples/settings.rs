//! Manage both legs of a round trip. Start a save, edit the other reminder,
//! then check what changed when the first reply arrived.
#[path = "support/delivery.rs"]
mod delivery;
#[path = "support/minutes.rs"]
mod minutes;
#[path = "settings/model.rs"]
mod model;
mod support;
#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
#[path = "settings/view.rs"]
mod view;

use model::*;
use sable::prelude::*;
use std::time::Duration;

const DELAY: u64 = 6;

struct Settings {
    open: Trip,
    records: [Record; 2],
    requests: u64,
    manual: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            open: Trip::Basel,
            records: TRIPS.map(Trip::initial),
            requests: 0,
            manual: false,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Open(Trip),
    Change(Trip, Change),
    Phones(Trip),
    Save(Trip),
    Reply(Trip, u64, bool),
    CancelSave(Trip, u64),
    AskDiscard(Trip),
    Discard(Trip),
    Undo(Trip),
    Redo(Trip),
    Dismiss,
}

impl Settings {
    fn record(&self, trip: Trip) -> &Record {
        &self.records[trip as usize]
    }

    // Simulate a reply for the open trip first. With only one pending
    // request, it can also finish while the other trip has the form.
    fn simulation(&self) -> Option<(Trip, u64)> {
        let request = |trip| self.record(trip).request().map(|id| (trip, id));
        request(self.open).or_else(|| TRIPS.into_iter().find_map(request))
    }
}

impl ModalApp for Settings {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "settings",
            slug: "settings",
            title: "Settings",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some(match (self.open, self.record(self.open).request()) {
            (Trip::Basel, Some(_)) => "basel:cancel",
            (Trip::Zurich, Some(_)) => "zurich:cancel",
            (trip, None) => trip.minutes_id(),
        })
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        let current = self.record(self.open);
        if current.dirty() && current.request().is_none() {
            keys.bind_shared_for(SharedAction::Save, self.open.city(), Msg::Save(self.open))
                .unwrap();
        }
        if let Some((trip, id)) = self.simulation() {
            keys.bind(
                'e',
                format!("Finish save for {}", trip.city()),
                Msg::Reply(trip, id, true),
            )
            .unwrap();
            keys.bind(
                'f',
                format!("Fail save for {}", trip.city()),
                Msg::Reply(trip, id, false),
            )
            .unwrap();
        }
        keys
    }

    fn on_undo(&self) -> Option<Msg> {
        self.record(self.open)
            .can_undo()
            .then_some(Msg::Undo(self.open))
    }

    fn on_redo(&self) -> Option<Msg> {
        self.record(self.open)
            .can_redo()
            .then_some(Msg::Redo(self.open))
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        if self.manual {
            return vec![];
        }
        TRIPS
            .into_iter()
            .filter_map(|trip| {
                let id = self.record(trip).request()?;
                Some(Subscription::thread(
                    format!("save-{}-{id}", trip.key()),
                    move |out| {
                        std::thread::sleep(Duration::from_secs(DELAY));
                        let _ = out.emit(());
                    },
                    move |()| Msg::Reply(trip, id, true),
                ))
            })
            .collect()
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        let open = self.open;
        let record = &mut self.records[open as usize];
        match msg {
            Msg::Open(trip) => {
                self.open = trip;
                ctx.scroll_to_top("form");
            }
            Msg::Reply(trip, request, ok) => {
                // A background reply may update its own summary. Never move
                // the reader, close their picker or replace the open editor.
                if self.records[trip as usize].request() == Some(request) {
                    self.records[trip as usize].reply(request, ok);
                    ctx.expire_local_commands("This save has finished");
                }
            }
            // Unmounting an editor can deliver its last value one frame
            // after navigation. The callback captured the owning trip.
            Msg::Change(trip, change)
                if trip == open || matches!(change, Change::Minutes(_) | Change::Note(_)) =>
            {
                self.records[trip as usize].change(change);
            }
            Msg::CancelSave(trip, request) if trip == open && record.request() == Some(request) => {
                record.phase = Phase::Cancelled;
            }
            _ if record.request().is_some() => {}
            Msg::Phones(trip) if trip == open && record.draft.delivery.sends_to_phone() => {
                let picker = record.draft.delivery.picker(
                    move |device| Msg::Change(trip, Change::Phone(device)),
                    Msg::Dismiss,
                );
                ctx.push_overlay(OverlayId::new(trip.id("phones")), picker);
            }
            Msg::Save(trip) if trip == open && record.dirty() => {
                if record.draft.time(trip).is_none() {
                    ctx.enter_vim_field(trip.minutes_id());
                } else {
                    self.requests += 1;
                    record.phase = Phase::Saving(self.requests);
                    ctx.scroll_to_top("form");
                }
            }
            Msg::AskDiscard(trip) if trip == open && record.dirty() => {
                let confirm = ConfirmSpec::new(
                    format!("Discard the {} draft?", trip.city()),
                    format!(
                        "Only the {} edits will be lost. Keep the {} reminder.",
                        trip.city(),
                        record.saved.time(trip).unwrap()
                    ),
                    "Discard draft",
                    Msg::Discard(trip),
                    Msg::Dismiss,
                );
                ctx.push_overlay(
                    OverlayId::new(trip.id("discard")),
                    OverlaySpec::Confirm(confirm),
                );
            }
            Msg::Discard(trip) if trip == open && record.dirty() => {
                record.draft.clone_from(&record.saved);
                record.phase = Phase::Discarded;
            }
            Msg::Undo(trip) if trip == open && record.can_undo() => {
                let previous = record.previous.take().unwrap();
                record.undone = Some(std::mem::replace(&mut record.saved, previous));
                record.draft.clone_from(&record.saved);
                record.phase = Phase::Undone;
            }
            Msg::Redo(trip) if trip == open && record.can_redo() => {
                let undone = record.undone.take().unwrap();
                record.previous = Some(std::mem::replace(&mut record.saved, undone));
                record.draft.clone_from(&record.saved);
                record.phase = Phase::Saved;
            }
            _ => {}
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        self.page(ui)
    }

    fn feedback_view(&self) -> &'static str {
        self.open.key()
    }

    fn observe(&self) -> serde_json::Value {
        serde_json::json!({
            "open": self.open.key(), "requests": self.requests,
            "basel": self.record(Trip::Basel).observe(Trip::Basel),
            "zurich": self.record(Trip::Zurich).observe(Trip::Zurich),
        })
    }
}

fn main() {
    support::run(
        Settings {
            manual: std::env::args().any(|arg| arg == "--manual"),
            ..Settings::default()
        },
        "sable-settings",
    );
}
