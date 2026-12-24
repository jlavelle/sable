//! A single technical note. Read the incident, inspect the input and copy the correction.
mod support;
#[cfg(test)]
#[path = "document/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;

const WIDTH: f32 = 728.;
const ORIGINAL: &str = include_str!("document/update.json");

#[derive(serde::Deserialize, Debug)]
struct Departure {
    platform: u16,
}

fn decode(json: &str) -> serde_json::Result<Departure> {
    serde_json::from_str(json)
}

struct Report {
    wrap: bool,
    highlight: bool,
    expanded: bool,
    corrected: String,
    diagnostic: serde_json::Error,
}

impl Default for Report {
    fn default() -> Self {
        Self {
            wrap: true,
            highlight: true,
            expanded: false,
            corrected: ORIGINAL.replacen(r#""platform": "8""#, r#""platform": 8"#, 1),
            diagnostic: decode(ORIGINAL).expect_err("the sample should fail its platform check"),
        }
    }
}

#[derive(Clone)]
enum Msg {
    Wrap,
    Highlight,
    Output,
    CopyOriginal,
    CopyCorrection,
}

impl Report {
    fn toolbar(&self, ui: &mut UiFrame<Msg>) -> El {
        let compact = ui.viewport_width() < 500.;
        let wrap = ui.toggle(
            "wrap",
            if compact {
                "Wrap  (,w)"
            } else {
                "Wrap lines  (,w)"
            },
            self.wrap,
            Msg::Wrap,
        );
        let syntax = ui.toggle("syntax", "Syntax  (,s)", self.highlight, Msg::Highlight);
        El::centered(WIDTH - 24., El::row(vec![wrap, syntax]))
    }

    fn intro(&self, ui: &UiFrame<Msg>) -> El {
        let meta = El::spread(
            El::typeset(Label, "IC 108   /   Zürich HB to Basel SBB   /   07:18"),
            El::badge("Failed", SableTone::Danger),
        );
        let title = El::typeset(
            if ui.viewport_width() < 360. {
                Heading
            } else {
                Title
            },
            "Why the board showed 4",
        );
        let lead = TypeStyle::new(Body).paragraph(vec![
            TextSpan::new(SpanStyle::Plain, "At 07:10 dispatch moved the train to "),
            TextSpan::new(SpanStyle::Strong, "platform 8"),
            TextSpan::new(
                SpanStyle::Plain,
                ". A minute later the board rejected the update. Both displays kept showing ",
            ),
            TextSpan::new(SpanStyle::Strong, "platform 4"),
            TextSpan::new(SpanStyle::Plain, "."),
        ]);
        ui.feedback_region(
            "introduction",
            El::spaced_stack(8., vec![meta, title, lead]),
        )
    }

    fn source(&self, ui: &mut UiFrame<Msg>) -> El {
        let line = self.diagnostic.line();
        let options = SourceOptions {
            syntax: if self.highlight {
                SourceSyntax::Json
            } else {
                SourceSyntax::Plain
            },
            view: if self.wrap {
                SourceView::Wrap
            } else {
                SourceView::Pan(0)
            },
            numbered: Some(CodeBlockOptions::new().mark_lines(line..=line)),
            ..Default::default()
        };
        let button = ui.action_button(
            "copy-original",
            "Copy original",
            Some(YankPayload::inline(ORIGINAL)),
            Msg::CopyOriginal,
        );
        let header = El::spread(El::typeset(Heading, "Rejected update"), button);
        let code = El::source_with_options("update", ORIGINAL, options);
        let panel = El::surface(
            SurfaceRole::Deep,
            El::padded(El::stack(vec![El::typeset(Caption, "update.json"), code])),
        );
        El::stack(vec![header, ui.region("update", panel)])
    }

    fn diagnosis(&self, ui: &mut UiFrame<Msg>) -> El {
        let compact = ui.viewport_height() < 320.;
        let toggle = match (self.expanded, compact) {
            (true, true) => "Hide output",
            (false, true) => "Show output",
            (true, false) => "Hide decoder output",
            (false, false) => "Show decoder output",
        };
        let detail = ui.link_paragraph(
            "diagnosis",
            TypeStyle::new(if compact { Label } else { Body }),
            vec![
                TextSpan::new(
                    SpanStyle::Strong,
                    format!("Line {}. ", self.diagnostic.line()),
                )
                .into(),
                TextSpan::new(SpanStyle::Code, "\"8\"").into(),
                TextSpan::new(
                    SpanStyle::Plain,
                    if compact {
                        " is text. Use "
                    } else {
                        " is text. The board expects the number "
                    },
                )
                .into(),
                TextSpan::new(SpanStyle::Code, "8").into(),
                TextSpan::new(SpanStyle::Plain, ".  ").into(),
                ParagraphSpan::link("output", toggle, Msg::Output),
            ],
        );
        let mut lines = vec![detail];
        if self.expanded {
            let output = El::source(
                "diagnostic",
                self.diagnostic.to_string(),
                SourceView::Wrap,
                if compact { 12. / 14. } else { 13. / 14. },
            );
            lines.push(ui.feedback_region(
                "decoder",
                El::surface(SurfaceRole::Deep, El::padded(output)),
            ));
        }
        if compact {
            let body = ui.region("reason", El::spaced_stack(3., lines));
            El::surface(SurfaceRole::Sunken, body)
        } else {
            ui.region(
                "reason",
                El::surface(SurfaceRole::Sunken, El::padded(El::stack(lines))),
            )
        }
    }

    fn correction(&self, ui: &mut UiFrame<Msg>) -> El {
        let options = SourceOptions {
            syntax: if self.highlight {
                SourceSyntax::Diff
            } else {
                SourceSyntax::Plain
            },
            ..Default::default()
        };
        let patch = ORIGINAL
            .lines()
            .zip(self.corrected.lines())
            .filter(|(before, after)| before != after)
            .map(|(before, after)| format!("-{before}\n+{after}\n"))
            .collect::<String>();
        let change = El::source_with_options("change", patch, options);
        let diff = ui.feedback_region("change", El::surface(SurfaceRole::Deep, El::padded(change)));
        let check = match decode(&self.corrected) {
            Ok(departure) => El::badge(
                format!("Platform {} valid", departure.platform),
                SableTone::Success,
            ),
            Err(_) => El::badge("Invalid", SableTone::Danger),
        };
        let copy = ui.action_button(
            "copy-fix",
            if ui.viewport_width() < 385. {
                "Copy fix  (,y)"
            } else {
                "Copy corrected JSON  (,y)"
            },
            Some(YankPayload::inline(self.corrected.clone())),
            Msg::CopyCorrection,
        );
        El::stack(vec![
            El::typeset(Heading, "Remove the quotes"),
            diff,
            El::typeset(
                Caption,
                "Only the platform was checked. No update was sent.",
            ),
            El::spread(check, copy),
        ])
    }

    fn article(&self, ui: &mut UiFrame<Msg>) -> El {
        let intro = self.intro(ui);
        let update = self.source(ui);
        let reason = self.diagnosis(ui);
        let fix = self.correction(ui);
        let fix = ui.feedback_region("correction", fix);
        El::measure(
            WIDTH,
            El::spaced_stack(
                20.,
                vec![intro, El::spaced_stack(10., vec![update, reason]), fix],
            ),
        )
    }
}

impl ModalApp for Report {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "document",
            slug: "document",
            title: "Document",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("wrap")
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind_shared(SharedAction::Wrap, Msg::Wrap).unwrap();
        keys.bind('s', "Toggle syntax highlighting", Msg::Highlight)
            .unwrap();
        keys.bind('y', "Copy the corrected JSON", Msg::CopyCorrection)
            .unwrap();
        keys
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Wrap => {
                self.wrap = !self.wrap;
                if self.expanded && ctx.focused_id() == "diagnosis:output" {
                    ctx.reveal_region("reason", ScrollAlign::Top);
                }
            }
            Msg::Highlight => self.highlight = !self.highlight,
            Msg::Output => {
                self.expanded = !self.expanded;
                ctx.reveal_region("reason", ScrollAlign::Top);
                ctx.set_status(if self.expanded {
                    "Output shown"
                } else {
                    "Output hidden"
                });
            }
            Msg::CopyOriginal => {
                ctx.yank(YankPayload::inline(ORIGINAL));
                ctx.set_status("Copied original JSON");
            }
            Msg::CopyCorrection => {
                ctx.yank(YankPayload::inline(self.corrected.clone()));
                ctx.set_status("Copied corrected JSON");
            }
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let tools = self.toolbar(ui);
        let doc = ui.scroll_area("report", |ui| self.article(ui));
        El::padded_fill(El::fill_stack(vec![tools, doc]))
    }

    fn feedback_view(&self) -> &'static str {
        "report"
    }

    fn observe(&self) -> serde_json::Value {
        serde_json::json!({
            "wrap":self.wrap, "highlight":self.highlight, "expanded":self.expanded,
            "error_line":self.diagnostic.line(), "platform":decode(&self.corrected).ok().map(|d| d.platform),
        })
    }
}

fn main() {
    let mut app = Report::default();
    for flag in std::env::args().skip(1) {
        match flag.as_str() {
            "--pan" => app.wrap = false,
            "--plain" => app.highlight = false,
            "--output" => app.expanded = true,
            _ => {}
        }
    }
    support::run(app, "sable-document");
}
