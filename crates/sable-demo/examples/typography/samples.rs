pub(super) const TITLE: &str = "A quieter morning on the platform";
pub(super) const INTRO: &str = "At 06:42 the first train pulled in. From the far end of the platform, the new departure board was easy to read. From the ticket hall, the smallest line disappeared in the glare.";
pub(super) const COMPARISON: &str = "Platform 8 changed";
pub(super) const FOLLOW_UP: &str = "Return at dusk and check both approaches. Can someone looking up from a ticket find the right platform before the board changes again?";
pub(super) const HEADING: &str = "What changed";
pub(super) const BODY: &str = "We moved the destination above the departure time and gave each train its own line. The platform number stays in the same place as the board updates, so passengers can follow one journey through a delay.";
pub(super) const ROUTE: &str = "07:18   IC 108   Zürich HB → Basel SBB";
pub(super) const CODE: &str = r#"fn arrival_time(minutes: u32, delay: u32) -> String {
    let total = (minutes + delay) % 1440;
    format!("{:02}:{:02}", total / 60, total % 60)
}"#;
pub(super) const NOTE: &str = "Platform 8  ·  6 minutes late";
pub(super) const LABEL: &str = "Field notes   /   07";

use super::{Msg, ParagraphSpan, SpanStyle::*, TextSpan};

pub(super) const FILES: [&str; 2] = [
    "departures_2026-05-14_0718_zurich_hb_intercity_morning_timetable_passenger_information_platform_update_IC-108_basel-sbb.json",
    "departures_2026-05-14_0718_zurich_hb_intercity_morning_timetable_passenger_information_platform_update_IC-109_basel-bad.json",
];
pub(super) const URL: &str =
    "https://example.org/stations/zurich/departures?service=IC108&platform=8&destination=Basel-SBB";
pub(super) const LONG_SOURCE: &str = r#"let departure = schedule.find("Zürich HB", "Basel SBB", "07:18").filter(|train| train.platform == 8);"#;

pub(super) const DETAILS: &str = "View platform details";
pub(super) fn notice_spans() -> Vec<ParagraphSpan<Msg>> {
    let mut spans: Vec<_> = [
        TextSpan::new(Plain, "The "),
        TextSpan::new(Code, "IC 108"),
        TextSpan::new(Plain, " to Basel SBB has moved from "),
        TextSpan::new(Removed, "platform 4"),
        TextSpan::new(Plain, " to "),
        TextSpan::new(Strong, "platform 8"),
        TextSpan::new(Plain, ". Boarding closes "),
        TextSpan::new(Emphasis, "two minutes"),
        TextSpan::new(Plain, " before "),
        TextSpan::new(Mark, "07:18"),
        TextSpan::new(Plain, ". "),
    ]
    .map(ParagraphSpan::from)
    .into();
    spans.extend([
        ParagraphSpan::link("details", DETAILS, Msg::Details),
        TextSpan::new(Plain, ".").into(),
    ]);
    spans
}
#[cfg(test)]
pub(super) fn notice_text() -> String {
    notice_spans().iter().map(ParagraphSpan::text).collect()
}

pub(super) const SCRIPTS: [(&str, &str, &str); 8] = [
    (
        "Latin",
        "Café   /   Cafe\u{301}   ·   Å   /   A\u{30a}   ·   Łódź   Straße",
        "e\u{301}",
    ),
    (
        "Japanese",
        "京都駅から東京駅までの新幹線は八番線から発車します。次の停車駅は名古屋です。",
        "八番線",
    ),
    (
        "Arabic",
        "القطار IC 108 إلى بازل يغادر من الرصيف ٨ الساعة 07:18",
        "IC 108",
    ),
    (
        "Hebrew",
        "רכבת IC 108 לבזל יוצאת מרציף 8 בשעה 07:18",
        "IC 108",
    ),
    (
        "Hindi and Thai",
        "हिन्दी   क्षितिज   •   สถานีรถไฟ   กำลังเดินทาง",
        "क्षि",
    ),
    (
        "Joined emoji and flags",
        "👩🏽‍💻   👨‍👩‍👦   🇨🇭   🇯🇵   👍🏿   🏳️‍🌈",
        "👩🏽‍💻",
    ),
    (
        "Nonbreaking spaces",
        "07:18   ·   IC\u{a0}108   ·   42\u{a0}km   ·   12\u{202f}345,67\u{a0}€",
        "42\u{a0}km",
    ),
    (
        "Long destination",
        "Internationaler Fernverkehr über Zürich Hauptbahnhof nach Basel Badischer Bahnhof",
        "Zürich",
    ),
];
pub(super) fn departures(
    updated: bool,
) -> [(&'static str, &'static str, &'static str, &'static str); 3] {
    [
        (
            "Basel SBB",
            "8",
            if updated { "20:08" } else { "11:11" },
            "18.50",
        ),
        ("Luzern", "12", "12:42", "9.00"),
        ("Genève", "3", "13:05", "102.75"),
    ]
}
