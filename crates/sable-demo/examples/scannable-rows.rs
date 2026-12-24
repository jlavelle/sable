//! Compare departures without losing the platform column to a longer destination.
#[path = "support/departures.rs"]
mod departures;
mod support;
#[cfg(test)]
#[path = "scannable-rows/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use departures::{Train, timetable};
use sable::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    OnTime,
    Cancelled,
    Delayed,
}
impl Service {
    fn label(self) -> &'static str {
        match self {
            Self::OnTime => "On time",
            Self::Cancelled => "Cancelled",
            Self::Delayed => "Delayed",
        }
    }
    fn badge(self) -> SableElement {
        let tone = match self {
            Self::OnTime => SableTone::Success,
            Self::Cancelled => SableTone::Danger,
            Self::Delayed => SableTone::Warning,
        };
        SableElement::badge(self.label(), tone)
    }
}

impl Train {
    fn service(self) -> Service {
        match self.id {
            "ic3" => Service::Cancelled,
            "ir15" => Service::Delayed,
            _ => Service::OnTime,
        }
    }
}
impl ModalItem for Train {
    type Key = &'static str;
    fn item_key(&self) -> Self::Key {
        self.id
    }
    fn search_haystack(&self) -> String {
        format!(
            "{}  {}  {}  Platform {}  {}",
            self.time,
            self.destination,
            self.code,
            self.platform,
            self.service().label()
        )
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

const TABLE: &str = "departures";
#[derive(Default)]
struct Board {
    updated: bool,
    open: Option<Train>,
}

#[derive(Clone, Copy)]
enum Msg {
    Update,
    Details(Train),
    Close,
    Clear,
}

fn digits(text: impl Into<String>) -> El {
    TypeStyle {
        figures: FigureStyle::Tabular,
        ..TypeStyle::new(Label)
    }
    .text(text)
}

impl Board {
    fn trains(&self) -> [Train; 6] {
        let mut rows = timetable();
        if self.updated {
            rows[3].destination = "Bern Wankdorf";
            rows[3].platform = 11;
        }
        rows
    }
    fn columns(wide: bool) -> TableSpec<Train, Msg> {
        type Col = TableColumn<Train, Msg>;
        let mut columns = vec![
            Col::new("time", "Time", |t| t.time.into())
                .width(if wide { 62. } else { 49. })
                .render(|t| digits(t.time))
                .sortable(|a, b| a.time.cmp(b.time)),
            Col::new("destination", "Destination", |t| t.destination.into())
                .sortable(|a, b| a.destination.cmp(b.destination)),
        ];
        if wide {
            columns.push(Col::new("train", "Train", |t| t.code.into()).width(74.));
        }
        columns.extend([
            Col::new("platform", if wide { "Platform" } else { "Plat." }, |t| {
                t.platform.to_string()
            })
            .width(if wide { 82. } else { 40. })
            .render(|t| digits(t.platform.to_string()))
            .sortable(|a, b| a.platform.cmp(&b.platform)),
            Col::new("status", "Status", |t| t.service().label().into())
                .width(if wide { 106. } else { 74. })
                .render(|t| t.service().badge()),
        ]);
        TableSpec::new(TABLE, columns)
    }
}
impl ModalApp for Board {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "departures",
            slug: "scannable-rows",
            title: "Scannable rows",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("departures:row:ic3")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind(
            'u',
            if self.updated {
                "Reset Bern"
            } else {
                "Update Bern"
            },
            Msg::Update,
        )
        .unwrap();
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Update => self.updated = !self.updated,
            Msg::Close => self.open = None,
            Msg::Clear => ctx.set_table_filter(TABLE, ""),
            Msg::Details(train) => {
                self.open = Some(train);
                ctx.open_modal(
                    OverlayId::new(format!("details:{}", train.id)),
                    CustomModalSpec::new(
                        format!("{}   ·   {}", train.code, train.time),
                        Msg::Close,
                        move |ui| {
                            let note = match train.service() {
                                Service::Cancelled => "This service will not run.",
                                Service::Delayed => "Departure delayed by 6 minutes.",
                                Service::OnTime => "Leaves at the scheduled time.",
                            };
                            let text = El::stack(vec![
                                El::typeset(Heading, train.destination),
                                El::spread(
                                    El::typeset(Body, format!("Platform {}", train.platform)),
                                    train.service().badge(),
                                ),
                                El::typeset(Label, note),
                            ]);
                            El::stack(vec![
                                ui.region("train", text),
                                ui.dismiss_button("back", "Back to departures"),
                            ])
                        },
                    )
                    .subtitle("Zürich HB · 14 May")
                    .width_px(360.),
                    "back",
                );
            }
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let wide = ui.pane_width() >= 540.;
        let short = ui.viewport_height() < 420.;
        let compact = ui.viewport_height() < 450. || !wide;
        let rows = self.trains();
        let columns = Self::columns(wide);
        let board = ui.table_with_options(
            &columns,
            &rows,
            TableOptions {
                compact,
                open_on_double_click: true,
                ..Default::default()
            },
            |t| Msg::Details(*t),
        );
        let heading = if wide {
            "Zürich HB departures"
        } else {
            "Zürich HB"
        };
        let title = El::typeset(if short { Heading } else { Title }, heading);
        let date = if short || wide || ui.pane_width() < 390. {
            "14 May"
        } else {
            "Departures  ·  14 May"
        };
        let header = El::row(vec![
            El::grow(title),
            El::typeset(Caption, date),
            El::column(
                105.,
                ui.action_button(
                    "update",
                    if self.updated {
                        "Reset Bern"
                    } else {
                        "Update Bern"
                    },
                    None,
                    Msg::Update,
                ),
            ),
        ]);
        let mut page = vec![header];
        if let Some(filter) = ui.table_filter(TABLE) {
            let count = ui.table_row_count(TABLE).unwrap_or_default();
            let label = if count == 0 {
                "No matches".into()
            } else {
                format!("{count} of 6")
            };
            let query = TypeStyle {
                fit: TextFit::End,
                ..TypeStyle::new(Label)
            }
            .text(format!("{label}   ·   Filter “{filter}”"));
            let filter = ui.region("filter", query);
            let clear = ui.table_filter_reset(TABLE, "clear", "Clear filter", Msg::Clear);
            page.push(El::min_height(30., El::spread(El::grow(filter), clear)));
        } else if !short {
            page.push(El::min_height(30., El::empty()));
        }
        // Leave room for all six rows, even when a filter hides some.
        page.push(El::limited_height(if compact { 242. } else { 286. }, board));
        El::centered_fill(840., El::padded_fill(El::fill_stack(page)))
    }
    fn observe(&self) -> serde_json::Value {
        let bern = self.trains()[3];
        serde_json::json!({
            "updated":self.updated,"bern":bern.destination,"bern_platform":bern.platform,
            "open":self.open.map(|t|t.code),"platform":self.open.map(|t|t.platform),"status":self.open.map(|t|t.service().label())
        })
    }
}
fn main() {
    support::run(Board::default(), "sable-scannable-rows");
}
