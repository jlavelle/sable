//! One morning on platform 8. The 06:48 entry can grow while it is offscreen.
use super::*;

pub(super) const NOTE: &str = "The west lift is closed. Use the east lift by sector C.";

const START: &[(&str, &str, &str)] = &[
    (
        "06:43",
        "Lea",
        "Platform 8 handover. We have two school groups heading to Basel.",
    ),
    (
        "06:45",
        "Jo",
        "I’ve met the first group in the ticket hall.",
    ),
    (
        "06:46",
        "Lea",
        "Can you bring the smaller group to sector B?",
    ),
    ("06:48", "Jo", "Yes, I’ll meet them by the clock."),
    (
        "06:49",
        "Lea",
        "Please check the lifts before the 07:18 departure.",
    ),
    ("06:50", "Noah", NOTE),
    (
        "06:51",
        "Lea",
        "I’ll update the signs at the main entrance.",
    ),
    (
        "06:52",
        "Jo",
        "The clock is hard to see from the south doors. I’m by the kiosk.",
    ),
    (
        "06:53",
        "Noah",
        "Two passengers with bikes need space near the rear of the train.",
    ),
    ("06:54", "Jo", "I’ll leave a gap by the ramp."),
    (
        "06:55",
        "Lea",
        "The second group is here. They’re taking the stairs to sector B.",
    ),
    (
        "06:56",
        "Jo",
        "Their teacher has the seat numbers. I’m staying in the hall.",
    ),
    (
        "06:57",
        "Noah",
        "Coach 2 is just beside the stairs. There’s a clear path from here.",
    ),
    (
        "06:58",
        "Lea",
        "Has anyone seen a small blue notebook near the ticket machines?",
    ),
    (
        "06:59",
        "Jo",
        "Found it on the bench. I’ll take it to lost and found.",
    ),
    (
        "07:00",
        "Lea",
        "Thanks. The first group has reached the platform.",
    ),
    (
        "07:01",
        "Jo",
        "A family with a stroller is looking for an accessible route.",
    ),
    (
        "07:02",
        "Lea",
        "Can someone meet them and show them which lift to use?",
    ),
];
const ARRIVALS: &[(&str, &str, &str)] = &[
    (
        "07:03",
        "Noah",
        "Maintenance expects the west lift to reopen at noon.",
    ),
    (
        "07:04",
        "Lea",
        "The new signs are up outside the ticket hall.",
    ),
    (
        "07:05",
        "Noah",
        "The east lift is running. The platform is clear.",
    ),
];

pub(super) struct Entry {
    pub id: String,
    name: &'static str,
    pub text: String,
}

impl Entry {
    pub fn post(number: usize, text: String) -> Self {
        Self {
            id: format!("post-{number}"),
            name: "You",
            text,
        }
    }

    pub fn row(&self) -> (&str, El) {
        let stamp = if self.name == "You" { "Sent" } else { &self.id };
        let label = El::row(vec![
            El::typeset(Label, self.name),
            El::typeset(Caption, stamp),
        ]);
        (
            &self.id,
            El::spaced_stack(1., vec![label, El::typeset(Body, &self.text)]),
        )
    }
}

fn entries(lines: &'static [(&str, &str, &str)]) -> impl Iterator<Item = Entry> {
    lines.iter().map(|&(id, name, note)| Entry {
        id: id.into(),
        name,
        text: note.into(),
    })
}

pub(super) fn start() -> Vec<Entry> {
    entries(START).collect()
}

pub(super) fn deliver(log: &mut Vec<Entry>) {
    let earlier = log.iter_mut().find(|e| e.id == "06:48").unwrap();
    earlier.text.push_str(" The station clock above the information desk is under repair, so I’ll use the clock outside the ticket office by the south doors. Look for the yellow sign.");
    log.extend(entries(ARRIVALS));
}

pub(super) fn reset(log: &mut Vec<Entry>) {
    log.retain(|e| e.name == "You");
    log.splice(..0, entries(START));
}
