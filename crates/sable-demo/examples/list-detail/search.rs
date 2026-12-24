//! Quick filtering is live. A dialog stages an independent, possibly invalid query.
use super::*;
use SableElement as El;
use TextRole::*;
use icu_normalizer::ComposingNormalizer;

const TRAINS: &[(&str, &str)] = &[
    ("any", "Any"),
    ("ic108", "IC 108"),
    ("ir26", "IR 26"),
    ("ic61", "IC 61"),
];

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Filters {
    pub text: String,
    kinds: [bool; 3],
    train: Option<&'static str>,
    pub(super) from: String,
    to: String,
    drafts: bool,
}

#[derive(Clone)]
pub(super) enum Edit {
    Text(String),
    Type(Kind),
    Train(Option<&'static str>),
    From(String),
    To(String),
    Drafts,
    Reset,
}

impl Filters {
    pub(super) fn change(&mut self, edit: Edit) {
        match edit {
            Edit::Text(value) => {
                self.text = if !has_content(&value) {
                    String::new()
                } else {
                    value
                }
            }
            Edit::Type(k) => self.kinds[k as usize] ^= true,
            Edit::Train(key) => self.train = key,
            Edit::From(value) => self.from = value,
            Edit::To(value) => self.to = value,
            Edit::Drafts => self.drafts ^= true,
            Edit::Reset => *self = Self::default(),
        }
    }

    pub(super) fn active(&self) -> bool {
        has_content(&self.text)
            || !self.any_kind()
            || self.train.is_some()
            || !self.from.is_empty()
            || !self.to.is_empty()
            || self.drafts
    }
    fn any_kind(&self) -> bool {
        self.kinds.iter().all(|v| !v)
    }

    // The synthetic reports are all from the same day in the station's local time.
    pub(super) fn error(&self) -> Option<(&'static str, &'static str)> {
        let [from, to] = self.time_errors();
        from.map(|why| ("from", why)).or(to.map(|why| ("to", why)))
    }

    fn time_errors(&self) -> [Option<&'static str>; 2] {
        fn invalid(t: &str) -> bool {
            if t.is_empty() {
                return false;
            }
            let [h1, h2, b':', m1, m2] = t.as_bytes() else {
                return true;
            };
            ![h1, h2, m1, m2].into_iter().all(u8::is_ascii_digit) || t > "23:59" || *m1 > b'5'
        }
        let from = invalid(&self.from).then_some("From needs HH:MM");
        let to = if invalid(&self.to) {
            Some("To needs HH:MM")
        } else if from.is_none() && !self.to.is_empty() && self.from > self.to {
            Some("End precedes start")
        } else {
            None
        };
        [from, to]
    }

    pub(super) fn matches(&self, r: Report, has_draft: bool) -> bool {
        (self.any_kind() || self.kinds[r.kind as usize])
            && self.train.is_none_or(|train| train == r.train)
            && (self.from.is_empty() || r.time >= self.from.as_str())
            && (self.to.is_empty() || r.time <= self.to.as_str())
            && (!self.drafts || has_draft)
            && (!has_content(&self.text) || {
                // Compare canonically equivalent input without changing the
                // original search, reply or clipboard text.
                let nfc = ComposingNormalizer::new_nfc();
                let terms = r.terms();
                let text = nfc.normalize(&terms);
                let lower = self.text.to_lowercase();
                nfc.normalize(&lower)
                    .split_whitespace()
                    .filter(|term| has_content(term))
                    .all(|term| text.contains(term))
            })
    }

    pub(super) fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.any_kind() {
            parts.push(
                Kind::ALL
                    .iter()
                    .filter(|k| self.kinds[**k as usize])
                    .map(|k| k.label())
                    .collect::<Vec<_>>()
                    .join(" / "),
            );
        }
        if let Some(train) = self.train {
            parts.push(train.into())
        }
        match (self.from.is_empty(), self.to.is_empty()) {
            (false, false) => parts.push(format!("{}–{}", self.from, self.to)),
            (false, true) => parts.push(format!("From {}", self.from)),
            (true, false) => parts.push(format!("To {}", self.to)),
            _ => {}
        }
        if self.drafts {
            parts.push("Has draft".into())
        }
        parts.join("  ·  ")
    }

    pub(super) fn observe(&self) -> serde_json::Value {
        let error = self.error().map(|e| e.0);
        serde_json::json!({
            "active": self.active(), "has_text": has_content(&self.text),
            "options": error.is_none().then(||self.summary()),"error": error
        })
    }
}

impl Inbox {
    pub(super) fn search_dialog(&self, ui: &mut UiFrame<Msg>) -> El {
        let Some(options) = &self.search else {
            return El::empty();
        };
        let text = ui.vim_editor("keywords", &options.text);
        let from = ui.vim_editor("from", &options.from);
        let to = ui.vim_editor("to", &options.to);
        let mut live = options.clone();
        live.text = text.value().into();
        live.from = from.value().into();
        live.to = to.value().into();
        let [from_error, to_error] = live.time_errors();
        let from = from.error(from_error);
        let to = to.error(to_error);
        let query = text.single_line(ui, "Find", |s| Msg::Edit(Edit::Text(s)));
        let types = El::spaced_row(
            if ui.viewport_width() < 360. { 2. } else { 8. },
            Kind::ALL
                .into_iter()
                .map(|k| {
                    ui.toggle(
                        k.key(),
                        k.label(),
                        options.kinds[k as usize],
                        Msg::Edit(Edit::Type(k)),
                    )
                })
                .collect(),
        );
        let train = ui.segmented(
            "train",
            "Train",
            TRAINS
                .iter()
                .find(|(_, label)| Some(*label) == options.train)
                .map_or("any", |v| v.0),
            TRAINS,
            |key| {
                Msg::Edit(Edit::Train(
                    TRAINS.iter().skip(1).find(|v| v.0 == key).map(|v| v.1),
                ))
            },
        );
        let start = from.single_line(ui, "From", |s| Msg::Edit(Edit::From(s)));
        let end = to.single_line(ui, "To", |s| Msg::Edit(Edit::To(s)));
        let times = if ui.viewport_width() < 438. {
            let time = |label, field| {
                El::grow(El::spaced_stack(
                    2.,
                    vec![El::typeset(Caption, label), field],
                ))
            };
            El::row(vec![
                time("From  ·  HH:MM", start),
                time("To  ·  HH:MM", end),
            ])
        } else {
            El::row(vec![
                El::typeset(Label, "From"),
                El::grow(start),
                El::typeset(Label, "to"),
                El::grow(end),
                El::typeset(Caption, "HH:MM"),
            ])
        };
        let drafts = ui.toggle(
            "has-draft",
            "Has draft",
            options.drafts,
            Msg::Edit(Edit::Drafts),
        );
        let (count, apply) = if let Some((_, why)) = live.error() {
            (El::badge(why, SableTone::Danger), "Fix time")
        } else {
            let n = self
                .available()
                .filter(|(r, reply)| live.matches(*r, reply.has_draft()))
                .count();
            (
                El::typeset(
                    Label,
                    if n == 1 {
                        "1 match".into()
                    } else {
                        format!("{n} matches")
                    },
                ),
                "Apply filters",
            )
        };
        let preview = El::min_height(21., El::spread(drafts, ui.region("matches", count)));
        let buttons = El::row(vec![
            El::column(96., ui.submit_button("apply", apply, Msg::Apply)),
            ui.dismiss_button("cancel", "Cancel"),
            El::grow(El::empty()),
            ui.action_button("reset", "Reset", None, Msg::Edit(Edit::Reset)),
        ]);
        let small = ui.viewport_width() < 410.;
        let short = ui.viewport_height() < 435.;
        let label = |name, child| {
            El::row(vec![
                El::column(50., El::typeset(Label, name)),
                El::grow(child),
            ])
        };
        let mut rows = vec![
            label("Find", query),
            if small { types } else { label("Type", types) },
        ];
        rows.extend([
            if small { train } else { label("Train", train) },
            times,
            preview,
            buttons,
        ]);
        El::surface(
            SurfaceRole::Sunken,
            El::padded(El::spaced_stack(if short { 5. } else { 12. }, rows)),
        )
    }
}
