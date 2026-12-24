use super::*;

impl Typography {
    fn group(&self, ui: &UiFrame<Msg>, id: &str, label: &str, body: El) -> El {
        ui.region(id, El::stack(vec![text(Label, label), body]))
    }

    fn font_toggle(&self, ui: &mut UiFrame<Msg>) -> El {
        ui.action_button(
            "fonts",
            if self.show_fonts {
                "Hide font details  (,f)"
            } else {
                "Show font details  (,f)"
            },
            None,
            Msg::Fonts,
        )
    }

    pub(super) fn article(&self, ui: &UiFrame<Msg>) -> El {
        let header = El::spaced_stack(
            4.,
            vec![
                ui.feedback_region("label", text(Label, LABEL)),
                ui.feedback_region("title", text(Title, TITLE)),
                ui.feedback_region(
                    "byline",
                    text(Caption, "Station design   ·   14 May   ·   1 min read"),
                ),
            ],
        );
        let route = El::stack(vec![
            ui.feedback_region("route", text(Code, ROUTE)),
            ui.feedback_region("delay", text(Caption, NOTE)),
        ]);
        El::spaced_stack(
            20.,
            vec![
                header,
                ui.feedback_region("intro", text(Body, INTRO)),
                El::stack(vec![
                    ui.feedback_region("heading", text(Heading, HEADING)),
                    ui.feedback_region("body", text(Body, BODY)),
                ]),
                El::card("", route, None),
                El::stack(vec![
                    ui.feedback_region("next-heading", text(Heading, "Next observation")),
                    ui.feedback_region("follow-up", text(Body, FOLLOW_UP)),
                ]),
            ],
        )
    }

    fn type_label(&self, ui: &UiFrame<Msg>, role: TextRole) -> String {
        let (size, height) = TypeStyle::new(role).metrics();
        let family = ui.type_family(role);
        let family = if family == ".SystemUIFont" {
            "System UI"
        } else {
            &family
        };
        let px = |value: f32| {
            if value.fract() == 0. {
                format!("{value:.0}")
            } else {
                format!("{value:.1}")
            }
        };
        format!("{family}   ·   {} / {}\u{a0}px", px(size), px(height))
    }

    pub(super) fn scale(&self, ui: &mut UiFrame<Msg>) -> El {
        let title = text(Heading, "Type scale");
        let compare = ui.action_button(
            "compare",
            if self.same_words {
                "In context  (,t)"
            } else {
                "Same words  (,t)"
            },
            None,
            Msg::SameWords,
        );
        let fonts = self.font_toggle(ui);
        let mut items = vec![if ui.viewport_width() < 520. {
            El::stack(vec![title, El::row(vec![compare, fonts])])
        } else {
            El::row(vec![El::grow(title), compare, fonts])
        }];
        for (role, sample) in [
            (Title, TITLE),
            (Heading, HEADING),
            (Body, INTRO),
            (Label, LABEL),
            (Caption, NOTE),
            (Code, CODE),
        ] {
            let sample = if self.same_words { COMPARISON } else { sample };
            let style = TypeStyle::new(role);
            let label = self.type_label(ui, role);
            let mut lines = vec![text(
                Caption,
                format!(
                    "{role:?}   ·   {label}   ·   {} {:?}",
                    style.weight.number(),
                    style.weight
                ),
            )];
            lines.push(if role == Code {
                El::source("arrival", sample, SourceView::Wrap, style.scale)
            } else {
                style.text(sample)
            });
            if self.show_fonts {
                lines.push(style.font_report(sample));
            }
            items.push(
                ui.feedback_region(&format!("{role:?}"), El::card("", El::stack(lines), None)),
            );
        }
        El::spaced_stack(12., items)
    }

    pub(super) fn fit(&self, ui: &mut UiFrame<Msg>) -> El {
        let file = FILES[self.file];
        let fit = |policy, value: &str| {
            TypeStyle {
                fit: policy,
                ..TypeStyle::new(Body)
            }
            .text(value)
        };
        let mut files = vec![
            ui.segmented(
                "file",
                "Departure",
                if self.file == 0 { "108" } else { "109" },
                &[("108", "IC 108 · Basel SBB"), ("109", "IC 109 · Basel Bad")],
                |id| Msg::File(usize::from(id == "109")),
            ),
            self.group(ui, "end", "End ellipsis", fit(TextFit::End, file)),
            self.group(ui, "middle", "Middle ellipsis", fit(TextFit::Middle, file)),
            El::row(vec![ui.action_button(
                "reveal",
                if self.expanded {
                    "Collapse  (,r)"
                } else {
                    "Reveal  (,r)"
                },
                None,
                Msg::Expand,
            )]),
        ];
        if self.expanded {
            files.push(ui.feedback_region("full-name", text(Code, file)));
        }
        let source_mode = if self.wrap {
            SourceView::Wrap
        } else {
            SourceView::Pan(0)
        };
        let tools = vec![ui.action_button(
            "mode",
            if self.wrap { "Pan  (,w)" } else { "Wrap  (,w)" },
            None,
            Msg::Wrap,
        )];
        let source = El::source("lookup", LONG_SOURCE, source_mode, 1.);
        let mode = if self.wrap {
            "Soft wrap"
        } else {
            "Horizontal scroll"
        };
        let sample = vec![
            text(Heading, mode),
            El::row(tools),
            ui.region("long-source", El::card("", source, None)),
        ];
        let title = text(Title, "Overflow");
        El::spaced_stack(
            20.,
            vec![
                title,
                ui.region("filename", El::card("", El::spaced_stack(12., files), None)),
                self.group(
                    ui,
                    "summary",
                    "Two-line summary",
                    fit(TextFit::Clamp(2), BODY),
                ),
                self.group(ui, "paragraph", "Natural wrapping", text(Body, BODY)),
                self.group(ui, "url", "Unbroken URL", text(Body, URL)),
                El::stack(sample),
            ],
        )
    }

    pub(super) fn inline(&self, ui: &mut UiFrame<Msg>) -> El {
        let notice = ui.link_paragraph("notice", TypeStyle::new(Body), notice_spans());
        let notice = if self.details {
            let detail = ui.feedback_region(
                "platform-details",
                El::stack(vec![
                    text(Heading, "Platform 8   ·   East concourse"),
                    text(Body, "Lift by the ticket hall. Boarding closes at 07:16."),
                ]),
            );
            El::spaced_stack(12., vec![notice, detail])
        } else {
            notice
        };
        let paragraph = vec![ui.region("directions", notice)];
        let mut weights = Vec::new();
        for weight in [
            TypeWeight::Regular,
            TypeWeight::Medium,
            TypeWeight::Semibold,
            TypeWeight::Bold,
        ] {
            let sample = TypeStyle {
                weight,
                ..TypeStyle::new(Body)
            }
            .text(COMPARISON);
            weights.push(ui.feedback_region(
                &format!("{weight:?}"),
                El::row(vec![
                    El::column(
                        100.,
                        text(Caption, format!("{}  {weight:?}", weight.number())),
                    ),
                    El::grow(sample),
                ]),
            ));
        }
        let decoration = TypeStyle::new(Body).paragraph(vec![
            TextSpan::new(SpanStyle::Plain, "Use the "),
            TextSpan::new(SpanStyle::Underline, "east entrance"),
            TextSpan::new(SpanStyle::Plain, " for "),
            TextSpan::new(SpanStyle::Emphasis, "step-free"),
            TextSpan::new(SpanStyle::Plain, " access. The lift is "),
            TextSpan::new(SpanStyle::Strong, "open"),
            TextSpan::new(SpanStyle::Plain, "."),
        ]);
        El::spaced_stack(
            20.,
            vec![
                text(Title, "Inline styles"),
                El::card("", El::spaced_stack(12., paragraph), None),
                self.group(
                    ui,
                    "weights",
                    &format!("Weight   ·   {}", self.type_label(ui, Body)),
                    El::stack(weights),
                ),
                self.group(ui, "emphasis", "Underline, italic and bold", decoration),
                self.group(
                    ui,
                    "baseline",
                    "Shared baseline",
                    El::baseline(vec![
                        (TypeStyle::new(Title), "07:18"),
                        (TypeStyle::new(Body), "Basel"),
                        (TypeStyle::new(Caption), "IC 108"),
                    ]),
                ),
            ],
        )
    }

    pub(super) fn unicode(&self, ui: &mut UiFrame<Msg>) -> El {
        let title = text(Title, "Writing systems");
        let width = ui.action_button(
            "wrap-scripts",
            if self.wrap_scripts {
                "Full width  (,n)"
            } else {
                "Narrow  (,n)"
            },
            None,
            Msg::WrapScripts,
        );
        let fonts = self.font_toggle(ui);
        let mut items = vec![title, El::row(vec![fonts, width])];
        for (name, sample, mark) in SCRIPTS.iter() {
            let (before, after) = sample.split_once(mark).expect("highlight in fixture");
            let style = TypeStyle {
                align: if matches!(*name, "Arabic" | "Hebrew") {
                    TypeAlign::Right
                } else {
                    TypeAlign::Left
                },
                ..TypeStyle::new(Body)
            };
            let rich = style.paragraph(vec![
                TextSpan::new(SpanStyle::Plain, before),
                TextSpan::new(
                    if style.align == TypeAlign::Right {
                        SpanStyle::Accent
                    } else {
                        SpanStyle::Mark
                    },
                    *mark,
                ),
                TextSpan::new(SpanStyle::Plain, after),
            ]);
            let rich = if self.wrap_scripts {
                El::column(154., rich)
            } else {
                rich
            };
            let short = TypeStyle {
                fit: TextFit::Middle,
                ..style
            }
            .text(*sample);
            let mut block = vec![
                text(Label, *name),
                rich,
                El::row(vec![
                    text(Caption, "Shortened"),
                    El::column(if self.wrap_scripts { 100. } else { 139. }, short),
                ]),
            ];
            if self.show_fonts {
                block.push(style.font_report(sample));
            }
            items.push(ui.feedback_region(name, El::card("", El::stack(block), None)));
        }
        El::spaced_stack(12., items)
    }

    pub(super) fn layout(&self, ui: &mut UiFrame<Msg>) -> El {
        let board = |figures| {
            let row = |city: &str, track: &str, time: &str, fare: &str, role| {
                let cell = |align| TypeStyle {
                    align,
                    figures,
                    ..TypeStyle::new(role)
                };
                El::row(vec![
                    El::grow(cell(TypeAlign::Left).text(city)),
                    El::column(32., cell(TypeAlign::Center).text(track)),
                    El::column(51., cell(TypeAlign::Right).text(time)),
                    El::column(65., cell(TypeAlign::Right).text(fare)),
                ])
            };
            let mut rows = vec![row("Destination", "Plat.", "Time", "CHF", Caption)];
            for (city, track, time, fare) in departures(self.updated) {
                rows.push(row(city, track, time, fare, Body));
            }
            El::card("", El::stack(rows), None)
        };
        let measure = if self.narrow {
            (ui.viewport_width() * 0.72).clamp(220., 400.)
        } else {
            680.
        };
        let controls = El::row(vec![
            ui.action_button(
                "width",
                if self.narrow {
                    "Widen  (,n)"
                } else {
                    "Narrow  (,n)"
                },
                None,
                Msg::Measure,
            ),
            ui.action_button(
                "spacing",
                if self.compact {
                    "Loosen  (,p)"
                } else {
                    "Tighten  (,p)"
                },
                None,
                Msg::Spacing,
            ),
        ]);
        let (heading_gap, paragraph_gap) = if self.compact { (4., 8.) } else { (12., 20.) };
        let gaps = format!("Heading gap {heading_gap} px   ·   Paragraph gap {paragraph_gap} px");
        let sample = El::spaced_stack(
            16.,
            vec![
                self.group(
                    ui,
                    "normal-leading",
                    "Body   ·   standard leading",
                    text(Body, INTRO),
                ),
                self.group(
                    ui,
                    "loose-leading",
                    "Body   ·   25% more leading",
                    TypeStyle {
                        leading: 1.25,
                        ..TypeStyle::new(Body)
                    }
                    .text(INTRO),
                ),
                self.group(
                    ui,
                    "spacing-example",
                    &gaps,
                    El::spaced_stack(
                        heading_gap,
                        vec![
                            text(Heading, HEADING),
                            El::spaced_stack(
                                paragraph_gap,
                                vec![text(Body, BODY), text(Body, FOLLOW_UP)],
                            ),
                        ],
                    ),
                ),
            ],
        );
        let mut states = Vec::new();
        for (state, label) in [
            (TextState::Normal, "Normal · Basel SBB"),
            (TextState::Focused, "Focused · Basel SBB"),
            (TextState::Selected, "✓ Selected · Basel SBB"),
            (TextState::Disabled, "Unavailable · Basel SBB"),
            (TextState::Error, "Error · Platform missing"),
        ] {
            states.push(
                ui.feedback_region(
                    &format!("{state:?}"),
                    TypeStyle {
                        state,
                        ..TypeStyle::new(Body)
                    }
                    .text(label),
                ),
            );
        }
        let title = text(Title, "Alignment and rhythm");
        let update = ui.action_button(
            "update",
            if self.updated {
                "Restore 11:11  (,u)"
            } else {
                "Change 11:11 to 20:08  (,u)"
            },
            None,
            Msg::Update,
        );
        let tracking = El::stack(vec![
            text(Label, "PLATFORM 8"),
            TypeStyle::new(Label).tracked_label("PLATFORM 8", 2.),
        ]);
        let density = El::stack(vec![
            El::text(COMPARISON),
            text(Body, COMPARISON),
            El::muted_text(NOTE),
            text(Caption, NOTE),
        ]);
        El::spaced_stack(
            20.,
            vec![
                title,
                update,
                self.group(
                    ui,
                    "proportional",
                    "Proportional figures   ·   pnum",
                    board(FigureStyle::Proportional),
                ),
                self.group(
                    ui,
                    "tabular",
                    "Tabular figures   ·   tnum",
                    board(FigureStyle::Tabular),
                ),
                El::stack(vec![
                    text(Heading, "Reading width and spacing"),
                    controls,
                    El::measure(measure, sample),
                ]),
                self.group(
                    ui,
                    "tracking",
                    "Letter spacing   ·   default and +2 px",
                    tracking,
                ),
                self.group(ui, "density", "Compact UI and reading text", density),
                self.group(
                    ui,
                    "states",
                    "State specimens   ·   appearance only",
                    El::stack(states),
                ),
            ],
        )
    }
}
