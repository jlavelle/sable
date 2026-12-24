//! Read a shift log and draft a reply without losing a passage when the log changes.
#[path = "live-reading/history.rs"]
mod history;
mod support;
#[cfg(test)]
#[path = "live-reading/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use sable::prelude::*;
use std::time::Duration;

const LOG: &str = "shift";
const DELAY: u64 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Ready,
    Waiting,
    Done,
}
struct Shift {
    entries: Vec<history::Entry>,
    draft: String,
    delivery: Delivery,
    batch: usize,
    posts: usize,
}
impl Default for Shift {
    fn default() -> Self {
        Self {
            entries: history::start(),
            draft: String::new(),
            delivery: Delivery::Ready,
            batch: 0,
            posts: 0,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Earlier,
    Queue,
    Deliver(usize),
    Reset,
    Live,
    Edit(String),
    Post,
}

impl Shift {
    fn action(&self) -> (&'static str, Msg) {
        match self.delivery {
            Delivery::Ready => ("Queue 3 replies", Msg::Queue),
            Delivery::Waiting => ("Show now", Msg::Deliver(self.batch)),
            Delivery::Done => ("Reset replies", Msg::Reset),
        }
    }
    fn history(&self, ui: &mut UiFrame<Msg>) -> El {
        let log = ui.live_log(LOG, self.entries.iter().map(history::Entry::row));
        let (label, action) = self.action();
        let short = ui.viewport_height() < 420.;
        let header = El::spread(
            El::typeset(
                if short || ui.pane_width() < 420. {
                    Heading
                } else {
                    Title
                },
                "Platform 8",
            ),
            El::typeset(Caption, "Shift log"),
        );
        let tools = El::spread(
            ui.keep_editing_button("earlier", "Noah at 06:50", Msg::Earlier),
            El::column(120., ui.keep_editing_button("arrivals", label, action)),
        );
        let mut content = vec![header, tools];
        if !short {
            content.push(El::typeset(
                Caption,
                match self.delivery {
                    Delivery::Ready => "",
                    Delivery::Waiting => "Jo is updating an earlier message.",
                    Delivery::Done => "3 arrived. Jo also edited 06:48.",
                },
            ));
        }
        // Keep the 06:50 passage away from the live edge on tall displays.
        content.push(El::limited_height(640., log.body));
        let state = if log.following { "Live" } else { "Paused" };
        let label = if self.delivery == Delivery::Waiting {
            format!("{state}  ·  3 due")
        } else {
            state.into()
        };
        let status = ui.region(
            "position",
            if log.following {
                El::status(label, SableTone::Success)
            } else {
                El::typeset(Label, label)
            },
        );
        let beside = if log.following {
            El::column(132., El::min_height(29., El::empty()))
        } else {
            let label = match log.unseen {
                0 => "Go live ↓".to_string(),
                1 => "1 new message ↓".into(),
                n => format!("{n} new messages ↓"),
            };
            El::column(
                132.,
                El::min_height(29., ui.scroll_end_button("latest", label, LOG)),
            )
        };
        content.push(El::spread(status, beside));
        let editor = ui.vim_editor("reply", &self.draft);
        let reply = editor.single_line(ui, "Reply", Msg::Edit);
        let post = ui.submit_button("post", "Post", Msg::Post);
        content.push(El::row(vec![
            El::typeset(Label, "Reply"),
            El::grow(reply),
            post,
        ]));
        let page = El::spaced_fill_stack(if short { 5. } else { 8. }, content);
        El::centered_fill(680., El::padded_fill(page))
    }
}

impl ModalApp for Shift {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "log",
            slug: "live-reading",
            title: "Live reading",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("reply")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('d', "Noah’s directions at 06:50", Msg::Earlier)
            .unwrap();
        let (label, action) = self.action();
        keys.bind('u', label, action).unwrap();
        keys.bind('l', "Go live", Msg::Live).unwrap();
        keys.bind('p', "Post reply", Msg::Post).unwrap();
        keys
    }
    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        if self.delivery != Delivery::Waiting {
            return vec![];
        }
        let batch = self.batch;
        vec![Subscription::thread(
            format!("replies-{batch}"),
            |out| {
                std::thread::sleep(Duration::from_secs(DELAY));
                let _ = out.emit(());
            },
            move |()| Msg::Deliver(batch),
        )]
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Earlier => {
                ctx.focus_control("reply");
                ctx.align_region("shift:06:50", ScrollAlign::Top);
            }
            Msg::Live => ctx.scroll_to_end(LOG),
            Msg::Queue => {
                self.batch += 1;
                self.delivery = Delivery::Waiting;
                ctx.focus_control("reply");
                ctx.set_status("");
            }
            Msg::Deliver(batch) => {
                if self.delivery == Delivery::Waiting && batch == self.batch {
                    history::deliver(&mut self.entries);
                    self.delivery = Delivery::Done;
                    if ctx.focused_id() == "arrivals" {
                        ctx.focus_control("reply");
                    }
                    ctx.expire_local_commands("Replies already arrived");
                    ctx.set_status("3 replies arrived");
                }
            }
            Msg::Reset => {
                self.delivery = Delivery::Ready;
                history::reset(&mut self.entries);
                ctx.focus_control("reply");
                ctx.set_status("Replies reset");
            }
            Msg::Edit(value) => self.draft = value,
            Msg::Post => {
                ctx.focus_control("reply");
                if self.draft.trim().is_empty() {
                    ctx.set_status("Write a reply first");
                    return;
                }
                self.posts += 1;
                self.entries.push(history::Entry::post(
                    self.posts,
                    std::mem::take(&mut self.draft),
                ));
                ctx.scroll_to_end(LOG);
                ctx.set_status("Posted");
            }
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        self.history(ui)
    }
    fn observe(&self) -> serde_json::Value {
        serde_json::json!({
            "pending":self.delivery==Delivery::Waiting,"arrived":self.delivery==Delivery::Done,
            "draft":self.draft,"posts":self.posts,"last":self.entries.last().map(|e|&e.text),
            "entries":self.entries.len()
        })
    }
}
fn main() {
    support::run(Shift::default(), "sable-live-reading");
}
