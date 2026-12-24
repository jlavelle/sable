use super::*;
use SableElement as El;
use TextRole::*;

fn train_row(row: Option<&Train>, narrow: bool) -> El {
    let role = if row.is_none() {
        Caption
    } else if narrow {
        Label
    } else {
        Body
    };
    let column = |text: &str| {
        TypeStyle {
            figures: FigureStyle::Tabular,
            fit: TextFit::End,
            ..TypeStyle::new(role)
        }
        .text(text)
    };
    let (time, code, to, platform) = if let Some(t) = row {
        (t.time, t.code, t.destination, t.platform.to_string())
    } else {
        ("Time", "Train", "Destination", "Platform".into())
    };
    El::row(vec![
        El::column(if narrow { 48. } else { 76. }, column(time)),
        El::column(if narrow { 52. } else { 74. }, column(code)),
        El::grow(column(to)),
        El::column(
            if narrow { 58. } else { 78. },
            TypeStyle {
                align: TypeAlign::Right,
                figures: FigureStyle::Tabular,
                ..TypeStyle::new(role)
            }
            .text(platform),
        ),
    ])
}

impl Board {
    fn status(&self, ui: &mut UiFrame<Msg>) -> El {
        use SableTone::*;
        let (text, tone) = match (self.phase, self.saved) {
            (Phase::Ready, _) => ("Loaded", Success),
            (Phase::Stopped, _) => ("Check stopped", Neutral),
            (Phase::Pending, None) => ("Connecting", Info),
            (Phase::Pending, Some(_)) => ("Refreshing", Info),
            (Phase::Failed, None) => ("Offline", Danger),
            (Phase::Failed, Some(_)) => ("Refresh failed", Warning),
        };
        let note = match (self.phase, self.saved) {
            (Phase::Ready, Some(s)) => format!("Checked at {}", s.stamp()),
            (_, Some(s)) if ui.pane_width() < 420. => format!("{} · Unconfirmed", s.stamp()),
            (_, Some(s)) => format!("{} schedule  ·  Verify at station", s.stamp()),
            (_, None) => "No saved data".into(),
        };
        let receipt = ui.region(
            "receipt",
            El::spaced_stack(2., vec![El::status(text, tone), El::typeset(Caption, note)]),
        );
        let (label, action) = self.command();
        let button = ui.action_button("check", label, None, action);
        El::surface(
            SurfaceRole::Sunken,
            El::padded(El::spread_top(
                El::grow(El::min_height(42., receipt)),
                El::column(86., button),
            )),
        )
    }

    fn results(&self, ui: &UiFrame<Msg>, text: &str, narrow: bool) -> El {
        let rows = self.matching(text);
        if rows.is_empty() {
            let (title, hint) = match (self.saved, self.phase) {
                (None, Phase::Pending) => ("Loading departures", "Waiting for the first schedule."),
                (None, Phase::Stopped) => ("Check stopped", "Retry to load the timetable."),
                (None, _) => ("Schedule unavailable", "Check your connection and retry."),
                (Some(Schedule::Empty), Phase::Ready) => (
                    "No departures today",
                    "The station returned an empty schedule.",
                ),
                (Some(Schedule::Empty), _) => {
                    ("Last schedule empty", "New departures are unconfirmed.")
                }
                (_, Phase::Ready) => (
                    "No matching trains",
                    "Change the destination or clear the filter.",
                ),
                _ => (
                    "No matches in saved data",
                    "Current departures are unconfirmed.",
                ),
            };
            return ui.region(
                "message",
                El::spaced_stack(
                    4.,
                    vec![El::typeset(Heading, title), El::typeset(Label, hint)],
                ),
            );
        }
        let mut items = vec![train_row(None, narrow)];
        for train in rows {
            items.push(ui.region(train.id, train_row(Some(&train), narrow)));
        }
        El::spaced_stack(if narrow { 8. } else { 12. }, items)
    }

    pub(super) fn board(&self, ui: &mut UiFrame<Msg>) -> El {
        let narrow = ui.pane_width() < 490. || ui.viewport_height() < 420.;
        let title = El::spaced_stack(
            0.,
            vec![
                El::typeset(if narrow { Heading } else { Title }, "Platform check"),
                El::typeset(Caption, "Zürich HB   ·   07:14"),
            ],
        );
        let heading = El::spread_top(
            El::grow(title),
            ui.action_button("events", "Events", None, Msg::Events),
        );
        let filter = ui.vim_editor("destination", &self.destination);
        let input = filter.single_line(ui, "Destination", Msg::Edit);
        let clear = if filter.value().is_empty() {
            El::empty()
        } else {
            ui.action_button("clear", "Clear", None, Msg::Clear)
        };
        let query = El::row(vec![
            El::typeset(Label, "Destination"),
            El::grow(input),
            El::column(64., El::min_height(29., clear)),
        ]);
        let list = ui.scroll_area("departures", |ui| self.results(ui, filter.value(), narrow));
        let page = El::spaced_fill_stack(
            if narrow { 6. } else { 14. },
            vec![
                heading,
                query,
                El::limited_height(if narrow { 136. } else { 168. }, list),
                self.status(ui),
            ],
        );
        El::centered_fill(660., El::padded_fill(page))
    }
}
