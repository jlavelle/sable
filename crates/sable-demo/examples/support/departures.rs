//! Shared 14 May timetable. The two boards receive different service updates.

#[derive(Clone, Copy)]
pub struct Train {
    pub id: &'static str,
    pub time: &'static str,
    pub code: &'static str,
    pub destination: &'static str,
    pub platform: u8,
}
pub fn timetable() -> [Train; 6] {
    [
        ("ic108", "07:18", "IC 108", "Basel SBB", 8),
        ("ir26", "07:20", "IR 26", "Luzern", 4),
        ("ic3", "07:24", "IC 3", "Basel SBB", 6),
        ("ir15", "07:27", "IR 15", "Bern", 7),
        ("ir36", "07:31", "IR 36", "Basel SBB", 12),
        ("ic109", "07:36", "IC 109", "Chur", 3),
    ]
    .map(|(id, time, code, destination, platform)| Train {
        id,
        time,
        code,
        destination,
        platform,
    })
}
