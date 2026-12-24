//! The inbox is a projection. Removing a row never invalidates its draft.
use super::*;

impl Kind {
    pub(super) const ALL: [Self; 3] = [Self::Bag, Self::Book, Self::Keys];
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Bag => "bags",
            Self::Book => "books",
            Self::Keys => "keys",
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Bag => "Bags",
            Self::Book => "Books",
            Self::Keys => "Keys",
        }
    }
}

impl Report {
    pub(super) fn row(self) -> String {
        format!("report:{}", self.number)
    }
    pub(super) fn first(self) -> &'static str {
        self.name.split_whitespace().next().unwrap()
    }
    pub(super) fn summary(self) -> String {
        format!("#{}  ·  {}  ·  {}", self.number, self.time, self.name)
    }
    pub(super) fn terms(self) -> String {
        format!(
            "{} {} {} {}",
            self.summary(),
            self.title,
            self.train,
            self.note
        )
        .to_lowercase()
    }
}

pub(super) const NEW: Report = Report {
    number: 186,
    title: "House keys",
    name: "Noa Weiss",
    train: "IC 108",
    time: "09:18",
    kind: Kind::Keys,
    note: "I left two keys on a green cord near the café counter. Did someone find them?",
};

// A draft must have something to send. Only use this as a predicate.
// Copy and delivery preserve the original whitespace, joiners and accents.
pub(super) fn has_content(text: &str) -> bool {
    use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
    let ignored = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    text.chars()
        .any(|c| !c.is_whitespace() && !c.is_control() && !ignored.contains(c))
}

#[derive(Default)]
pub(super) struct Reply {
    pub text: String,
    pub sent: bool,
    pub closed: bool,
}

impl Reply {
    pub(super) fn writable(&self) -> bool {
        !self.sent && !self.closed
    }
    pub(super) fn has_draft(&self) -> bool {
        !self.sent && has_content(&self.text)
    }
}

impl Default for Inbox {
    fn default() -> Self {
        let mut reports: Vec<_> = MORNING
            .into_iter()
            .map(|report| (report, Reply::default()))
            .collect();
        for (report, reply) in &mut reports {
            reply.text = match report.number {
                184 => "We found a bag in coach 3. What colour is the luggage tag?",
                182 => "Is there a number stamped on the bell?",
                _ => "",
            }
            .into();
        }
        Self {
            reports,
            open: 184,
            closed_list: false,
            filters: Filters::default(),
            search: None,
            pending: false,
            closing: None,
            reviewing: None,
            deliveries: vec![],
        }
    }
}

impl Inbox {
    pub(super) fn current(&self) -> (Report, &Reply) {
        let (report, reply) = self
            .reports
            .iter()
            .find(|(r, _)| r.number == self.open)
            .expect("open report retained");
        (*report, reply)
    }

    pub(super) fn available(&self) -> impl Iterator<Item = (Report, &Reply)> {
        self.reports
            .iter()
            .filter(|(_, r)| r.closed == self.closed_list)
            .map(|(r, reply)| (*r, reply))
    }

    pub(super) fn visible(&self) -> impl Iterator<Item = Report> {
        self.available()
            .filter(|(r, reply)| self.filters.matches(*r, reply.has_draft()))
            .map(|(r, _)| r)
    }

    pub(super) fn can_arrive(&self) -> bool {
        !self.pending && !self.reports.iter().any(|(r, _)| r.number == NEW.number)
    }

    pub(super) fn back_target(&self) -> String {
        self.visible()
            .find(|r| r.number == self.open)
            .map_or_else(|| "filter".to_owned(), Report::row)
    }
}
