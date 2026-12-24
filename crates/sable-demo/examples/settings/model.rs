//! The opened trip is a navigation choice. Only a matching reply can commit a draft.
use super::delivery::{DESTINATIONS, Delivery, Device, PHONES};
use super::minutes::valid_minutes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trip {
    Basel,
    Zurich,
}

pub(super) const TRIPS: [Trip; 2] = [Trip::Basel, Trip::Zurich];

impl Trip {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Basel => "basel",
            Self::Zurich => "zurich",
        }
    }

    pub(super) fn city(self) -> &'static str {
        match self {
            Self::Basel => "Basel",
            Self::Zurich => "Zürich",
        }
    }

    pub(super) fn id(self, field: &str) -> String {
        format!("{}:{field}", self.key())
    }

    pub(super) fn minutes_id(self) -> &'static str {
        match self {
            Self::Basel => "basel:minutes",
            Self::Zurich => "zurich:minutes",
        }
    }

    pub(super) fn message_id(self) -> &'static str {
        match self {
            Self::Basel => "basel:message",
            Self::Zurich => "zurich:message",
        }
    }

    pub(super) fn time(self, before: u8) -> String {
        let departure: u16 = match self {
            Self::Basel => 7 * 60 + 18,
            Self::Zurich => 17 * 60 + 42,
        };
        let at = departure - u16::from(before);
        format!("{:02}:{:02}", at / 60, at % 60)
    }

    pub(super) fn initial(self) -> Record {
        let saved = match self {
            Self::Basel => Reminder {
                minutes: "5".into(),
                note: "Meet by the lift at platform 8.".into(),
                delivery: Delivery::default(),
            },
            Self::Zurich => Reminder {
                minutes: "15".into(),
                note: "Meet at the station clock.".into(),
                delivery: Delivery {
                    destination: "phone",
                    phone: PHONES[1],
                    changes: false,
                },
            },
        };
        Record {
            draft: saved.clone(),
            saved,
            phase: Phase::Idle,
            previous: None,
            undone: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reminder {
    pub minutes: String,
    pub note: String,
    pub delivery: Delivery,
}

#[derive(Clone)]
pub(super) enum Change {
    Minutes(String),
    Note(String),
    Select(String),
    Alerts,
    Phone(Device),
}

impl Reminder {
    pub(super) fn time(&self, trip: Trip) -> Option<String> {
        valid_minutes(&self.minutes).map(|m| trip.time(m))
    }

    pub(super) fn observe(&self, trip: Trip) -> serde_json::Value {
        serde_json::json!({
            "at": self.time(trip),
            "delivery": self.delivery.observe(),
            "lines": self.note.split('\n').count(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Idle,
    Saving(u64),
    Failed,
    Cancelled,
    Saved,
    Undone,
    Discarded,
}

impl Phase {
    pub(super) fn save_label(self, trip: Trip, valid: bool) -> String {
        if !valid {
            "Fix minutes".to_owned()
        } else if self == Phase::Failed {
            format!("Retry {}", trip.city())
        } else {
            format!("Save {}", trip.city())
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub saved: Reminder,
    pub draft: Reminder,
    pub phase: Phase,
    pub previous: Option<Reminder>,
    pub undone: Option<Reminder>,
}

impl Record {
    pub(super) fn dirty(&self) -> bool {
        self.saved != self.draft
    }

    pub(super) fn can_undo(&self) -> bool {
        self.previous.is_some() && !self.dirty() && self.request().is_none()
    }

    pub(super) fn can_redo(&self) -> bool {
        self.undone.is_some() && !self.dirty() && self.request().is_none()
    }

    pub(super) fn request(&self) -> Option<u64> {
        if let Phase::Saving(id) = self.phase {
            Some(id)
        } else {
            None
        }
    }

    pub(super) fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Idle if self.dirty() => "draft",
            Phase::Idle => "active",
            Phase::Saving(_) => "saving",
            Phase::Failed => "failed",
            Phase::Cancelled => "cancelled",
            Phase::Saved => "saved",
            Phase::Undone => "undone",
            Phase::Discarded => "discarded",
        }
    }

    pub(super) fn change(&mut self, change: Change) {
        // The submitted draft is read-only while the other trip remains editable.
        if self.request().is_some() {
            return;
        }
        let draft = &mut self.draft;
        let delivery = &mut draft.delivery;
        match change {
            Change::Minutes(text) => {
                let value = valid_minutes(&text).map(|m| m.to_string()).unwrap_or(text);
                if value == draft.minutes {
                    return;
                }
                draft.minutes = value;
            }
            Change::Note(note) if note != draft.note => draft.note = note,
            Change::Alerts => delivery.changes = !delivery.changes,
            Change::Select(id) => {
                let Some(&(key, _)) = DESTINATIONS.iter().find(|(key, _)| *key == id) else {
                    return;
                };
                if key == delivery.destination {
                    return;
                }
                delivery.destination = key;
                if !delivery.sends_to_phone() {
                    // A hidden picker must never be the sole reason to save.
                    delivery.phone = self.saved.delivery.phone;
                }
            }
            Change::Phone(phone) if delivery.sends_to_phone() && phone != delivery.phone => {
                delivery.phone = phone
            }
            _ => return,
        }
        self.phase = self.after_edit(self.dirty());
    }

    pub(super) fn after_edit(&self, dirty: bool) -> Phase {
        if self.previous.is_some() && !dirty {
            Phase::Saved
        } else {
            Phase::Idle
        }
    }

    pub(super) fn reply(&mut self, request: u64, success: bool) {
        if self.request() != Some(request) {
            return;
        }
        self.phase = if success {
            self.previous = Some(std::mem::replace(&mut self.saved, self.draft.clone()));
            self.undone = None;
            Phase::Saved
        } else {
            Phase::Failed
        };
    }

    pub(super) fn observe(&self, trip: Trip) -> serde_json::Value {
        serde_json::json!({
            "phase":self.phase_name(), "request":self.request(), "can_undo":self.can_undo(),
            "saved":self.saved.observe(trip), "draft":self.draft.observe(trip),
            "changed_note":self.draft.note != self.saved.note,
        })
    }
}
