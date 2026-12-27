//! Comment on a few lines of a handbook with a row for every line.
#[path = "long-document/handbook.rs"]
mod handbook;
mod support;
#[cfg(test)]
#[path = "long-document/tests.rs"]
mod tests;

use SableElement as El;
use TextRole::*;
use handbook::{Line, handbook};
use sable::prelude::*;

const LINES: &str = "lines";

struct Comment {
    lines: Vec<usize>,
    text: String,
}

struct Handbook {
    lines: Vec<Line>,
    comments: Vec<Comment>,
    /// The lines that the open field is about.
    about: Vec<usize>,
    draft: String,
}

impl Default for Handbook {
    fn default() -> Self {
        Self {
            lines: handbook(),
            comments: Vec::new(),
            about: Vec::new(),
            draft: String::new(),
        }
    }
}

#[derive(Clone)]
enum Msg {
    Comment,
    CommentOn(usize),
    Follow(usize),
    Draft(String),
    Save,
    Cancel,
    Next,
}

impl ModalItem for Line {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.number
    }
    fn search_haystack(&self) -> String {
        format!("{} {}", self.number, self.text)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(&self.text)
    }
}

fn numbers(lines: &[usize]) -> String {
    match lines {
        [line] => format!("line {line}"),
        [first, .., last] if last - first + 1 == lines.len() => format!("lines {first} to {last}"),
        _ => format!("{} lines", lines.len()),
    }
}

impl Handbook {
    fn comment_on(&mut self, lines: Vec<usize>, ctx: &mut ShellCtx<&'static str, Msg>) {
        let Some(last) = lines.last() else {
            return ctx.set_status("Move to a line first");
        };
        if self.about != lines {
            self.draft.clear();
        }
        ctx.type_in_field(format!("comment:{last}"));
        self.about = lines;
    }

    fn close(&mut self, ctx: &mut ShellCtx<&'static str, Msg>) {
        for line in std::mem::take(&mut self.about) {
            ctx.unmark(LINES, line);
            ctx.focus_control(format!("{LINES}:row:{line}"));
        }
        self.draft.clear();
    }

    fn row(&self, line: &Line, ui: &mut UiFrame<'_, Msg>) -> El {
        let number = line.number;
        let style = TypeStyle::new(Body);
        let words = TextSpan::new(SpanStyle::Plain, line.text.as_str());
        let text = match line.see {
            None => style.paragraph(vec![words]),
            Some(see) => {
                let link = ParagraphSpan::link("see", format!("line {see}"), Msg::Follow(see));
                let spans = vec![
                    words.into(),
                    TextSpan::new(SpanStyle::Plain, " See ").into(),
                    link,
                    TextSpan::new(SpanStyle::Plain, ".").into(),
                ];
                ui.link_paragraph(&format!("text:{number}"), style, spans)
            }
        };
        let digits = TypeStyle {
            figures: FigureStyle::Tabular,
            align: TypeAlign::Right,
            tone: Some(SableTone::Neutral),
            ..TypeStyle::new(Body)
        };
        let number = El::column(32., digits.text(number.to_string()));
        let mut parts = vec![text];
        let ends = |lines: &[usize]| lines.last() == Some(&line.number);
        for comment in self.comments.iter().filter(|c| ends(&c.lines)) {
            let label = format!("On {}: {}", numbers(&comment.lines), comment.text);
            parts.push(El::text(label));
        }
        if ends(&self.about) {
            let ids = ["comment", "save", "cancel"];
            let [id, save, cancel] = ids.map(|id| format!("{id}:{}", line.number));
            let about = format!("Comment on {}", numbers(&self.about));
            let field = ui.vim_field(&id, &about, &self.draft, false, Msg::Draft);
            let save = ui.submit_button(save, "Save", Msg::Save);
            let cancel = ui.action_button(cancel, "Cancel", None, Msg::Cancel);
            parts.push(El::field(about, None, field));
            parts.push(El::row(vec![save, cancel]));
        }
        El::spread_top(number, El::grow(El::stack(parts)))
    }
}

impl ModalApp for Handbook {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "handbook",
            slug: "long-document",
            title: "Long document",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("lines:row:1")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        let mut keys = LocalKeymap::new();
        keys.bind('c', "Comment on lines", Msg::Comment).unwrap();
        keys.bind('g', "Go to the next comment", Msg::Next).unwrap();
        keys
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        let current = || ctx.current_row(LINES)?.parse::<usize>().ok();
        match msg {
            Msg::Comment => {
                let marks = ctx.selected_keys(LINES).iter();
                let mut lines: Vec<_> = marks.filter_map(|key| key.parse().ok()).collect();
                if lines.is_empty() {
                    lines.extend(current());
                }
                self.comment_on(lines, ctx);
            }
            Msg::CommentOn(line) => self.comment_on(vec![line], ctx),
            Msg::Follow(line) => ctx.focus_control(format!("{LINES}:row:{line}")),
            Msg::Draft(text) => self.draft = text,
            Msg::Save if self.draft.trim().is_empty() => {
                ctx.set_status("Write a comment first");
            }
            Msg::Save => {
                let text = std::mem::take(&mut self.draft);
                let lines = self.about.clone();
                self.comments.push(Comment { lines, text });
                self.comments.sort_by_key(|c| c.lines.last().copied());
                self.close(ctx);
            }
            Msg::Cancel => self.close(ctx),
            Msg::Next => {
                let at = current().unwrap_or(0);
                let mut ends = self.comments.iter().filter_map(|c| c.lines.last());
                match ends.clone().find(|line| **line > at).or(ends.next()) {
                    Some(line) => ctx.focus_control(format!("{LINES}:row:{line}")),
                    None => ctx.set_status("No comments yet"),
                }
            }
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let spec = TableSpec::new(LINES, vec![]).grouped_by(|line: &Line| line.part.clone());
        let list = ui.list_with(
            &spec,
            &self.lines,
            TableOptions::default(),
            |line, ui| self.row(line, ui),
            |line| Msg::CommentOn(line.number),
        );
        let count = match self.comments.len() {
            1 => "1 comment".into(),
            n => format!("{n} comments"),
        };
        let role = if ui.viewport_height() < 420. {
            Heading
        } else {
            Title
        };
        let title = El::spread(
            El::typeset(role, "Opening the stations"),
            El::typeset(Label, count),
        );
        let page = El::fill_stack(vec![ui.region("title", title), list]);
        El::centered_fill(760., El::padded_fill(page))
    }
    fn observe(&self) -> serde_json::Value {
        let comments = self.comments.iter();
        let comments: Vec<_> = comments
            .map(|c| serde_json::json!({"lines": c.lines, "text": c.text}))
            .collect();
        serde_json::json!({
            "count": comments.len(), "comments": comments, "about": self.about, "draft": self.draft,
        })
    }
}

fn main() {
    support::run(Handbook::default(), "sable-long-document");
}
