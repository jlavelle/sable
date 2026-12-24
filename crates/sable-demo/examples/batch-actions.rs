//! Assign the reviewed reports. Hidden marks and failed assignments survive.
#[path = "support/reports.rs"]
mod reports;
mod support;
#[cfg(test)]
#[path = "batch-actions/tests.rs"]
mod tests;
#[path = "batch-actions/view.rs"]
mod view;

use reports::*;
use sable::prelude::*;
use std::time::Duration;

const TABLE: &str = "reports";
type Ctx = ShellCtx<&'static str, Msg>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Open,
    Failed,
    Assigned,
    Taken,
}

#[derive(Clone, Copy)]
struct Case {
    report: Report,
    state: State,
}

impl Case {
    fn desk(self) -> &'static str {
        match self.report.kind {
            Kind::Bag => "Bags",
            Kind::Book => "Books",
            Kind::Keys => "Keys",
        }
    }
    fn id(self) -> Id {
        self.report.number
    }
    fn available(self) -> bool {
        matches!(self.state, State::Open | State::Failed)
    }
    fn status(self) -> &'static str {
        match self.state {
            State::Open => "—",
            State::Assigned => self.desk(),
            State::Failed => "Failed",
            State::Taken => "Taken",
        }
    }
}
impl ModalItem for Case {
    type Key = Id;
    fn item_key(&self) -> Id {
        self.id()
    }
    fn search_haystack(&self) -> String {
        let r = self.report;
        format!(
            "#{}  {}  {}  {}  {}  {}",
            r.number,
            r.title,
            r.name,
            r.time,
            r.train,
            self.status()
        )
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Default, Clone, PartialEq, Eq)]
struct Plan {
    ids: Vec<Id>,
    retry: bool,
    hidden: Vec<String>,
}

impl Plan {
    // A note on the review follows the displayed reports, including
    // the ones the action leaves out. Reopening the same plan restores it.
    fn overlay_id(&self) -> OverlayId {
        let verb = if self.retry { "retry" } else { "assign" };
        let ids = self
            .ids
            .iter()
            .map(Id::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mut key = format!("{verb}:{ids}");
        if !self.hidden.is_empty() {
            key.push_str(":hidden:");
            key.push_str(&self.hidden.join(","));
        }
        OverlayId::new(key)
    }
}

// A later worker update can invalidate a failed assignment even after its
// checkbox is cleared. Keep the report ID with the result.
struct Receipt {
    failed: Option<Id>,
    text: String,
    detail: String,
}

struct Desk {
    rows: [Case; 6],
    bags: bool,
    reviewing: Option<(usize, Plan)>,
    serial: usize,
    calls: Vec<Vec<Id>>,
    receipt: Option<Receipt>,
    claim_remaining: Option<TableSelection>,
    race: bool,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            rows: MORNING.map(|report| Case {
                report,
                state: State::Open,
            }),
            bags: false,
            reviewing: None,
            serial: 0,
            calls: vec![],
            receipt: None,
            claim_remaining: None,
            race: false,
        }
    }
}
#[derive(Clone)]
enum Msg {
    Scope(String),
    Clear,
    Review,
    Submit(usize),
    Cancel,
    Inspect(Case),
    ShowHidden,
    Schedule,
    Reorder,
    Taken,
}

impl Desk {
    fn case(&self, id: Id) -> Case {
        *self
            .rows
            .iter()
            .find(|c| c.id() == id)
            .expect("known report")
    }
    fn plan(&self, selection: &TableSelection) -> Plan {
        let matching: Vec<_> = selection
            .matching
            .iter()
            .filter_map(|key| {
                self.rows
                    .iter()
                    .find(|c| c.id().to_string() == *key && c.available())
            })
            .collect();
        let retry = matching.iter().any(|c| c.state == State::Failed);
        let ids = matching
            .iter()
            .filter(|c| !retry || c.state == State::Failed)
            .map(|c| c.id())
            .collect();
        Plan {
            ids,
            retry,
            hidden: selection.hidden.clone(),
        }
    }
    fn ask(&mut self, ctx: &mut Ctx) {
        let Some(selection) = ctx.table_selection(TABLE) else {
            return;
        };
        let plan = self.plan(selection);
        if plan.ids.is_empty() {
            ctx.set_status("Mark an open report in this view first");
            return;
        }
        let verb = if plan.retry { "Retry" } else { "Assign" };
        let count = plan.ids.len();
        let title = format!(
            "{verb} {count} report{}?",
            if count == 1 { "" } else { "s" }
        );
        let mut lines: Vec<_> = plan
            .ids
            .iter()
            .map(|&id| {
                let c = self.case(id);
                format!(
                    "#{id} · {} → {}\n{}",
                    c.report.name,
                    c.desk(),
                    c.report.title
                )
            })
            .collect();
        if !plan.hidden.is_empty() {
            lines.push(format!(
                "Still marked outside this view\n{}",
                numbers(&plan.hidden)
            ));
        }
        self.serial += 1;
        self.claim_remaining = None;
        let mut confirm = ConfirmSpec::new(
            title,
            lines.join("\n\n"),
            format!("{verb} {count}"),
            Msg::Submit(self.serial),
            Msg::Cancel,
        );
        confirm.cancel_label = "Cancel".into();
        ctx.open_confirmation(plan.overlay_id(), confirm);
        self.reviewing = Some((self.serial, plan));
    }

    fn submit(&mut self, serial: usize, ctx: &mut Ctx) {
        let Some((token, reviewed)) = &self.reviewing else {
            return;
        };
        if serial != *token {
            return;
        }
        let mut current = ctx
            .table_selection(TABLE)
            .map(|s| self.plan(s))
            .unwrap_or_default();
        let mut expected = reviewed.clone();
        // Reordering affects the next review. Keep the exact submitted order
        // from this one and reject a change of membership, even at equal count.
        current.ids.sort();
        expected.ids.sort();
        let (_, plan) = self.reviewing.take().unwrap();
        if current != expected {
            ctx.set_status("Selection changed · review again");
            return;
        }
        let mut failed = None;
        let mut assigned = Vec::new();
        for &id in &plan.ids {
            let row = self.rows.iter_mut().find(|c| c.id() == id).unwrap();
            // One failure per run. The retry goes to this same report.
            if id == 184 && row.state == State::Open {
                row.state = State::Failed;
                failed = Some(id);
            } else {
                row.state = State::Assigned;
                assigned.push(id);
                ctx.unmark(TABLE, id);
            }
        }
        let text = match (assigned.as_slice(), failed) {
            ([ok], Some(id)) => format!("#{ok} assigned · #{id} failed"),
            ([], Some(id)) => format!("#{id} failed · try again"),
            (ok, Some(id)) => format!("{} assigned · #{id} failed", ok.len()),
            ([ok], None) => format!("#{ok} assigned to {}", self.case(*ok).desk()),
            (ok, None) => format!("{} reports assigned", ok.len()),
        };
        let detail = if assigned.len() > 1 {
            self.by_desk(&assigned)
        } else {
            String::new()
        };
        self.receipt = Some(Receipt {
            failed,
            text,
            detail,
        });
        if failed.is_none()
            && !plan.hidden.is_empty()
            && ctx.selected_keys(TABLE).len() == plan.ids.len()
        {
            ctx.focus_control("hidden");
        }
        self.calls.push(plan.ids);
        if !assigned.is_empty() {
            ctx.set_status(self.by_desk(&assigned));
        }
    }

    fn by_desk(&self, ids: &[Id]) -> String {
        let mut desks: Vec<(&str, Vec<Id>)> = vec![];
        for &id in ids {
            let desk = self.case(id).desk();
            match desks.iter_mut().find(|(name, _)| *name == desk) {
                Some((_, ids)) => ids.push(id),
                None => desks.push((desk, vec![id])),
            }
        }
        desks
            .iter()
            .map(|(desk, ids)| format!("{} → {desk}", numbers(ids)))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    fn taken(&mut self, ctx: &mut Ctx) {
        self.race = false;
        let row = self.rows.iter_mut().find(|c| c.id() == 184).unwrap();
        if !row.available() {
            ctx.set_status("#184 already has a desk");
            return;
        }
        row.state = State::Taken;
        ctx.unmark(TABLE, 184);
        ctx.set_status("Another desk took #184");
        let retired = self.receipt.as_ref().is_some_and(|r| r.failed == Some(184));
        if retired {
            self.receipt = None;
        }
        if let Some((_, plan)) = &self.reviewing
            && (plan.ids.contains(&184) || plan.hidden.iter().any(|id| id == "184"))
        {
            ctx.close_overlay(plan.overlay_id());
            self.reviewing = None;
        }
        if let Some(selection) = ctx.table_selection(TABLE) {
            let mut left = selection.clone();
            left.matching.retain(|key| key != "184");
            left.hidden.retain(|key| key != "184");
            if &left != selection || (retired && self.plan(&left).ids.is_empty()) {
                if !left.matching.is_empty() || !left.hidden.is_empty() {
                    ctx.set_status("Review remaining marks");
                }
                self.claim_remaining = Some(left);
            }
        }
    }
}

fn numbers(ids: &[impl std::fmt::Display]) -> String {
    ids.iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(", ")
}
impl ModalApp for Desk {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "reports",
            slug: "batch-actions",
            title: "Batch actions",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("reports:check:185")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind_shared_for(SharedAction::Review, "matching marks", Msg::Review)
            .unwrap();
        if !self.race && self.case(184).available() {
            keys.bind('u', "Reorder and claim #184", Msg::Schedule)
                .unwrap();
        }
        keys
    }
    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        if !self.race {
            return vec![];
        }
        vec![Subscription::thread(
            "claim",
            |out| {
                std::thread::sleep(Duration::from_secs(2));
                if out.emit(false).is_ok() {
                    std::thread::sleep(Duration::from_secs(3));
                    let _ = out.emit(true);
                }
            },
            |claim| if claim { Msg::Taken } else { Msg::Reorder },
        )]
    }
    fn update(&mut self, msg: Msg, ctx: &mut Ctx) {
        match msg {
            Msg::Scope(scope) => self.bags = scope == "bags",
            Msg::Clear | Msg::ShowHidden => {
                if matches!(msg, Msg::ShowHidden)
                    && let Some(id) = ctx.table_selection(TABLE).and_then(|s| s.hidden.first())
                {
                    ctx.focus_control(format!("reports:check:{id}"));
                }
                self.bags = false;
                ctx.set_table_filter(TABLE, "");
            }
            Msg::Review => self.ask(ctx),
            Msg::Submit(token) => self.submit(token, ctx),
            Msg::Cancel => self.reviewing = None,
            Msg::Inspect(case) => Self::inspect(case, ctx),
            Msg::Schedule => {
                self.race = true;
                ctx.set_status("#184 taken in 5 s · Reorder in 2 s");
            }
            Msg::Reorder => {
                self.rows.reverse();
                ctx.set_status("Feed reordered");
            }
            Msg::Taken => self.taken(ctx),
        }
    }
    fn on_clear_search(&self, _: Self::Screen) -> Option<Msg> {
        self.bags.then_some(Msg::Clear)
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        self.page(ui)
    }
    fn observe(&self) -> serde_json::Value {
        let by_state = |state| {
            let mut ids: Vec<Id> = self
                .rows
                .iter()
                .filter(|r| r.state == state)
                .map(|c| c.id())
                .collect();
            ids.sort();
            ids
        };
        serde_json::json!({"bags":self.bags,"calls":self.calls,"assigned":by_state(State::Assigned),"failed":by_state(State::Failed),
            "taken":by_state(State::Taken),"review":self.reviewing.as_ref().map(|(_,p)|&p.ids),"race":self.race,"first":self.rows[0].id()})
    }
}
fn main() {
    support::run(Desk::default(), "sable-batch-actions");
}
