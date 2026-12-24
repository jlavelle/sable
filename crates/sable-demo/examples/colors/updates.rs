use super::*;

pub(super) struct Train {
    pub(super) id: &'static str,
    train: &'static str,
    to: &'static str,
    time: &'static str,
    state: &'static str,
    tone: SableTone,
    summary: &'static str,
    detail: &'static str,
}

pub(super) const TRAINS: [Train; 4] = [
    Train {
        id: "ir16",
        train: "IR 16",
        to: "Bern",
        time: "07:04",
        state: "Sent",
        tone: SableTone::Success,
        summary: "Both displays now show platform 12.",
        detail: "The board now shows platform 12. Both concourse displays confirmed the update.",
    },
    Train {
        id: "re37",
        train: "RE 37",
        to: "Aarau",
        time: "07:09",
        state: "Queued",
        tone: SableTone::Info,
        summary: "Platform 6 will appear when the track is clear.",
        detail: "The update to platform 6 will be sent when the previous train departs.",
    },
    Train {
        id: "ic109",
        train: "IC 109",
        to: "Chur",
        time: "07:13",
        state: "Delayed",
        tone: SableTone::Warning,
        summary: "The board is missing the six-minute delay.",
        detail: "Departure is six minutes late. The board still shows the scheduled time.",
    },
    Train {
        id: "ic108",
        train: "IC 108",
        to: "Basel SBB",
        time: "07:18",
        state: "Failed",
        tone: SableTone::Danger,
        summary: "Platform 8 confirmed. The board still shows 4.",
        detail: "The train leaves from platform 8. The board still shows platform 4 because the update failed.",
    },
];

#[derive(Clone, Copy)]
struct Row {
    index: usize,
    open: bool,
    dots: bool,
}

impl Row {
    fn train(&self) -> &'static Train {
        &TRAINS[self.index]
    }
    fn state(&self) -> El {
        let t = self.train();
        if self.dots {
            El::status(t.state, t.tone)
        } else {
            El::badge(t.state, t.tone)
        }
    }
}
impl ModalItem for Row {
    type Key = &'static str;
    fn item_key(&self) -> Self::Key {
        self.train().id
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
    fn search_haystack(&self) -> String {
        let t = self.train();
        format!("{}  {}  {}  {}", t.time, t.train, t.to, t.state)
    }
}
const BUTTON_ROW: f32 = 30.;

impl Colors {
    pub(super) fn updates(&self, ui: &mut UiFrame<Msg>) -> El {
        let compact = ui.viewport_width() < 585.;
        let short = ui.viewport_height() < 500.;
        let rows = [0, 1, 2, 3].map(|index| Row {
            index,
            open: self.open == index,
            dots: self.dots,
        });
        type Column = TableColumn<Row, Msg>;
        let mut columns = vec![
            Column::new("train", "Train", |r| r.train().train.into()).width(if compact {
                60.
            } else {
                88.
            }),
        ];
        if !compact {
            columns.push(Column::new("time", "Time", |r| r.train().time.into()).width(74.));
            columns.push(Column::new("to", "Destination", |r| r.train().to.into()));
        }
        columns.extend([
            Column::new("state", "Status", |r| r.train().state.into())
                .width(if compact { 86. } else { 118. })
                .render(Row::state),
            Column::new("open", "Detail", |r| {
                if r.open { "Open" } else { "—" }.into()
            })
            .width(if compact { 65. } else { 88. })
            .render(|r| {
                if r.open {
                    El::typeset(Label, "Open")
                } else {
                    El::typeset(Label, "—")
                }
            }),
        ]);
        let board = ui.table_with_tone(
            &TableSpec::new("updates", columns),
            &rows,
            |row, state| match self.emphasis {
                1 if state.marked => Some(SableTone::Accent),
                2 if row.train().tone == SableTone::Danger => Some(SableTone::Danger),
                _ => None,
            },
            |row| Msg::Open(row.index),
        );
        let filter = ui.table_filter("updates").map(|query| {
            let style = TypeStyle {
                fit: TextFit::End,
                ..TypeStyle::new(Label)
            };
            let text = if ui.table_row_count("updates") == Some(0) {
                format!("No trains match “{query}”")
            } else {
                format!("Filter “{query}”")
            };
            ui.region("filter", style.text(text))
        });
        let mut filter_bar = filter.map(|filter| {
            El::spread(
                El::grow(filter),
                ui.table_filter_reset("updates", "clear-filter", "Clear filter", Msg::ClearFilter),
            )
        });
        let open = &rows[self.open];
        let t = open.train();
        let title = if short {
            El::typeset(Label, "Board updates")
        } else {
            El::typeset(
                if compact { Heading } else { Title },
                if compact { "Updates" } else { "Board updates" },
            )
        };
        // The filter takes over an existing row, so the table stays put.
        let narrow_filter = if compact && short {
            filter_bar.take()
        } else {
            None
        };
        let title = if short && !compact {
            filter_bar.take().unwrap_or(title)
        } else {
            title
        };
        let heading = narrow_filter.unwrap_or_else(|| {
            El::row(vec![
                El::grow(title),
                ui.action_button(
                    "emphasis",
                    format!("{}  (,p)", EMPHASIS[self.emphasis]),
                    None,
                    Msg::Emphasis,
                ),
                ui.action_button(
                    "status-style",
                    if self.dots {
                        "Badges  (,s)"
                    } else {
                        "Dots  (,s)"
                    },
                    None,
                    Msg::Dots,
                ),
            ])
        });
        let name = format!("{}   ·   {}   ·   {}", t.train, t.to, t.time);
        let detail = ui.feedback_region(
            "detail",
            El::card(
                "",
                El::spaced_stack(
                    if short { 3. } else { 8. },
                    vec![
                        El::spread(
                            El::typeset(if short { Label } else { Heading }, name),
                            open.state(),
                        ),
                        if short {
                            El::typeset(Label, t.summary)
                        } else {
                            El::typeset(Body, t.detail)
                        },
                    ],
                ),
                None,
            ),
        );
        let mut children = vec![heading];
        if let Some(filter) = filter_bar {
            children.push(El::min_height(BUTTON_ROW, filter));
        } else if !short {
            children.push(El::min_height(BUTTON_ROW, El::empty()));
        }
        children.extend([El::limited_height(205., board), detail]);
        let column = El::fill_stack(children);
        if short {
            El::centered_fill(WIDTH - 24., column)
        } else {
            El::centered_fill(WIDTH, El::padded_fill(column))
        }
    }
}
