use super::*;
use SableElement as El;
use TextRole::*;

fn line(role: TextRole, text: impl Into<String>) -> El {
    TypeStyle {
        fit: TextFit::End,
        ..TypeStyle::new(role)
    }
    .text(text)
}

impl Desk {
    fn columns(width: f32) -> TableSpec<Case, Msg> {
        type Col = TableColumn<Case, Msg>;
        let compact = width < 470.;
        let title = Col::new("item", "Item", |c| c.report.title.into())
            .sortable(|a, b| a.report.title.cmp(b.report.title));
        let mut owner = Col::new("owner", if compact { "Name" } else { "Reported by" }, |c| {
            c.report.name.into()
        })
        .width(if compact { 78. } else { 120. })
        .sortable(|a, b| a.report.name.cmp(b.report.name));
        if width < 365. {
            // First names distinguish these reports. Details, review and copy
            // still include the full name. Keep the item, ID and desk readable.
            owner = owner
                .width(52.)
                .render(|c| line(Caption, c.report.name.split_whitespace().next().unwrap()));
        }
        let mut columns = vec![
            Col::new("id", "ID", |c| format!("#{}", c.id()))
                .width(if compact { 39. } else { 66. })
                .sortable(|a, b| a.id().cmp(&b.id())),
            title,
            owner,
        ];
        if width >= 570. {
            columns.push(Col::new("train", "Train", |c| c.report.train.into()).width(70.));
        }
        columns.push(
            Col::new("desk", "Desk", |c| c.status().into())
                .width(if compact { 60. } else { 87. })
                .render(|c| match c.state {
                    State::Open => El::typeset(Caption, c.status()),
                    State::Assigned => El::badge(c.status(), SableTone::Success),
                    State::Failed => El::badge(c.status(), SableTone::Danger),
                    State::Taken => El::badge(c.status(), SableTone::Neutral),
                }),
        );
        TableSpec::new(TABLE, columns)
    }

    pub(super) fn inspect(case: Case, ctx: &mut Ctx) {
        let report = case.report;
        ctx.scroll_to_top("description");
        ctx.open_modal(
            OverlayId::new(format!("report:{}", case.id())),
            CustomModalSpec::new(
                format!("#{} · {}", case.id(), report.name),
                Msg::Cancel,
                move |ui| {
                    let note = ui.scroll_area("description", |ui| {
                        ui.region(
                            "item",
                            El::stack(vec![
                                El::typeset(Heading, report.title),
                                El::typeset(Body, report.note),
                            ]),
                        )
                    });
                    El::fill_stack(vec![note, ui.dismiss_button("back", "Back to reports")])
                },
            )
            .subtitle(format!("{} · {}", report.time, report.train))
            .width_px(450.),
            "back",
        );
    }

    fn footer(&self, ui: &mut UiFrame<Msg>, marks: &TableSelection) -> El {
        let plan = self.plan(marks);
        let empty = ui.table_row_count(TABLE) == Some(0);
        let item = match plan.ids.as_slice() {
            [] if !marks.hidden.is_empty() => {
                Some(("hidden", "Show hidden".into(), Msg::ShowHidden))
            }
            [] => None,
            [id] if plan.retry => Some(("review", format!("Retry #{id}"), Msg::Review)),
            ids => Some(("review", format!("Review {}", ids.len()), Msg::Review)),
        };
        let first = if self.claim_remaining.as_ref() == Some(marks) {
            "Another desk took #184".into()
        } else if plan.ids.is_empty() {
            if let Some(receipt) = &self.receipt {
                receipt.text.clone()
            } else if !marks.matching.is_empty() {
                "Marked reports have a desk".into()
            } else if !marks.hidden.is_empty() {
                "No matching marks".into()
            } else if empty {
                "No matching reports".into()
            } else {
                "Mark reports to assign a desk".into()
            }
        } else if plan.retry {
            self.receipt
                .as_ref()
                .filter(|receipt| receipt.failed == Some(plan.ids[0]))
                .map_or_else(|| format!("#{} failed", plan.ids[0]), |r| r.text.clone())
        } else {
            let names = numbers(&plan.ids);
            match plan.ids.len() {
                1..=2
                    if plan
                        .ids
                        .iter()
                        .all(|id| self.case(*id).desk() == self.case(plan.ids[0]).desk()) =>
                {
                    format!("{names} → {}", self.case(plan.ids[0]).desk())
                }
                1..=2 => format!("Assign {names}"),
                count => format!("Assign {count} reports"),
            }
        };
        let second = if !marks.hidden.is_empty() {
            if marks.hidden.len() == 1 {
                format!("#{} hidden · still marked", marks.hidden[0])
            } else {
                format!("{} hidden · still marked", marks.hidden.len())
            }
        } else if empty {
            "Change the filter or choose Show all".into()
        } else if plan.retry {
            "Only failed reports will retry".into()
        } else if plan.ids.is_empty() {
            self.receipt
                .as_ref()
                .map(|receipt| receipt.detail.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let text = ui.region(
            "scope",
            El::spaced_stack(2., vec![line(Label, first), line(Caption, second)]),
        );
        let mut content = vec![El::grow(text)];
        if let Some((id, label, msg)) = item {
            content.push(El::column(
                102.,
                ui.table_action_button(TABLE, id, label, ButtonStyle::Primary, msg),
            ));
        }
        El::row(content)
    }

    pub(super) fn page(&self, ui: &mut UiFrame<Msg>) -> El {
        let w = ui.pane_width();
        let short = ui.viewport_height() < 480.;
        let scope = ui.segmented(
            "kind",
            "Report type",
            if self.bags { "bags" } else { "all" },
            &[("all", "All"), ("bags", "Bags")],
            Msg::Scope,
        );
        let header = El::spread(
            El::typeset(
                if short || w < 400. { Heading } else { Title },
                "Lost & found",
            ),
            scope,
        );
        let rows: Vec<_> = self
            .rows
            .iter()
            .filter(|c| !self.bags || c.report.kind == Kind::Bag)
            .copied()
            .collect();
        let table = ui.table_with_options(
            &Self::columns(w),
            &rows,
            TableOptions {
                compact: short || w < 570.,
                checkboxes: true,
                open_on_double_click: true,
                ..TableOptions::default()
            },
            |c| Msg::Inspect(*c),
        );
        let marks = ui.table_selection(TABLE).unwrap();
        let footer = self.footer(ui, &marks);
        let mut parts = vec![header];
        if let Some(query) = ui.table_filter(TABLE) {
            let count = ui.table_row_count(TABLE).unwrap();
            let unit = if count == 1 { "result" } else { "results" };
            let text = line(Label, format!("{count} {unit} · Filter “{query}”"));
            let clear = ui.table_filter_reset(TABLE, "clear", "Show all", Msg::Clear);
            parts.push(El::spread(El::grow(ui.region("query", text)), clear));
        } else if !short {
            parts.push(El::typeset(Caption, "Basel SBB"));
        }
        parts.push(El::limited_height(322., table));
        parts.push(footer);
        El::centered_fill(790., El::padded_fill(El::fill_stack(parts)))
    }
}
