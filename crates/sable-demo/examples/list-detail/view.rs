use super::*;
use SableElement as El;
use SableTone::*;
use TextRole::*;

fn section_gap(height: f32) -> f32 {
    if height < 390. { 4. } else { 8. }
}

impl Inbox {
    pub(super) fn inbox(&self, ui: &mut UiFrame<Msg>) -> El {
        let narrow = ui.pane_width() < 390.;
        let compact = ui.pane_width() < 640.;
        let short = ui.viewport_height() < 480.;
        let detail = ui.active_column() == Some("report");
        let (open, reply) = self.current();
        let editor = ui.vim_editor(format!("detail:{}:reply", self.open), &reply.text);
        let quick = ui.vim_editor("filter", &self.filters.text);
        let mut live = self.filters.clone();
        live.text = quick.value().into();
        let filtered = self
            .reports
            .iter()
            .map(|(r, v)| (*r, v))
            .filter(|(r, v)| {
                live.matches(
                    *r,
                    if r.number == self.open {
                        !reply.sent && has_content(editor.value())
                    } else {
                        v.has_draft()
                    },
                )
            })
            .collect::<Vec<_>>();
        let matches = filtered.iter().any(|(r, _)| r.number == self.open);
        let closed_count = filtered.iter().filter(|(_, v)| v.closed).count();
        let counts = (filtered.len() - closed_count, closed_count);
        let rows = filtered
            .into_iter()
            .filter(|(_, v)| v.closed == self.closed_list)
            .collect::<Vec<_>>();
        let mut parts = vec![];
        let menu = if self.events(&live).is_empty() {
            El::empty()
        } else {
            ui.action_button("events", "Events", None, Msg::Events)
        };
        let event = if self.pending {
            let matches = live.matches(NEW, false);
            let label = if !matches {
                "Add 1 new"
            } else if narrow {
                "1 new"
            } else {
                "Show 1 new"
            };
            ui.action_button(
                "new",
                label,
                None,
                if matches { Msg::ShowNew } else { Msg::Refresh },
            )
        } else if let Some(id) = self.closing {
            El::typeset(Caption, format!("Closing #{id}"))
        } else if !compact {
            El::typeset(Caption, "Basel SBB")
        } else {
            El::empty()
        };
        let heading = El::typeset(
            if compact || short { Heading } else { Title },
            "Lost & found",
        );
        let header = El::row(vec![El::grow(heading), event, menu]);
        parts.push(El::min_height(29., header));

        let list = |ui: &mut UiFrame<Msg>| self.list(ui, &quick, &live, &rows, counts);
        let report = |ui: &mut UiFrame<Msg>| self.detail(ui, &editor, matches, compact, short);
        if compact {
            if detail {
                parts.push(ui.focus_column("report", report));
            } else {
                parts.push(ui.focus_column("results", list));
                let mark = if reply.closed {
                    "Closed"
                } else if reply.sent {
                    "Sent"
                } else if reply.has_draft() {
                    "Draft"
                } else {
                    "Open"
                };
                let resume = ui.action_button(
                    "resume",
                    format!("View {}  ·  #{}", open.first(), open.number),
                    None,
                    Msg::Detail(open.number),
                );
                parts.push(El::spread(
                    El::typeset(Label, format!("{mark}  ·  {}", open.title)),
                    resume,
                ));
            }
        } else {
            let list = ui.focus_column("results", list);
            let detail = ui.focus_column("report", report);
            parts.push(El::fill_row(vec![
                El::column(276., list),
                El::grow(El::fill_stack(vec![detail])),
            ]));
        }
        El::centered_fill(
            932.,
            El::padded_fill(El::limited_height(
                608.,
                El::spaced_fill_stack(section_gap(ui.viewport_height()), parts),
            )),
        )
    }

    fn list(
        &self,
        ui: &mut UiFrame<Msg>,
        quick: &VimEditor<'_>,
        live: &Filters,
        rows: &[(Report, &Reply)],
        counts: (usize, usize),
    ) -> El {
        let total = self.available().count();
        let scopes = ui.segmented(
            "scope",
            "Reports",
            if self.closed_list { "closed" } else { "active" },
            &[
                ("active", &format!("Active {}", counts.0)),
                ("closed", &format!("Closed {}", counts.1)),
            ],
            |s| Msg::Scope(s == "closed"),
        );
        let advanced = ui.action_button("advanced", "Advanced", None, Msg::Advanced);
        let header = El::spread(scopes, advanced);
        let field = quick.single_line(ui, "Filter reports", Msg::Filter);
        let clear = if live.active() {
            ui.action_button("clear", "Clear", None, Msg::Clear)
        } else {
            El::empty()
        };
        let filter = El::min_height(
            30.,
            El::row(vec![
                El::typeset(Label, "Filter"),
                El::grow(field),
                El::column(54., El::min_height(27., clear)),
            ]),
        );
        let summary = live.summary();
        let caption = if !summary.is_empty() {
            summary
        } else {
            "Name, item, train or report number".into()
        };
        // At the minimum height keep both the newly arrived card and
        // the one the reader was about to open completely visible.
        let gap = section_gap(ui.viewport_height());
        let search = El::spaced_stack(2., vec![header, filter, El::typeset(Caption, caption)]);
        let top = ui.region("filters", search);
        let list = ui.scroll_area("results", |ui| {
            if rows.is_empty() {
                let (title, hint) = if total == 0 && self.closed_list {
                    ("No closed reports", "Close a report from the events menu.")
                } else if total == 0 {
                    ("Inbox clear", "No open reports left.")
                } else {
                    (
                        "No matching reports",
                        "Clear the filters or change the search.",
                    )
                };
                return ui.region(
                    "empty",
                    El::padded(El::stack(vec![
                        El::typeset(Body, title),
                        El::typeset(Caption, hint),
                    ])),
                );
            }
            El::spaced_stack(
                5.,
                rows.iter()
                    .map(|(r, reply)| {
                        let current = r.number == self.open;
                        let marker = if reply.closed && current {
                            Some(("Viewing", Info))
                        } else if current && reply.sent {
                            Some(("Open · Sent", Success))
                        } else if reply.sent {
                            Some(("Sent", Success))
                        } else if current {
                            Some(("Open", Info))
                        } else if reply.has_draft() {
                            Some(("Draft", Info))
                        } else {
                            None
                        };
                        ui.choice_card(
                            r.row(),
                            r.title,
                            r.summary(),
                            current,
                            marker,
                            Msg::Open(r.number),
                        )
                    })
                    .collect(),
            )
        });
        El::spaced_fill_stack(gap, vec![top, list])
    }

    fn detail(
        &self,
        ui: &mut UiFrame<Msg>,
        editor: &VimEditor<'_>,
        matches: bool,
        compact: bool,
        short: bool,
    ) -> El {
        let (r, reply) = self.current();
        let id = r.number;
        let controls = |name: &str| format!("detail:{id}:{name}");
        let label = if reply.closed {
            El::badge("Closed", Warning)
        } else if !matches {
            El::badge("Outside filter", Info)
        } else if self.closed_list {
            El::badge("In Active", Info)
        } else {
            El::empty()
        };
        let mut title = vec![El::grow(El::typeset(Heading, r.title)), label];
        if compact {
            title.push(ui.action_button(controls("back"), "Reports", None, Msg::Back));
        }
        // Keep the report body in place when the button goes away.
        let title = El::min_height(29., El::row(title));
        let info = El::typeset(Label, format!("{}  ·  {}", r.summary(), r.train));
        let heading = ui.region("report-title", El::spaced_stack(2., vec![title, info]));
        let value = editor.value();
        let body = ui.scroll_area("report", |ui| {
            let note = El::typeset(if short { Label } else { Body }, r.note);
            let who = El::typeset(Label, format!("Reply to {}", r.name));
            let mark = if reply.sent {
                El::badge("Sent", Success)
            } else if has_content(value) {
                El::badge("Draft", Info)
            } else {
                El::empty()
            };
            let line = El::min_height(20., El::spread(who, mark));
            let entry = if reply.writable() {
                editor.multiline_rows(
                    ui,
                    format!("Reply to {}", r.name),
                    if short { 2 } else { 4 },
                    move |s| Msg::Write(id, s),
                )
            } else if !has_content(value) {
                El::typeset(
                    Body,
                    if value.is_empty() {
                        "No reply"
                    } else {
                        "No visible text"
                    },
                )
            } else {
                ui.region("retained", El::typeset(Body, value))
            };
            let entry = El::spaced_stack(4., vec![line, entry]);
            El::spaced_stack(if short { 5. } else { 16. }, vec![note, entry])
        });
        let copy = if value.is_empty() {
            El::empty()
        } else {
            let caption = if reply.sent {
                "Copy reply"
            } else {
                "Copy draft"
            };
            ui.copy_button(controls("copy"), caption, value)
        };
        let send = if reply.writable() && has_content(value) {
            ui.submit_button(
                controls("send"),
                format!("Send to {}", r.first()),
                Msg::Review(id),
            )
        } else {
            El::empty()
        };
        let actions = El::min_height(30., El::spread_top(El::column(136., send), copy));
        let hint = if reply.closed && reply.sent {
            "Jo closed this report after your reply."
        } else if reply.closed {
            "Jo closed this report. Sending is unavailable."
        } else if reply.sent {
            "Reply sent."
        } else if self.closed_list && !matches {
            "Clear filters and choose Active to see this report."
        } else if self.closed_list {
            "Choose Active to see this report."
        } else if !matches {
            "Clear the filters to show this report."
        } else if !has_content(value) {
            ""
        } else {
            "Review before sending."
        };
        let footer = ui.region(
            "actions",
            if short {
                if !value.is_empty() {
                    actions
                } else {
                    El::min_height(30., El::typeset(Caption, hint))
                }
            } else {
                El::spaced_stack(4., vec![El::typeset(Caption, hint), actions])
            },
        );
        El::limited_height(
            352.,
            El::surface_fill(
                SurfaceRole::Sunken,
                El::padded_fill(El::spaced_fill_stack(
                    if short { 2. } else { 8. },
                    vec![heading, body, footer],
                )),
            ),
        )
    }
}
