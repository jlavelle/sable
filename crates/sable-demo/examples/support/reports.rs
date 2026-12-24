//! Morning reports used by both the inbox and desk assignment examples.
pub(super) type Id = u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Bag,
    Book,
    Keys,
}

#[derive(Clone, Copy)]
pub(super) struct Report {
    pub number: Id,
    pub title: &'static str,
    pub name: &'static str,
    pub train: &'static str,
    pub time: &'static str,
    pub kind: Kind,
    pub note: &'static str,
}

pub(super) const MORNING: [Report; 6] = [
    Report {
        number: 185,
        title: "Black backpack",
        name: "Eli Park",
        train: "IR 26",
        time: "09:04",
        kind: Kind::Bag,
        note: "I left a black backpack in the quiet carriage. There’s a silver water bottle in the side pocket.",
    },
    Report {
        number: 184,
        title: "Black backpack",
        name: "Maya Chen",
        train: "IC 108",
        time: "08:52",
        kind: Kind::Bag,
        note: "I left my backpack on the rack above seat 24 in coach 3. Has anyone handed it in?",
    },
    Report {
        number: 183,
        title: "Blue notebook",
        name: "Jules Martin",
        train: "IC 108",
        time: "08:41",
        kind: Kind::Book,
        note: "A small blue notebook slipped under the window seat on the train from Zürich. My name is on the first page.",
    },
    Report {
        number: 182,
        title: "Bike keys",
        name: "Rosa Ortiz",
        train: "IC 61",
        time: "08:26",
        kind: Kind::Keys,
        note: "I lost my bike keys near the luggage racks. The key ring has a brass bell on it.",
    },
    Report {
        number: 181,
        title: "Red suitcase",
        name: "Leon Fischer",
        train: "IR 26",
        time: "08:14",
        kind: Kind::Bag,
        note: "I took the wrong red suitcase from the rack. I have left it with the platform staff. Can you help me find mine?",
    },
    Report {
        number: 180,
        title: "Guidebook",
        name: "Ana Silva",
        train: "IC 61",
        time: "07:38",
        kind: Kind::Book,
        note: "I left a guidebook to the Alps in coach 2. There are handwritten notes inside the cover.",
    },
];
