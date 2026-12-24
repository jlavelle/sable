//! Browse a changing inbox, narrow the results and reply to one specific report.
//! The example's event menu simulates a second operator. All replies stay local.
#[path = "list-detail/model.rs"]
mod model;
#[path = "support/reports.rs"]
mod reports;
#[path = "list-detail/search.rs"]
mod search;
mod support;
#[cfg(test)]
#[path = "list-detail/tests.rs"]
mod tests;
#[path = "list-detail/view.rs"]
mod view;

use model::*;
use reports::*;
use sable::prelude::*;
use search::{Edit, Filters};
use std::time::Duration;

const SEARCH: &str = "advanced";
const WAIT: u64 = 6;
type Ctx = ShellCtx<&'static str, Msg>;

struct Inbox {
    reports: Vec<(Report, Reply)>,
    open: Id,
    closed_list: bool,
    filters: Filters,
    search: Option<Filters>,
    pending: bool,
    closing: Option<Id>,
    reviewing: Option<Id>,
    deliveries: Vec<Id>,
}

#[derive(Clone)]
enum Msg {
    Open(Id),
    Back,
    Detail(Id),
    Filter(String),
    Scope(bool),
    Clear,
    Advanced,
    Edit(Edit),
    Apply,
    DismissSearch,
    Write(Id, String),
    Review(Id),
    Send(Id, String),
    CancelReview,
    Events,
    Arrival,
    Refresh,
    ShowNew,
    Schedule(Id),
    Close(Id),
    Dismiss,
}

impl Inbox {
    fn focus_detail(&self, ctx: &mut Ctx) {
        ctx.focus_in_column(PaneId::Main, "report", self.detail_target());
    }

    fn reply_control(&self) -> Option<&'static str> {
        let (_, reply) = self.current();
        if reply.writable() {
            Some("reply")
        } else {
            (!reply.text.is_empty()).then_some("copy")
        }
    }

    fn detail_target(&self) -> String {
        let focus = self.reply_control().unwrap_or("back");
        format!("detail:{}:{focus}", self.open)
    }

    fn new_matches(&self, filters: &Filters) -> bool {
        if self.pending {
            return filters.matches(NEW, false);
        }
        self.reports.iter().any(|(r, reply)| {
            r.number == NEW.number && !reply.closed && filters.matches(*r, reply.has_draft())
        })
    }

    fn events(&self, filters: &Filters) -> Vec<(char, String, Msg)> {
        let mut options = vec![];
        if self.can_arrive() {
            options.push(('i', "Receive a new report".into(), Msg::Arrival));
        }
        if self.pending {
            options.push(('l', "Add new reports".into(), Msg::Refresh));
        }
        if self.new_matches(filters) {
            options.push(('g', "Focus #186 in Active".into(), Msg::ShowNew));
        }
        let (report, reply) = self.current();
        if !reply.closed {
            let name = format!("#{} · {}", report.number, report.name);
            if self.closing.is_none() {
                options.push((
                    't',
                    format!("Close in {WAIT}s · #{} {}", report.number, report.name),
                    Msg::Schedule(self.open),
                ));
            }
            options.push(('c', format!("Close {name} now"), Msg::Close(self.open)));
        }
        options
    }

    fn show_events(&self, ctx: &mut Ctx) {
        let entries = self
            .events(&self.filters)
            .into_iter()
            .map(|(key, label, msg)| PickerEntry {
                key: key.to_string(),
                meta: None,
                keys_hint: None,
                search_haystack: label.clone(),
                yank: YankPayload::inline(label.clone()),
                label,
                on_pick: msg,
            })
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            ctx.push_overlay(
                OverlayId::new("events"),
                OverlaySpec::Picker(PickerSpec {
                    title: "Events".into(),
                    placeholder: "Choose an event".into(),
                    active_key: None,
                    entries,
                    on_dismiss: Msg::Dismiss,
                }),
            );
        }
    }

    fn change_filters(&mut self, filters: Filters, ctx: &mut Ctx) {
        self.filters = filters;
        ctx.scroll_to_top("results");
    }

    fn close_report(&mut self, id: Id, ctx: &mut Ctx) {
        let Some((_, reply)) = self.reports.iter_mut().find(|(r, _)| r.number == id) else {
            return;
        };
        if reply.closed {
            return;
        }
        reply.closed = true;
        if self.closing == Some(id) {
            self.closing = None;
        }
        if self.reviewing == Some(id) {
            self.reviewing = None;
            ctx.close_overlay(OverlayId::new(format!("send:{id}")));
        }
        // A scheduled closure revokes the matching event menu as well.
        ctx.expire_local_commands(format!("Report #{id} is no longer active"));
        if id == self.open || (id == NEW.number && self.filters.matches(NEW, reply.has_draft())) {
            ctx.close_overlay(OverlayId::new("events"));
        }
        if id == self.open && ctx.focused_id().starts_with("confirm:") {
            self.focus_detail(ctx);
        }
        ctx.set_status(format!("Jo closed report #{id}"));
    }
}

impl ModalApp for Inbox {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "inbox",
            slug: "inbox",
            title: "List and detail",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        // A closed report with no reply has no action in the split view.
        // Leave focus at Filter if the report has exited the list.
        if self.reply_control().is_some() && self.visible().any(|r| r.number == 185) {
            Some("report:185")
        } else {
            Some("filter")
        }
    }
    fn replacement_focus(
        &self,
        _: Self::Screen,
        lost: &str,
        column: Option<&str>,
    ) -> Option<String> {
        // The last available event can retire its own toolbar button.
        let toolbar = matches!(lost, "new" | "events");
        if lost.starts_with("detail:")
            || lost == "scroll:report"
            || (toolbar && column == Some("report"))
        {
            let target = self.detail_target();
            // Widening can remove the compact view's only control (Reports).
            Some(if target == lost {
                self.back_target()
            } else {
                target
            })
        } else if lost.starts_with("report:") || lost == "clear" || toolbar {
            Some("filter".into())
        } else {
            None
        }
    }
    fn on_clear_search(&self, _: Self::Screen) -> Option<Msg> {
        self.filters.active().then_some(Msg::Clear)
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut map = LocalKeymap::new();
        map.bind('a', "Advanced search", Msg::Advanced).unwrap();
        map.bind('b', "Back to reports", Msg::Back).unwrap();
        let (r, reply) = self.current();
        map.bind(
            'd',
            format!("View {} · #{}", r.name, r.number),
            Msg::Detail(r.number),
        )
        .unwrap();
        if reply.writable() && reply.has_draft() {
            map.bind_shared_for(
                SharedAction::Review,
                format!("reply to {}", r.name),
                Msg::Review(r.number),
            )
            .unwrap();
        }
        for (key, label, msg) in self.events(&self.filters) {
            map.bind(key, label, msg).unwrap();
        }
        map
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        let Some(id) = self.closing else {
            return vec![];
        };
        vec![Subscription::thread(
            format!("close:{id}"),
            |out| {
                std::thread::sleep(Duration::from_secs(WAIT));
                let _ = out.emit(());
            },
            move |()| Msg::Close(id),
        )]
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx) {
        match msg {
            Msg::Open(id) if self.visible().any(|r| r.number == id) => {
                self.open = id;
                self.focus_detail(ctx);
                ctx.scroll_to_top("report");
            }
            Msg::Back => {
                ctx.focus_in_column(PaneId::Main, "results", self.back_target());
            }
            Msg::Detail(id) if id == self.open => self.focus_detail(ctx),
            Msg::Scope(closed) => {
                self.closed_list = closed;
                ctx.scroll_to_top("results");
            }
            Msg::Filter(text) => {
                // Blurring the live filter can be the press on a matched row.
                // Do not move the target between pointer down and release.
                self.filters.change(Edit::Text(text));
            }
            Msg::Clear => {
                self.change_filters(Filters::default(), ctx);
                ctx.focus_in_column(PaneId::Main, "results", "filter");
            }
            Msg::Advanced => {
                self.search = Some(self.filters.clone());
                let title = if self.closed_list {
                    "Search closed reports"
                } else {
                    "Search active reports"
                };
                ctx.open_modal(
                    OverlayId::new(SEARCH),
                    CustomModalSpec::live(title, Msg::DismissSearch, Self::search_dialog)
                        .width_px(476.),
                    "keywords",
                );
            }
            Msg::Edit(edit) => {
                if let Some(staged) = &mut self.search {
                    staged.change(edit);
                }
            }
            Msg::Apply => {
                if let Some(staged) = self.search.take() {
                    if let Some((field, _)) = staged.error() {
                        self.search = Some(staged);
                        ctx.enter_vim_field(field);
                    } else {
                        ctx.close_overlay(OverlayId::new(SEARCH));
                        self.change_filters(staged, ctx);
                        ctx.focus_in_column(PaneId::Main, "results", "filter");
                    }
                }
            }
            Msg::DismissSearch => self.search = None,
            // A disappearing editor commits to the report that mounted it, even
            // if a different report has opened or the original just closed.
            Msg::Write(id, text) => {
                if let Some((_, reply)) = self.reports.iter_mut().find(|(r, _)| r.number == id)
                    && !reply.sent
                {
                    reply.text = text;
                    if reply.closed && id == self.open {
                        self.focus_detail(ctx);
                    }
                }
            }
            Msg::Review(id) if id == self.open && self.reviewing.is_none() => {
                let (report, reply) = self.current();
                if reply.writable() && reply.has_draft() {
                    ctx.push_overlay(
                        OverlayId::new(format!("send:{id}")),
                        OverlaySpec::Confirm(ConfirmSpec::new(
                            format!("Send to {} · #{id}?", report.name),
                            format!("{} · {}\n{}", report.title, report.train, reply.text),
                            "Send reply",
                            Msg::Send(id, reply.text.clone()),
                            Msg::CancelReview,
                        )),
                    );
                    self.reviewing = Some(id);
                }
            }
            Msg::CancelReview => self.reviewing = None,
            Msg::Send(id, text) if self.reviewing == Some(id) => {
                self.reviewing = None;
                if id != self.open {
                    return;
                }
                if let Some((_, reply)) = self.reports.iter_mut().find(|(r, _)| r.number == id)
                    && reply.writable()
                    && reply.has_draft()
                    && reply.text == text
                {
                    reply.sent = true;
                    self.deliveries.push(id);
                    self.focus_detail(ctx);
                    ctx.set_status(format!("Reply sent · #{id}"));
                }
            }
            Msg::Events => self.show_events(ctx),
            Msg::Arrival if self.can_arrive() => {
                self.pending = true;
                ctx.set_status("1 new report");
            }
            Msg::Refresh | Msg::ShowNew => {
                if self.pending {
                    self.pending = false;
                    self.reports.insert(0, (NEW, Reply::default()));
                }
                // Refresh leaves the cursor on its original owner, even near
                // the bottom. Only Show asks for a new focus destination.
                if !self
                    .reports
                    .iter()
                    .any(|(r, reply)| r.number == NEW.number && !reply.closed)
                {
                    ctx.set_status("Report #186 is no longer active");
                } else if self.new_matches(&self.filters) && matches!(msg, Msg::ShowNew) {
                    self.closed_list = false;
                    ctx.focus_in_column(PaneId::Main, "results", NEW.row());
                    ctx.set_status("House keys · #186");
                } else {
                    ctx.set_status(if !self.new_matches(&self.filters) {
                        "#186 didn’t match"
                    } else {
                        "Added #186"
                    });
                }
            }
            Msg::Schedule(id)
                if self.open == id && self.closing.is_none() && !self.current().1.closed =>
            {
                self.closing = Some(id);
                ctx.set_status(format!("Jo will close #{id} in {WAIT} seconds"));
            }
            Msg::Close(id) => self.close_report(id, ctx),
            _ => {}
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        self.inbox(ui)
    }
    fn feedback_view(&self) -> &'static str {
        if self.search.is_some() {
            "advanced-search"
        } else if self.closed_list {
            "closed-reports"
        } else {
            "active-reports"
        }
    }
    fn observe(&self) -> serde_json::Value {
        let (report, reply) = self.current();
        serde_json::json!({
            "open": report.number,
            "closed_list": self.closed_list,
            "visible": self.visible().map(|r|r.number).collect::<Vec<_>>(),
            "filters":self.filters.observe(),"staged":self.search.as_ref().map(Filters::observe),
            "pending":self.pending,"closing":self.closing,"closed":reply.closed,"sent":reply.sent,
            "drafts":self.reports.iter().filter(|(_,r)|r.has_draft()).map(|(r,_)|r.number).collect::<Vec<_>>(),
            "deliveries":self.deliveries,
        })
    }
}

fn main() {
    support::run(Inbox::default(), "sable-list-detail")
}
