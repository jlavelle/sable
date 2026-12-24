//! Distinguish an empty answer from no answer, and a saved schedule from a fresh one.
#[path = "support/departures.rs"]
mod departures;
mod support;
#[cfg(test)]
#[path = "data-states/tests.rs"]
mod tests;
#[path = "data-states/view.rs"]
mod view;

use departures::{Train, timetable};
use sable::prelude::*;
use std::time::Duration;

type Ctx = ShellCtx<&'static str, Msg>;
const DELAY: u64 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Schedule {
    Morning,
    Updated,
    Empty,
}
impl Schedule {
    fn stamp(self) -> &'static str {
        if self == Self::Morning {
            "07:10"
        } else {
            "07:14"
        }
    }
    fn rows(self) -> Vec<Train> {
        if self == Self::Empty {
            return vec![];
        }
        let mut rows = timetable()[..3].to_vec();
        if self == Self::Updated {
            rows[2].platform = 9;
        }
        rows
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Pending,
    Ready,
    Failed,
    Stopped,
}
#[derive(Clone, Copy)]
struct Request {
    id: usize,
    delay: u64,
    answer: Result<Schedule, ()>,
}

#[derive(Clone, Copy)]
enum Event {
    Morning,
    Offline,
    Empty,
    Race,
}
const EVENTS: [(char, &str, Event); 4] = [
    ('m', "Load the 07:10 schedule", Event::Morning),
    ('o', "Start offline with no saved data", Event::Offline),
    ('e', "Load a day with no departures", Event::Empty),
    ('l', "Deliver the newer reply", Event::Race),
];

#[derive(Clone)]
enum Msg {
    Edit(String),
    Clear,
    Refresh,
    Stop(usize),
    Events,
    Simulate(Event),
    Dismiss,
    Finish(usize),
}

struct Board {
    destination: String,
    saved: Option<Schedule>,
    phase: Phase,
    latest: usize,
    pending: Vec<Request>,
    applied: Vec<usize>,
    ignored: Vec<usize>,
    manual: bool,
}

impl Default for Board {
    fn default() -> Self {
        let mut app = Self {
            destination: String::new(),
            saved: None,
            phase: Phase::Pending,
            latest: 0,
            pending: vec![],
            applied: vec![],
            ignored: vec![],
            manual: true,
        };
        app.simulate(Event::Morning);
        app
    }
}

impl Board {
    fn request(&mut self, answer: Result<Schedule, ()>, delay: u64) {
        self.latest += 1;
        self.phase = Phase::Pending;
        self.pending.push(Request {
            id: self.latest,
            answer,
            delay,
        });
    }
    fn simulate(&mut self, event: Event) {
        self.pending.clear();
        if !matches!(event, Event::Race) {
            self.saved = None;
        }
        match event {
            Event::Morning => self.request(Ok(Schedule::Morning), DELAY),
            Event::Empty => self.request(Ok(Schedule::Empty), DELAY),
            Event::Offline => self.request(Err(()), DELAY),
            Event::Race => {
                self.request(Ok(Schedule::Morning), DELAY * 2);
                self.request(Ok(Schedule::Updated), DELAY);
            }
        }
    }
    fn finish(&mut self, id: usize) {
        let Some(pos) = self.pending.iter().position(|r| r.id == id) else {
            return;
        };
        let reply = self.pending.remove(pos);
        if id != self.latest || self.phase != Phase::Pending {
            self.ignored.push(id);
            return;
        }
        self.applied.push(id);
        match reply.answer {
            Ok(schedule) => {
                self.saved = Some(schedule);
                self.phase = Phase::Ready;
            }
            Err(()) => self.phase = Phase::Failed,
        }
    }
    fn matching(&self, text: &str) -> Vec<Train> {
        let needle = text.trim().to_lowercase();
        self.saved
            .into_iter()
            .flat_map(Schedule::rows)
            .filter(|r| r.destination.to_lowercase().contains(&needle))
            .collect()
    }
    fn command(&self) -> (&'static str, Msg) {
        match self.phase {
            Phase::Ready => ("Refresh", Msg::Refresh),
            Phase::Pending => ("Stop", Msg::Stop(self.latest)),
            Phase::Failed | Phase::Stopped => ("Retry", Msg::Refresh),
        }
    }
    fn show_events(ctx: &mut Ctx) {
        let entries = EVENTS
            .iter()
            .map(|&(key, label, event)| PickerEntry {
                key: key.to_string(),
                label: label.into(),
                search_haystack: label.into(),
                meta: None,
                keys_hint: None,
                yank: YankPayload::inline(label),
                on_pick: Msg::Simulate(event),
            })
            .collect();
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

impl ModalApp for Board {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "board",
            slug: "data-states",
            title: "Data states",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("destination")
    }
    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        if self.manual {
            return vec![];
        }
        self.pending
            .iter()
            .map(|&request| {
                Subscription::thread(
                    format!("schedule-{}", request.id),
                    move |out| {
                        std::thread::sleep(Duration::from_secs(request.delay));
                        let _ = out.emit(request.id);
                    },
                    Msg::Finish,
                )
            })
            .collect()
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        let (label, msg) = self.command();
        keys.bind('r', label, msg).unwrap();
        for (key, label, event) in EVENTS {
            keys.bind(key, label, Msg::Simulate(event)).unwrap();
        }
        if self.manual
            && let Some(request) = self.pending.last()
        {
            keys.bind('d', "Deliver reply", Msg::Finish(request.id))
                .unwrap();
        }
        keys
    }
    fn on_clear_search(&self, _: Self::Screen) -> Option<Msg> {
        (!self.destination.is_empty()).then_some(Msg::Clear)
    }
    fn update(&mut self, msg: Msg, ctx: &mut Ctx) {
        match msg {
            Msg::Edit(text) => self.destination = text,
            Msg::Clear => {
                self.destination.clear();
                ctx.focus_control("destination");
            }
            Msg::Refresh => {
                if self.phase == Phase::Pending {
                    return;
                }
                // The first refresh fails. A retry gets the current platform.
                let next = if self.phase == Phase::Ready {
                    Err(())
                } else {
                    Ok(Schedule::Updated)
                };
                self.request(next, DELAY);
            }
            Msg::Stop(id) => {
                if self.phase == Phase::Pending && self.latest == id {
                    self.pending.clear();
                    self.phase = Phase::Stopped;
                }
            }
            Msg::Events => Self::show_events(ctx),
            Msg::Simulate(event) => self.simulate(event),
            Msg::Finish(id) => {
                self.finish(id);
                ctx.expire_local_commands("This check has finished");
            }
            Msg::Dismiss => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        self.board(ui)
    }
    fn feedback_view(&self) -> &'static str {
        match (self.phase, self.saved) {
            (Phase::Pending, None) => "loading",
            (Phase::Pending, Some(_)) => "refreshing",
            (Phase::Ready, Some(Schedule::Empty)) => "empty",
            (Phase::Ready, _) => "loaded",
            (Phase::Failed, None) => "offline",
            (Phase::Failed, Some(_)) => "stale",
            (Phase::Stopped, _) => "stopped",
        }
    }
    fn observe(&self) -> serde_json::Value {
        let phase = match self.phase {
            Phase::Pending => "pending",
            Phase::Ready => "ready",
            Phase::Failed => "failed",
            Phase::Stopped => "stopped",
        };
        let rows = self.saved.map(Schedule::rows);
        serde_json::json!({
            "phase":phase,"request":self.latest,"applied":self.applied,"ignored":self.ignored,
            "checked":self.saved.map(Schedule::stamp),"rows":rows.as_ref().map(Vec::len),
            "platform":rows.and_then(|r|r.get(2).map(|t|t.platform)),
            "destination":self.destination,"matches":self.saved.map(|_|self.matching(&self.destination).len())
        })
    }
}
fn main() {
    support::run(
        Board {
            manual: std::env::args().any(|arg| arg == "--manual"),
            ..Board::default()
        },
        "sable-data-states",
    );
}
