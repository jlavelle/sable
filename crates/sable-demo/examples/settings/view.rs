use super::delivery::DESTINATIONS;
use super::minutes::valid_minutes;
use super::*;
use SableElement as El;
use SableTone::*;
use TextRole::*;

/// The editor owns composition until it commits. Compute the visible time
/// and action from the same value, including a click directly from Insert.
struct Preview<'a> {
    minutes: VimEditor<'a>,
    message: VimEditor<'a>,
    at: Option<String>,
    changed: bool,
    phase: Phase,
    editing: Option<EmbeddedVimSubmode>,
}

impl<'a> Preview<'a> {
    fn read(record: &'a Record, trip: Trip, ui: &UiFrame<Msg>) -> Self {
        let minutes = ui
            .vim_editor(trip.minutes_id(), &record.draft.minutes)
            .required();
        let message = ui.vim_editor(trip.message_id(), &record.draft.note);
        let lead = valid_minutes(minutes.value());
        let minutes = minutes.error(lead.is_none().then_some("Use 1–60 whole minutes"));
        let changed = message.value() != record.saved.note
            || lead != valid_minutes(&record.saved.minutes)
            || record.draft.delivery != record.saved.delivery;
        // Retry belongs to the failed values. Switching from 10 to 010
        // keeps the attempt, while 20 is a new draft even before blur.
        let edited =
            message.value() != record.draft.note || lead != valid_minutes(&record.draft.minutes);
        Self {
            at: lead.map(|n| trip.time(n)),
            phase: if edited {
                record.after_edit(changed)
            } else {
                record.phase
            },
            changed,
            editing: minutes.mode().or(message.mode()),
            minutes,
            message,
        }
    }
}

impl delivery::Delivery {
    fn short_name(self) -> String {
        if self.destination == "both" {
            format!("Both ({})", self.phone.name.trim_end_matches(" phone"))
        } else {
            self.describe()
        }
    }
}

impl Settings {
    fn selector(&self, ui: &mut UiFrame<Msg>, trip: Trip, preview: &Preview<'_>) -> El {
        let record = self.record(trip);
        let current = self.open == trip;
        let (changed, phase) = if current {
            (preview.changed, preview.phase)
        } else {
            (record.dirty(), record.phase)
        };
        let badge = match phase {
            Phase::Saving(_) => Some(("Saving", Info)),
            Phase::Failed if changed => Some(("Failed", Danger)),
            Phase::Cancelled if changed => Some(("Cancelled", Warning)),
            _ if changed => Some(("Draft", Info)),
            Phase::Saved => Some(("Saved", Success)),
            Phase::Undone => Some(("Undone", Neutral)),
            Phase::Discarded => Some(("Reset", Neutral)),
            _ => None,
        };
        let at = record.saved.time(trip).unwrap();
        let address = record.saved.delivery.short_name();
        let detail = if ui.pane_width() < 390. {
            format!("{at} · {address}")
        } else {
            format!("Active {at} · {address}")
        };
        ui.choice_card(
            format!("trip:{}", trip.key()),
            trip.city(),
            detail,
            current,
            badge,
            Msg::Open(trip),
        )
    }

    fn header(&self, ui: &mut UiFrame<Msg>, preview: &Preview<'_>, wide: bool, short: bool) -> El {
        let mut rows = vec![];
        if !short {
            rows.push(El::typeset(
                if wide { Title } else { Heading },
                "Departure reminders",
            ));
        }
        let trips = TRIPS.map(|trip| self.selector(ui, trip, preview));
        rows.push(ui.region("trips", El::grid(2, trips.into())));
        let heading = match self.open {
            Trip::Basel => "IC 108 to Basel SBB",
            Trip::Zurich => "IC 107 to Zürich HB",
        };
        let trip = El::typeset(Label, format!("{heading}   ·   {}", self.open.time(0)));
        rows.push(ui.region("route", trip));
        El::spaced_stack(
            if short {
                2.
            } else if !wide || ui.viewport_height() < 450. {
                4.
            } else {
                10.
            },
            rows,
        )
    }

    fn fields(&self, ui: &mut UiFrame<Msg>, live: &Preview<'_>, wide: bool, short: bool) -> El {
        let trip = self.open;
        let draft = &self.record(trip).draft;
        let minutes = live
            .minutes
            .single_line(ui, "Minutes before departure", move |s| {
                Msg::Change(trip, Change::Minutes(s))
            });
        let timing = if wide && !short {
            El::spaced_stack(
                4.,
                vec![
                    El::spread(
                        El::typeset(Label, "Minutes before departure"),
                        El::typeset(Caption, "1–60"),
                    ),
                    minutes,
                ],
            )
        } else {
            El::spread(
                El::typeset(Label, "Minutes before  ·  1–60"),
                El::grow(minutes),
            )
        };
        let timing = ui.region("lead-time", timing);
        let rows = if !wide && ui.viewport_height() < 390. {
            3
        } else {
            4
        };
        let note = live.message.multiline_rows(ui, "Message", rows, move |s| {
            Msg::Change(trip, Change::Note(s))
        });
        let message = ui.region(
            "text-label",
            El::spaced_stack(3., vec![El::typeset(Label, "Message"), note]),
        );
        let delivery = draft.delivery;
        let options = ui.radio_group(
            trip.id("delivery"),
            "Send to",
            delivery.destination,
            DESTINATIONS,
            move |s| Msg::Change(trip, Change::Select(s)),
        );
        let label = El::typeset(Label, if wide && short { "To" } else { "Send to" });
        let group = if (wide && !short) || ui.pane_width() < 330. {
            El::spaced_stack(4., vec![label, options])
        } else {
            El::row(vec![label, options])
        };
        let mut prefs = vec![];
        if wide {
            prefs.push(El::typeset(
                Label,
                if delivery.sends_to_phone() {
                    "Linked phone"
                } else {
                    "Alerts"
                },
            ));
        }
        if delivery.sends_to_phone() {
            prefs.push(ui.picker_trigger(
                trip.id("device"),
                delivery.phone.name,
                delivery.phone.yank_item(),
                Msg::Phones(trip),
            ));
        }
        prefs.push(El::row(vec![ui.toggle(
            trip.id("alerts"),
            "Platform change alerts",
            delivery.changes,
            Msg::Change(trip, Change::Alerts),
        )]));
        let group = ui.region("send-to", group);
        let preferences = ui.region("alerts", El::spaced_stack(4., prefs));
        // Keep the minutes label beside a lone field during scroll. With two
        // columns the shallow layout also needs tighter gaps.
        if wide && short {
            El::grid(
                2,
                vec![
                    El::spaced_stack(3., vec![timing, message]),
                    El::spaced_stack(3., vec![group, preferences]),
                ],
            )
        } else if wide {
            El::grid(2, vec![timing, group, message, preferences])
        } else {
            El::spaced_stack(5., vec![timing, message, group, preferences])
        }
    }

    fn page_body(&self, ui: &mut UiFrame<Msg>, live: &Preview<'_>, wide: bool, short: bool) -> El {
        let trip = self.open;
        let record = self.record(trip);
        if record.request().is_none() {
            return self.fields(ui, live, wide, short);
        }
        let other = match trip {
            Trip::Basel => Trip::Zurich,
            Trip::Zurich => Trip::Basel,
        };
        let both = self.record(other).request().is_some();
        let progress = El::stack(vec![
            El::typeset(Heading, "Saving…"),
            El::typeset(Label, if both { "Both saves are pending." } else { "" }),
        ]);
        let mut rows = vec![ui.region("progress", progress)];
        if !record.draft.note.trim().is_empty() {
            rows.push(El::typeset(Body, record.draft.note.clone()));
        }
        El::stack(rows)
    }

    fn preview(&self, ui: &UiFrame<Msg>, live: &Preview<'_>, wide: bool) -> El {
        let record = self.record(self.open);
        // Keep the delivery summary in place while validation replaces the time.
        let state = if record.request().is_some() {
            "Saving"
        } else if live.changed {
            "Preview"
        } else {
            "Active"
        };
        let title = El::typeset(Heading, state);
        let time = match &live.at {
            Some(at) => El::typeset(Heading, at.as_str()),
            None if wide => El::badge("1–60 whole minutes", Danger),
            None => El::badge("Invalid", Danger),
        };
        let dest = record.draft.delivery;
        let alerts = if dest.changes { "on" } else { "off" };
        let separator = if ui.pane_width() < 400. {
            "\n"
        } else {
            "   ·   "
        };
        let detail = format!("{}{separator}Platform alerts {alerts}", dest.short_name());
        let info = if wide {
            El::spaced_stack(
                0.,
                vec![El::row(vec![title, time]), El::typeset(Caption, detail)],
            )
        } else {
            let right = TypeStyle {
                align: TypeAlign::Right,
                ..TypeStyle::new(Label)
            };
            // Reserve the same width for a time and the Invalid badge.
            El::row(vec![
                title,
                El::column(56., time),
                El::grow(right.text(detail)),
            ])
        };
        let info = if ui.viewport_height() >= 560. {
            El::surface(SurfaceRole::Card, El::padded(info))
        } else {
            info
        };
        ui.region("preview", info)
    }

    fn controls(&self, ui: &mut UiFrame<Msg>, live: &Preview<'_>) -> El {
        let trip = self.open;
        let record = self.record(trip);
        if let Some(id) = record.request() {
            return ui.action_button(
                trip.id("cancel"),
                "Cancel save",
                None,
                Msg::CancelSave(trip, id),
            );
        }
        if live.changed {
            let action = live.phase.save_label(trip, live.at.is_some());
            let action = if live.editing.is_none() {
                ButtonLabel::shortcut(action, ",s")
            } else {
                action.into()
            };
            let save = ui.submit_button(trip.id("save"), action, Msg::Save(trip));
            let discard =
                ui.action_button(trip.id("discard"), "Discard", None, Msg::AskDiscard(trip));
            return El::row(vec![El::grow(save), discard]);
        }
        if let Some(old) = &record.previous {
            let prior = if old.minutes != record.saved.minutes
                || old.delivery.destination != record.saved.delivery.destination
                || old.delivery.phone != record.saved.delivery.phone
            {
                format!(
                    "Was {} · {}",
                    old.time(trip).unwrap(),
                    old.delivery.short_name()
                )
            } else if old.note != record.saved.note
                && old.delivery.changes != record.saved.delivery.changes
            {
                "Message and alerts changed".into()
            } else if old.note != record.saved.note {
                "Message changed".into()
            } else if old.delivery.changes {
                "Alerts were on".into()
            } else {
                "Alerts were off".into()
            };
            let undo = if live.editing.is_none() {
                ButtonLabel::shortcut("Undo save", "u")
            } else {
                "Undo save".into()
            };
            return El::spread(
                ui.action_button(trip.id("undo"), undo, None, Msg::Undo(trip)),
                El::typeset(Caption, prior),
            );
        }
        let tip = match live.phase {
            Phase::Undone => "Previous settings restored",
            Phase::Discarded => "Draft discarded",
            _ if live.editing.is_some() => "No changes yet",
            _ => "",
        };
        El::typeset(Caption, tip)
    }

    pub(super) fn page(&self, ui: &mut UiFrame<Msg>) -> El {
        let preview = Preview::read(self.record(self.open), self.open, ui);
        let wide = ui.pane_width() >= 580.;
        let short = ui.viewport_height() < 435.;
        let header = self.header(ui, &preview, wide, short);
        let body = ui.scroll_area("form", |ui| self.page_body(ui, &preview, wide, short));
        let result = self.preview(ui, &preview, wide);
        let actions = self.controls(ui, &preview);
        // Keep Save under both editing columns as the window grows taller.
        // Down from Alerts should never move straight to Discard.
        let footer = if wide {
            El::spread_top(El::grow(result), El::column(275., actions))
        } else {
            // Reserve a button row even while it only contains a hint.
            El::spaced_stack(
                5.,
                vec![result, El::min_height(30., El::row(vec![actions]))],
            )
        };
        let column = El::fill_stack(vec![header, body, footer]);
        let height = if wide { 425. } else { 565. };
        El::centered_fill(760., El::padded_fill(El::limited_height(height, column)))
    }
}
