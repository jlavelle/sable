/// A line of the handbook, with the number of another one it refers to.
#[derive(Clone)]
pub struct Line {
    pub number: usize,
    pub part: String,
    pub text: String,
    pub see: Option<usize>,
}

const STATIONS: [&str; 12] = [
    "Aarau",
    "Basel",
    "Bern",
    "Biel",
    "Chur",
    "Genf",
    "Lausanne",
    "Luzern",
    "Olten",
    "Thun",
    "Winterthur",
    "Zürich",
];

/// Forty lines for each station. The fourth line of a part sends the reader
/// to the lift rules of the next station.
pub fn handbook() -> Vec<Line> {
    let mut lines = Vec::new();
    for (index, station) in STATIONS.iter().enumerate() {
        let next = STATIONS.get(index + 1);
        let start = lines.len();
        let doors = 1 + index % 3;
        let mut add = |text: String, see: Option<usize>| {
            lines.push(Line {
                number: lines.len() + 1,
                part: (*station).into(),
                text,
                see,
            });
        };
        add(
            format!("Unlock door {doors} from the street side at 04:50."),
            None,
        );
        add(
            "Switch on the platform lights before the escalators.".into(),
            None,
        );
        add(
            "Ride each lift once to the platform and back. If a lift stops between floors, \
             ring the bell, wait for the control room to answer and stay in the lift."
                .into(),
            None,
        );
        let lift = "Report a broken lift before the first train.";
        add(lift.into(), next.map(|_| start + 40 + 3));
        add(String::new(), None);
        for platform in 1..=7 {
            add(
                format!("Platform {platform}: compare the clock with your phone."),
                None,
            );
            add(
                format!(
                    "Platform {platform}: read the first three departures aloud. They must match \
                     the printed timetable, with the same train numbers and the same sectors."
                ),
                None,
            );
            add(
                format!("Platform {platform}: pick up anything on the yellow line."),
                None,
            );
            add(
                format!("Platform {platform}: test the speaker at half volume."),
                None,
            );
            add(String::new(), None);
        }
    }
    lines
}
