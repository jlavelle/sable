//! Linked devices shared by the delivery form and the reminder settings.
use sable::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Device {
    pub(super) key: &'static str,
    pub(super) name: &'static str,
}

pub(super) const PHONES: [Device; 4] = [
    Device {
        key: "personal",
        name: "Personal phone",
    },
    Device {
        key: "work",
        name: "Work phone",
    },
    Device {
        key: "travel",
        name: "Travel phone",
    },
    Device {
        key: "spare",
        name: "Spare phone",
    },
];

impl ModalItem for Device {
    type Key = &'static str;
    fn item_key(&self) -> Self::Key {
        self.key
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::inline(self.name)
    }
    fn search_haystack(&self) -> String {
        self.name.to_lowercase()
    }
}

pub(super) const DESTINATIONS: &[(&str, &str)] =
    &[("desktop", "Desktop"), ("phone", "Phone"), ("both", "Both")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Delivery {
    pub(super) destination: &'static str,
    pub(super) changes: bool,
    pub(super) phone: Device,
}

impl Default for Delivery {
    fn default() -> Self {
        Self {
            destination: "desktop",
            changes: true,
            phone: PHONES[0],
        }
    }
}

impl Delivery {
    pub(super) fn sends_to_phone(self) -> bool {
        self.destination != "desktop"
    }

    pub(super) fn describe(self) -> String {
        match self.destination {
            "phone" => self.phone.name.to_owned(),
            "both" => format!("Desktop and {}", self.phone.name.to_lowercase()),
            _ => "Desktop".to_owned(),
        }
    }

    pub(super) fn picker<M: Clone + 'static>(
        self,
        choose: impl Fn(Device) -> M + 'static,
        dismiss: M,
    ) -> OverlaySpec<M> {
        OverlaySpec::Picker(
            PickerSpec::from_items(
                "Choose a phone",
                "Search linked phones",
                &PHONES,
                |phone| choose(*phone),
                dismiss,
            )
            .with_active_key(self.phone.key),
        )
    }

    pub(super) fn observe(self) -> serde_json::Value {
        serde_json::json!({
            "destination":self.destination,"changes":self.changes,
            "phone":self.sends_to_phone().then_some(self.phone.key),
        })
    }
}
