//! Opt-in review layer. The app never sees review keystrokes, draft text or clicks.
use super::*;
use serde_json::json;
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(feature = "platform")]
#[path = "feedback/picture.rs"]
pub(super) mod picture;
#[path = "feedback/store.rs"]
mod store;

use store::Store;

/// How many of the last keys and clicks a note keeps.
const ACTIONS_KEPT: usize = 60;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Scope {
    screen: String,
    view: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    overlay: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Note {
    id: String,
    app: String,
    #[serde(flatten)]
    scope: Scope,
    text: String,
    target: Option<String>,
    #[serde(flatten)]
    place: Place,
}

/// Where a note points and how the window was then.
#[derive(Clone, Serialize, Deserialize)]
struct Place {
    theme: String,
    // Older notes used the same key for a region and a control.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    region_target: bool,
    position: [f32; 2],
    viewport: [f32; 2],
    relative: Option<[f32; 2]>,
    scroll: BTreeMap<String, f32>,
}

/// What a reader of the note needs to know about the moment it was begun.
#[derive(Default)]
struct Moment {
    app_version: Option<String>,
    target_kind: Option<String>,
    target_label: Option<String>,
    target_text: Option<String>,
    screen_text: Option<String>,
    state: Option<serde_json::Value>,
    actions: Option<serde_json::Value>,
    /// The window, and when the picture was taken. The view can have changed since.
    picture: Option<(SystemTime, Vec<u8>)>,
}

struct Action {
    at: Instant,
    screen: String,
    on: String,
    did: Did,
}

#[derive(PartialEq)]
enum Did {
    Key(String),
    /// Only how much was typed, because it can be private.
    Typed(u32),
    Click,
}

impl Note {
    /// When the note was begun, which its ID starts with.
    fn seconds(&self) -> f64 {
        let nanos = self.id.split('-').next();
        let nanos = nanos.and_then(|nanos| u64::from_str_radix(nanos, 16).ok());
        std::time::Duration::from_nanos(nanos.unwrap_or_default()).as_secs_f64()
    }

    /// Keep the original point for reproduction. Draw both kinds of pins
    /// at the current position of the target, including its scroll clip.
    fn pin(&self, book: &BoundsBook) -> Option<[f32; 2]> {
        let (Some(id), Some([u, v])) = (&self.target, self.place.relative) else {
            let [x, y] = self.place.position;
            let vp = book.viewport();
            return (x >= 0. && y >= 0. && x < vp.w && y < vp.h).then_some(self.place.position);
        };
        let region = if self.place.region_target {
            book.painted_region(id)?
        } else {
            book.painted_target(id)?
        };
        let r = region.bounds;
        let [x, y] = [r.x + r.w * u, r.y + r.h * v];
        let clip = region.clip?;
        (x >= clip.x && y >= clip.y && x < clip.right() && y < clip.bottom()).then_some([x, y])
    }
}

struct Draft {
    // The example launcher takes the same lock before replacing the window.
    _guard: Option<File>,
    note: Note,
    moment: Moment,
    input: Entity<VimInputState>,
    panel_at_top: bool,
}

pub(super) struct Feedback {
    store: Store,
    app: String,
    pub(super) app_version: Option<String>,
    pub(super) camera: Option<fn() -> Option<Vec<u8>>>,
    /// The window as it was before the review bar opened.
    picture: Option<(SystemTime, Vec<u8>)>,
    actions: VecDeque<Action>,
    pub(super) active: bool,
    panel_at_top: bool,
    scope: Scope,
    notes: Vec<Note>,
    draft: Option<Draft>,
    selected: Option<usize>,
    note_scroll: ScrollHandle,
    message: String,
}

impl Feedback {
    pub(super) fn needs_fresh_press(&self, key: &str) -> bool {
        matches!(key, "enter" | "return") || (self.draft.is_none() && matches!(key, "n" | "tab"))
    }

    pub(super) fn new(dir: PathBuf, app: String) -> Self {
        Self {
            store: Store { dir },
            app,
            app_version: None,
            camera: None,
            picture: None,
            actions: VecDeque::new(),
            active: false,
            panel_at_top: false,
            scope: Scope::default(),
            notes: Vec::new(),
            draft: None,
            selected: None,
            note_scroll: ScrollHandle::new(),
            message: String::new(),
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = Some(index);
        self.note_scroll = ScrollHandle::new();
        self.message.clear();
    }

    fn refresh(&mut self, scope: Scope) {
        self.scope = scope;
        self.notes.clear();
        self.selected = None;
        self.message.clear();
        match self.store.open_notes(&self.app, &self.scope) {
            Ok((notes, unreadable)) => {
                self.notes = notes;
                if unreadable > 0 {
                    self.message = format!("Notes that could not be read: {unreadable}");
                }
            }
            Err(error) => self.message = format!("Could not read the notes · {error}"),
        }
    }

    fn did(&mut self, screen: String, on: String, did: Did) {
        let at = Instant::now();
        if let (Some(last), Did::Typed(more)) = (self.actions.back_mut(), &did)
            && let Did::Typed(count) = &mut last.did
            && last.screen == screen
        {
            *count += more;
            last.at = at;
            return;
        }
        if self.actions.len() == ACTIONS_KEPT {
            self.actions.pop_front();
        }
        self.actions.push_back(Action {
            at,
            screen,
            on,
            did,
        });
    }

    fn last_actions(&self) -> serde_json::Value {
        let actions = self.actions.iter().map(|action| {
            let (kind, value) = match &action.did {
                Did::Key(key) => ("key", json!(key)),
                Did::Typed(count) => ("typed_characters", json!(count)),
                Did::Click => ("click", json!(true)),
            };
            json!({
                "seconds_before": (action.at.elapsed().as_secs_f64() * 10.).round() / 10.,
                "screen": action.screen, "on": action.on, kind: value,
            })
        });
        actions.collect()
    }

    fn watching(&self) -> bool {
        File::open(self.store.dir.join(".watch"))
            .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    }
}

impl<A: ModalApp> ModalShell<A> {
    fn feedback_scope(&self) -> Scope {
        Scope {
            screen: self.current_screen_spec().slug.to_owned(),
            view: self.app.feedback_view().to_owned(),
            subject: self.app.feedback_subject(),
            overlay: self
                .overlays
                .top()
                .map(|frame| frame.id.as_str().to_owned()),
        }
    }

    /// Keeps a key for the next note. Text is only counted, also when it is lost because its field
    /// went away.
    pub(super) fn remember_key(&mut self, ks: &Keystroke, is_lost: bool) {
        let is_command = !is_lost
            && !self.picker_open()
            && matches!(
                self.mode,
                ModalMode::UiNormal { .. } | ModalMode::UiVisual { .. } | ModalMode::Hint(_)
            );
        let did = match Self::printable_char(ks) {
            Some(_) if !is_command => Did::Typed(1),
            Some(ch) if ch != ' ' => Did::Key(ch.to_string()),
            _ => {
                let held = ks.modifiers;
                let names = [
                    (held.control, "ctrl-"),
                    (held.alt, "alt-"),
                    (held.platform, "super-"),
                    (held.shift, "shift-"),
                ];
                let held = names.into_iter().filter(|(is_held, _)| *is_held);
                Did::Key(
                    held.map(|(_, name)| name)
                        .chain([ks.key.as_str()])
                        .collect(),
                )
            }
        };
        self.remember(self.focus_stop(), did);
    }

    pub(super) fn remember_click(&mut self, target: Option<&str>) {
        self.remember(target.unwrap_or_default().to_owned(), Did::Click);
    }

    fn remember(&mut self, on: String, did: Did) {
        let screen = self.current_screen_spec().slug.to_owned();
        if let Some(f) = self.feedback.as_mut().filter(|f| !f.active) {
            f.did(screen, on, did);
        }
    }

    fn moment_of(&self, target: Option<&str>, area: Option<Rect2D>, cx: &App) -> Moment {
        let control = target.and_then(|id| self.controls.iter().find(|c| c.id.as_str() == id));
        let texts = &self.bounds_book.text;
        let has_text = |text: &String| !text.trim().is_empty();
        let f = self.feedback.as_ref();
        Moment {
            app_version: f.and_then(|f| f.app_version.clone()),
            target_kind: control.map(|c| format!("{:?}", c.kind)),
            target_label: control.map(|c| c.label.clone()).filter(has_text),
            target_text: area
                .map(|area| texts.text_in(self.overlays.top().is_some(), area))
                .filter(has_text),
            screen_text: Some(texts.screen_text()).filter(has_text),
            state: serde_json::to_value(self.observe(None, cx)).ok(),
            actions: f.map(Feedback::last_actions),
            picture: f.and_then(|f| f.picture.clone()),
        }
    }

    fn start_note(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let scroll = self
            .compute_content_scroll_status()
            .into_iter()
            .map(|(id, s)| (id, s.offset_px))
            .collect();
        let Some(f) = &mut self.feedback else {
            return;
        };
        if !f.active || f.draft.is_some() {
            return;
        }
        let guard = if let Some(path) = std::env::var_os("SABLE_DRAFT_LOCK") {
            let lock = OpenOptions::new()
                .append(true)
                .create(true)
                .mode(0o600)
                .open(path);
            match lock {
                Ok(file) if file.try_lock().is_ok() => Some(file),
                _ => {
                    f.message = "Cannot start a draft while the window is being replaced.".into();
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let vp = self.bounds_book.viewport();
        // A text-only scroll area has a synthetic keyboard target covering the
        // whole viewport. A marked paragraph inside it is the more useful anchor.
        let region = self.bounds_book.feedback_target(x, y).or_else(|| {
            f.scope.overlay.as_ref()?;
            let rect = self.bounds_book.get("region:overlay")?;
            (x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom())
                .then(|| "region:overlay".to_owned())
        });
        let target = self
            .controls
            .iter()
            .filter(|c| {
                (region.is_none() || !c.kind.is_bar())
                    && self.bounds_book.is_visible(c.id.as_str())
                    && self.bounds_book.point_in_clip(c.id.as_str(), x, y)
            })
            .filter_map(|c| {
                self.bounds_book
                    .get(c.id.as_str())
                    .map(|r| (c.id.as_str(), r))
            })
            .filter(|(_, r)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .min_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
            .map(|(id, _)| id.to_owned());
        let region_target = target.is_none()
            && region
                .as_ref()
                .is_some_and(|id| self.bounds_book.painted_region(id).is_some());
        let target = target.or(region);
        let area = target.as_ref().and_then(|id| {
            if region_target {
                self.bounds_book.painted_region(id).map(|r| r.bounds)
            } else {
                self.bounds_book.get(id)
            }
        });
        let relative = area.map(|r| [(x - r.x) / r.w, (y - r.y) / r.h]);
        let moment = self.moment_of(target.as_deref(), area, cx);
        let Some(f) = &mut self.feedback else {
            return;
        };
        let input = cx.new(|_| {
            let mut editor = VimInputState::multiline("", 3, memory_register_store())
                .soft_wrap(true)
                .placeholder("Describe the change…");
            editor.enter_edit(Some("i"));
            editor
        });
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        f.message.clear();
        f.selected = None;
        f.draft = Some(Draft {
            _guard: guard,
            // A live update may move the subject. Keep the editor still
            // while typing. Tab moves the bar if it covers the new position.
            panel_at_top: y > vp.h / 2.,
            note: Note {
                id: format!("{timestamp:x}-{}", std::process::id()),
                app: f.app.clone(),
                scope: f.scope.clone(),
                text: String::new(),
                target,
                place: Place {
                    theme: cx.theme().name.to_string(),
                    region_target,
                    position: [x, y],
                    viewport: [vp.w, vp.h],
                    relative,
                    scroll,
                },
            },
            moment,
            input,
        });
        cx.notify();
    }

    fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.feedback else {
            return;
        };
        let Some(draft) = &mut f.draft else {
            return;
        };
        draft.note.text = draft.input.read(cx).display_value().trim().to_owned();
        if draft.note.text.is_empty() {
            f.message = "Write a note before saving.".into();
        } else if let Err(err) = f.store.save(&draft.note, &draft.moment) {
            f.message = format!("Could not save · {err}");
        } else if draft.note.scope != f.scope {
            f.draft = None;
            f.message = "Saved on the previous view".into();
        } else {
            f.notes.push(draft.note.clone());
            f.draft = None;
            f.select(f.notes.len() - 1);
            f.message = "Saved locally".into();
        }
        cx.notify();
    }

    pub(super) fn handle_feedback_key(&mut self, ks: &Keystroke, cx: &mut Context<Self>) -> bool {
        let key = ks.key.as_str();
        let requested = (key == "f8").then(|| self.feedback_scope());
        let Some(f) = &mut self.feedback else {
            return false;
        };
        if !f.active {
            let Some(scope) = requested else {
                return false;
            };
            self.text_drag = None;
            f.active = true;
            f.picture = f.camera.and_then(|take| Some((SystemTime::now(), take()?)));
            f.refresh(scope);
        } else if let Some(draft) = &mut f.draft {
            match key {
                "escape" => {
                    f.draft = None;
                    f.message.clear();
                }
                "enter" | "return" if ks.modifiers.shift => {
                    draft.input.update(cx, |s, _| s.insert_ime_text("\n"));
                }
                "enter" | "return" => self.save_note(cx),
                "tab" if !draft.input.read(cx).literal_pending() => {
                    draft.panel_at_top = !draft.panel_at_top;
                }
                "v" if ks.modifiers.control || ks.modifiers.platform => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        draft.input.update(cx, |s, _| s.insert_ime_text(&text));
                    }
                }
                _ => {
                    let outcome = draft.input.update(cx, |s, _| {
                        s.handle_keystroke_with_ime(ks, self.ux.field_coupling)
                    });
                    if matches!(outcome, Some(VimKeyOutcome::PropagateForIme)) {
                        cx.propagate();
                        return true;
                    }
                }
            }
        } else {
            match key {
                "escape" | "f8" => f.active = false,
                "enter" | "return" | "n" => {
                    let book = &self.bounds_book;
                    let viewport = book.viewport();
                    let area = book
                        .target_clip_id(&self.focused_id)
                        .and_then(|clip| book.get_clip(&clip))
                        .and_then(|r| r.intersection(viewport))
                        .unwrap_or(viewport);
                    let (x, y) = self
                        .text_note_bounds()
                        .and_then(|r| r.intersection(viewport))
                        .or_else(|| book.get(&self.focused_id)?.intersection(area))
                        .unwrap_or(area)
                        .center();
                    self.start_note(x, y, cx);
                }
                "j" | "k" if !f.notes.is_empty() => {
                    let count = f.notes.len();
                    f.select(match (key, f.selected) {
                        ("j", Some(i)) => (i + 1) % count,
                        ("k", Some(i)) => (i + count - 1) % count,
                        ("k", None) => count - 1,
                        _ => 0,
                    });
                }
                "pageup" | "pagedown" if f.selected.is_some() => {
                    let sh = &f.note_scroll;
                    let dy = sh.bounds().size.height * if key == "pageup" { 0.9 } else { -0.9 };
                    sh.set_offset(point(
                        px(0.),
                        (sh.offset().y + dy).clamp(-sh.max_offset().y.abs(), px(0.)),
                    ));
                }
                "tab" => f.panel_at_top = !f.panel_at_top,
                "r" => f.refresh(f.scope.clone()),
                _ => {}
            }
        }
        cx.notify();
        true
    }

    pub(super) fn render_feedback(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.feedback.as_ref().filter(|f| f.active)?;
        let scope = self.feedback_scope();
        let f = self.feedback.as_mut()?;
        // A worker can close a dialog or replace a view under a draft.
        // Move the visible pins, keeping the draft on its original subject.
        if f.scope != scope {
            f.refresh(scope);
            f.picture = None;
        }
        let colors = cx.theme().colors.clone();
        let vp = self.bounds_book.viewport();
        let mut layer = div()
            .id("feedback")
            .absolute()
            .inset_0()
            .occlude()
            .overflow_hidden()
            .on_click(cx.listener(|s, ev: &gpui::ClickEvent, _, cx| {
                let p = ev.position();
                s.start_note(logical(p.x), logical(p.y), cx);
            }));
        let marker = |x: f32, y: f32, label: String| {
            div()
                .absolute()
                .left(px((x - 10.).max(0.)))
                .top(px((y - 10.).max(0.)))
                .rounded_full()
                .min_w(px(20.))
                .h(px(20.))
                .bg(colors.accent)
                .text_color(colors.fg_on_accent)
                .text_size(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .child(label)
        };
        for (i, note) in f.notes.iter().enumerate() {
            let Some([x, y]) = note.pin(&self.bounds_book) else {
                continue;
            };
            layer = layer.child(
                marker(x, y, (i + 1).to_string())
                    .id(("feedback-pin", i))
                    .cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(f) = &mut s.feedback {
                            f.select(i);
                        }
                        cx.notify();
                    })),
            );
        }
        let mut panel = div()
            .id("feedback-panel")
            .absolute()
            .left(px(8.))
            .right(px(8.))
            .bg(colors.overlay)
            .border(px(1.))
            .border_color(colors.focus)
            .rounded(px(7.))
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(px(14.))
            .text_color(colors.fg)
            .on_click(|_, _, cx| cx.stop_propagation());
        if let Some(draft) = &f.draft {
            let editor = draft.input.clone();
            let coupling = self.ux.field_coupling;
            let current = draft.note.scope == f.scope;
            let pin = draft.note.pin(&self.bounds_book).filter(|_| current);
            if let Some([x, y]) = pin {
                layer = layer.child(marker(x, y, "+".into()));
            }
            let target = if current {
                draft.note.target.as_deref().unwrap_or("window")
            } else {
                "previous view"
            };
            panel = if draft.panel_at_top {
                panel.top(px(8.))
            } else {
                panel.bottom(px(8.))
            };
            let short = vp.h < 420.;
            let heading = if short {
                format!("Note  ·  {target}  ·  Esc cancel")
            } else {
                format!(
                    "New note  ·  {target}  ·  Enter save  ·  Shift-Enter new line  ·  Esc cancel"
                )
            };
            panel = panel
                .child(heading)
                .child(
                    crate::vim_input::VimInput::new("feedback-editor", draft.input.clone())
                        .visible_rows(Some(if short { 2 } else { 3 }))
                        .ui_focused(true)
                        .ime_focus(self.focus_handle.clone())
                        .on_mouse_down(move |ev, _, cx| {
                            editor.update(cx, |s, cx| {
                                s.click_at(ev.position, coupling);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    SableButton::new(
                        "save-note",
                        if short {
                            "Save note  (Enter)"
                        } else {
                            "Save note"
                        },
                    )
                    .style(ButtonStyle::Primary)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.save_note(cx);
                    })),
                );
            if f.camera.is_some() && draft.moment.picture.is_none() {
                panel = panel.child("No picture of the window. The note keeps its text.");
            }
        } else {
            let status = if f.watching() {
                "Watcher connected"
            } else {
                "Local only"
            };
            panel = if f.panel_at_top {
                panel.top(px(8.))
            } else {
                panel.bottom(px(8.))
            };
            panel = panel.child(format!(
                "Feedback  ·  {status}  ·  {} open  ·  Click to pin  ·  Enter on focus  ·  j/k review  ·  Tab move bar  ·  r reload  ·  Esc exit",
                f.notes.len()
            ));
            if let Some(i) = f.selected
                && let Some(note) = f.notes.get(i)
            {
                panel = panel.child(
                    div()
                        .id("feedback-note")
                        .w_full()
                        .max_h(px(vp.h * 0.42))
                        .overflow_y_scroll()
                        .track_scroll(&f.note_scroll)
                        .child(format!(
                            "#{}   {}   ·   {}",
                            i + 1,
                            note.target.as_deref().unwrap_or("window"),
                            note.text
                        )),
                );
            }
        }
        if !f.message.is_empty() {
            panel = panel.child(f.message.clone());
        }
        Some(layer.child(panel).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framework::LocalKeymap;
    use crate::testkit::ShellTestHarness;
    use gpui::Modifiers;
    use std::fs;

    #[derive(Default)]
    struct Example {
        activations: usize,
        extra: Option<String>,
        subject: Option<String>,
    }
    impl ModalApp for Example {
        type Screen = &'static str;
        type Msg = ();

        fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
            vec![ScreenSpec {
                id: "test",
                slug: "test",
                title: "Test",
                has_sidebar: false,
                default_bottom_open: false,
            }]
        }
        fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
            LocalKeymap::new()
        }
        fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {
            self.activations += 1;
        }
        fn feedback_view(&self) -> &'static str {
            if self.activations.is_multiple_of(2) {
                "before"
            } else {
                "after"
            }
        }
        fn feedback_subject(&self) -> Option<String> {
            self.subject.clone()
        }
        fn observe(&self) -> serde_json::Value {
            json!({"activations": self.activations})
        }
        fn view(&self, _: Self::Screen, ui: &mut UiFrame<()>) -> SableElement {
            let body = ui.scroll_area("reading", |ui| {
                let intro = ui.feedback_region("intro", SableElement::text("Pin here"));
                match &self.extra {
                    Some(text) => SableElement::stack(vec![
                        intro,
                        ui.feedback_region("extra", SableElement::text(text.clone())),
                    ]),
                    None => intro,
                }
            });
            SableElement::padded_fill(SableElement::fill_stack(vec![
                ui.action_button("button", "Run", None, ()),
                body,
            ]))
        }
        fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
            Some("button")
        }
    }

    fn test_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "sable-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn tab_moves_a_note_without_changing_its_text_or_anchor() {
        let dir = test_dir("move");
        let mut h = ShellTestHarness::with_viewport(Example::default(), 320., 360.);
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        h.dispatch_key_tokens("f8 enter a");
        let panel = |h: &mut ShellTestHarness<Example>| {
            h.read_shell(|s, _| {
                s.feedback
                    .as_ref()
                    .unwrap()
                    .draft
                    .as_ref()
                    .unwrap()
                    .panel_at_top
            })
        };
        let before = panel(&mut h);
        h.dispatch_key_tokens("tab b");
        assert_ne!(panel(&mut h), before);
        h.resize(900., 630.);
        assert_ne!(panel(&mut h), before);
        h.dispatch_key_tokens("tab c enter");
        h.read_shell(|s, _| {
            let note = &s.feedback.as_ref().unwrap().notes[0];
            assert_eq!(note.text, "abc");
            assert_eq!(note.target.as_deref(), Some("button"));
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_saved_note_keeps_what_was_there_but_not_what_was_typed() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = test_dir("moment");
        let mut h = ShellTestHarness::with_viewport(Example::default(), 900., 630.);
        h.update_shell(|s, _| {
            let mut f = Feedback::new(dir.clone(), "test".into());
            f.app_version = Some("1.2".into());
            f.camera = Some(|| Some(b"picture".to_vec()));
            s.feedback = Some(f);
        });
        h.click_target("button");
        h.dispatch_key_tokens("ctrl-d / s e c r e t escape f8 enter n o enter");
        let db = rusqlite::Connection::open(dir.join("feedback.db")).unwrap();
        let column = |name: &str| -> String {
            let query = format!("SELECT CAST({name} AS TEXT) FROM note");
            db.query_one(&query, [], |row| row.get(0)).unwrap()
        };
        assert_eq!(column("text"), "no");
        assert_eq!(column("app_version"), "1.2");
        assert_eq!(column("picture"), "picture");
        assert_eq!(column("target"), "button");
        assert_eq!(column("target_kind"), "Action");
        assert_eq!(column("target_label"), "Run");
        assert!(column("screen_text").contains("Pin here"));
        assert!(column("created_at").starts_with("20"));
        let state: serde_json::Value = serde_json::from_str(&column("state")).unwrap();
        assert_eq!(state["app"]["activations"], 1);
        let actions: Vec<serde_json::Value> = serde_json::from_str(&column("actions")).unwrap();
        assert_eq!(actions[0]["click"], true);
        assert_eq!(actions[0]["on"], "button");
        let keys: Vec<_> = actions.iter().filter_map(|a| a["key"].as_str()).collect();
        assert_eq!(keys, ["ctrl-d", "/", "escape"]);
        let typed = actions.iter().find(|a| a["typed_characters"].is_number());
        assert_eq!(typed.unwrap()["typed_characters"], 6);
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        for file in fs::read_dir(&dir).unwrap() {
            assert_eq!(mode(&file.unwrap().path()), 0o600);
        }
        let (x, y) = h.read_shell(|s, _| s.bounds_book.get("feedback:intro").unwrap().center());
        h.click_at(x, y);
        h.dispatch_key_tokens("a enter");
        let shown: String = db
            .query_one(
                "SELECT target_text FROM note WHERE target = 'feedback:intro'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(shown, "Pin here");
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_key_is_kept_once_and_lost_text_is_only_counted() {
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| {
            s.feedback = Some(Feedback::new(test_dir("keys"), "test".into()));
            s.step_waits = true;
        });
        h.dispatch_key_tokens("j");
        h.update_shell(|s, _| {
            assert!(s.feedback.as_ref().unwrap().actions.is_empty());
            s.waiting_keys.clear();
            s.step_waits = false;
            s.field_gone.set(true);
        });
        h.dispatch_key_tokens("s e c");
        h.read_shell(|s, _| {
            let actions = &s.feedback.as_ref().unwrap().actions;
            assert_eq!(actions.len(), 1);
            assert!(actions[0].did == Did::Typed(3));
        });
    }

    #[test]
    fn a_picture_of_another_view_is_not_kept() {
        let dir = test_dir("other-view");
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| {
            let mut f = Feedback::new(dir.clone(), "test".into());
            f.camera = Some(|| Some(b"picture".to_vec()));
            s.feedback = Some(f);
        });
        h.dispatch_key_tokens("f8");
        h.read_shell(|s, _| assert!(s.feedback.as_ref().unwrap().picture.is_some()));
        h.update_shell(|s, cx| {
            s.app.subject = Some("next".into());
            cx.notify();
        });
        h.run_frame();
        h.read_shell(|s, _| assert!(s.feedback.as_ref().unwrap().picture.is_none()));
    }

    #[test]
    fn a_note_stays_with_the_record_that_was_open() {
        let dir = test_dir("record");
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| {
            s.feedback = Some(Feedback::new(dir.clone(), "test".into()));
            s.app.subject = Some("one".into());
        });
        h.dispatch_key_tokens("f8 enter a enter");
        for (record, count) in [("two", 0), ("one", 1)] {
            h.update_shell(|s, _| s.app.subject = Some(record.into()));
            h.dispatch_key_tokens("r");
            h.run_frame();
            h.read_shell(|s, _| {
                let notes = &s.feedback.as_ref().unwrap().notes;
                assert_eq!(notes.len(), count, "{record}");
            });
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn notes_from_files_come_into_the_database_once_and_stay_resolved() {
        let dir = test_dir("files");
        fs::create_dir(&dir).unwrap();
        let old = |id: &str| {
            json!({"id": id, "app": "test", "screen": "test", "view": "before", "theme": "dark",
                "target": "button", "position": [10., 20.], "viewport": [900., 630.],
                "relative": [0.5, 0.5], "scroll": {}, "text": id})
        };
        for id in ["18f3f06b22e80aba-1", "18f3f06b22e80abb-1"] {
            fs::write(dir.join(format!("{id}.json")), old(id).to_string()).unwrap();
        }
        fs::write(dir.join("18f3f06b22e80aba-1.resolved"), "").unwrap();
        let copy = old("18f3f06b22e80abb-1").to_string();
        fs::write(dir.join("18f3f06b22e80abb-1 copy.json"), copy).unwrap();
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        for _ in 0..2 {
            h.dispatch_key_tokens("f8");
            h.read_shell(|s, _| {
                let notes = &s.feedback.as_ref().unwrap().notes;
                let texts: Vec<_> = notes.iter().map(|note| note.text.as_str()).collect();
                assert_eq!(texts, ["18f3f06b22e80abb-1"]);
                assert!(notes[0].pin(&s.bounds_book).is_some());
            });
            h.dispatch_key_tokens("escape");
        }
        assert!(dir.join("18f3f06b22e80abb-1.json").exists());
        let late = "18f3f06b22e80abc-1";
        fs::write(dir.join(format!("{late}.json")), old(late).to_string()).unwrap();
        rusqlite::Connection::open(dir.join("feedback.db"))
            .unwrap()
            .execute(
                "UPDATE note SET place = '{}' WHERE id = '18f3f06b22e80abb-1'",
                [],
            )
            .unwrap();
        h.dispatch_key_tokens("f8");
        h.read_shell(|s, _| {
            let f = s.feedback.as_ref().unwrap();
            assert_eq!(f.notes.len(), 1);
            assert_eq!(f.notes[0].id, late);
            assert_eq!(f.message, "Notes that could not be read: 1");
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_field_closing_behind_a_note_does_not_drop_its_letters() {
        let dir = test_dir("behind");
        let mut h = ShellTestHarness::with_viewport(Example::default(), 900., 630.);
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        h.dispatch_key_tokens("f8 enter a");
        h.update_shell(|s, _| s.lost_typing = Some(gpui::Task::ready(())));
        h.dispatch_key_tokens("b c enter");
        h.read_shell(|s, _| assert_eq!(s.feedback.as_ref().unwrap().notes[0].text, "abc"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_draft_and_saved_pin_follow_the_moved_control() {
        let dir = test_dir("pin");
        let mut h = ShellTestHarness::with_viewport(Example::default(), 400., 520.);
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        let (x, y) = h.assert_target_visible("button").center();
        h.dispatch_key_tokens("f8 enter a");
        h.resize(900., 630.);
        let (left, top) = h.assert_target_visible("button").center();
        assert_ne!((x, y), (left, top));
        for saved in [false, true] {
            if saved {
                h.dispatch_key_tokens("enter");
            }
            h.read_shell(|s, _| {
                let feedback = s.feedback.as_ref().unwrap();
                let note = if saved {
                    &feedback.notes[0]
                } else {
                    &feedback.draft.as_ref().unwrap().note
                };
                assert_eq!(note.place.position, [x, y]);
                assert_eq!(note.pin(&s.bounds_book), Some([left, top]));
            });
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_reply_during_feedback_keeps_the_draft_on_the_view_where_it_started() {
        let dir = test_dir("moving");
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        let notes = |h: &mut ShellTestHarness<Example>| {
            h.read_shell(|s, _| {
                s.feedback
                    .as_ref()
                    .unwrap()
                    .notes
                    .iter()
                    .map(|n| n.text.clone())
                    .collect::<Vec<_>>()
            })
        };
        h.dispatch_key_tokens("f8 enter a enter enter b");
        assert_eq!(notes(&mut h), ["a"]);
        h.dispatch_app_msg(());
        assert!(notes(&mut h).is_empty());
        h.dispatch_key_tokens("c enter");
        assert!(notes(&mut h).is_empty());
        h.dispatch_key_tokens("enter d enter");
        assert_eq!(notes(&mut h), ["d"]);
        h.dispatch_app_msg(());
        assert_eq!(notes(&mut h), ["a", "bc"]);
        h.dispatch_key_tokens("escape f8");
        assert_eq!(notes(&mut h), ["a", "bc"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn configured_feedback_preserves_the_gesture_while_open_and_closed() {
        let dir = test_dir("held");
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        h.dispatch_key_tokens(",");
        h.repeat_key(",");
        assert!(h.read_shell(|s, _| s.pending_local.is_some()));
        h.dispatch_key_tokens("escape f8 n");
        h.repeat_key("n");
        h.read_shell(|s, cx| {
            let draft = s.feedback.as_ref().unwrap().draft.as_ref().unwrap();
            assert_eq!(draft.input.read(cx).display_value(), "");
        });
        h.dispatch_key_tokens("escape escape ,");
        h.repeat_key(",");
        assert!(h.read_shell(|s, _| s.pending_local.is_some()));
        assert!(!dir.exists());
    }

    #[test]
    fn a_note_after_wheel_scrolling_uses_the_visible_text_and_preserves_the_selection() {
        let dir = test_dir("scroll");
        let example = Example {
            extra: Some("Another departure. ".repeat(120)),
            ..Default::default()
        };
        let mut h = ShellTestHarness::with_viewport(example, 400., 320.);
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        h.dispatch_key_tokens("ctrl-t g g v e");
        let area = h.read_shell(|s, _| s.bounds_book.get_clip("clip:content:reading").unwrap());
        let (x, y) = area.center();
        h.scroll_at(x, y, 0., -450.);
        assert_eq!(h.observe().status_msg, "↑ Caret · Enter returns");
        h.dispatch_key_tokens("f8 enter");
        h.read_shell(|s, _| {
            let note = &s.feedback.as_ref().unwrap().draft.as_ref().unwrap().note;
            assert_eq!(note.target.as_deref(), Some("feedback:extra"));
            assert_eq!(note.place.position, [x, y]);
        });
        h.dispatch_key_tokens("escape escape enter y");
        assert_eq!(h.clipboard_text().as_deref(), Some("Pin"));
        assert_eq!(h.observe().mode_kind, "TextCursor");
        assert!(!dir.exists());
        h.assert_invariants("return from feedback");
    }

    #[test]
    fn feedback_soft_rows_follow_the_cursor_without_changing_saved_text() {
        let dir = test_dir("wrap");
        let mut h = ShellTestHarness::with_viewport(Example::default(), 400., 520.);
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        h.dispatch_key_tokens("v v e f8 enter");
        h.read_shell(|s, _| {
            let note = &s.feedback.as_ref().unwrap().draft.as_ref().unwrap().note;
            assert_eq!(note.target.as_deref(), Some("feedback:intro"));
            assert_eq!(
                note.place.position,
                <[f32; 2]>::from(s.text_caret_bounds().unwrap().center())
            );
        });
        h.dispatch_key_tokens("escape escape");
        assert_eq!(h.observe().mode_kind, "TextSelection");
        h.dispatch_key_tokens("y");
        assert_eq!(h.clipboard_text().as_deref(), Some("Pin"));
        h.dispatch_key_tokens("f8 enter");
        let text = format!("Zürich café e\u{301} 🚆 {}end", "platform ".repeat(28));
        h.simulate_input(&text);
        let position = |h: &mut ShellTestHarness<Example>| {
            h.read_shell(|s, cx| {
                let draft = s.feedback.as_ref().unwrap().draft.as_ref().unwrap();
                let input = draft.input.read(cx);
                assert_eq!(input.display_value(), text);
                input.cursor()
            })
        };
        let end = position(&mut h);
        h.dispatch_key_tokens("up home");
        let middle = position(&mut h);
        assert_eq!(middle.row, 0);
        assert!(middle.col > 0 && middle.col < end.col);
        h.resize(1800., 920.);
        assert_eq!(position(&mut h), middle);
        h.resize(400., 520.);
        h.dispatch_key_tokens("down end");
        assert_eq!(position(&mut h), end);
        h.dispatch_key_tokens("shift-enter");
        h.simulate_input(&"x".repeat(240));
        h.dispatch_key_tokens("enter");
        h.read_shell(|s, _| {
            let f = s.feedback.as_ref().unwrap();
            let (saved, _) = f.store.open_notes("test", &f.scope).unwrap();
            assert_eq!(saved[0].text, format!("{text}\n{}", "x".repeat(240)));
        });
        h.dispatch_key_tokens("pagedown");
        h.read_shell(|s, _| assert!(s.feedback.as_ref().unwrap().note_scroll.offset().y < px(0.)));
        h.dispatch_key_tokens("pageup escape");
        h.assert_invariants("long note saved");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_incoming_decision_keeps_its_first_focus_under_a_note_or_selection() {
        for input in [
            "ctrl-t",
            "ctrl-t v l",
            "f8 enter a",
            "ctrl-t v l f8 enter a",
        ] {
            let dir = test_dir("incoming");
            let mut h = ShellTestHarness::with_viewport(Example::default(), 400., 520.);
            h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
            h.dispatch_key_tokens(input);
            h.update_shell(|s, cx| {
                s.push_test_overlay(
                    OverlayId::new("decision"),
                    OverlaySpec::Confirm(ConfirmSpec::new("Send?", "Ticket", "Send", (), ())),
                    cx,
                );
                s.request_focus("confirm:cancel".into(), None, cx);
            });
            h.run_frame();
            if input.contains("f8") {
                h.dispatch_key_tokens("b");
                h.read_shell(|s, cx| {
                    let draft = s.feedback.as_ref().unwrap().draft.as_ref().unwrap();
                    assert_eq!(draft.input.read(cx).display_value(), "ab");
                    assert!(draft.note.scope.overlay.is_none());
                });
                h.dispatch_key_tokens("escape escape");
            }
            assert_eq!(h.observe().focused_id, "confirm:cancel", "{input}");
            h.dispatch_key_tokens("enter");
            assert_eq!(h.observe().focused_id, "button");
        }
    }

    #[test]
    fn dialog_notes_follow_their_layer_and_never_land_on_covered_content() {
        let dir = test_dir("dialog-feedback");
        let mut h = ShellTestHarness::with_viewport(Example::default(), 600., 450.);
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        let open = |h: &mut ShellTestHarness<Example>, id: &str| {
            h.update_shell(|s, cx| {
                s.push_test_overlay(
                    OverlayId::new(id),
                    OverlaySpec::Confirm(ConfirmSpec::new(
                        "Test",
                        "Confirm this change?",
                        "OK",
                        (),
                        (),
                    )),
                    cx,
                )
            });
            h.run_frame();
            h.dispatch_key_tokens("f8");
        };
        open(&mut h, "one");
        let (x, y) = h.read_shell(|s, _| {
            assert!(s.bounds_book.get("feedback:intro").is_none());
            s.bounds_book.get("region:overlay").unwrap().center()
        });
        h.click_at(x, y);
        h.dispatch_key_tokens("d enter");
        h.read_shell(|s, _| {
            let note = &s.feedback.as_ref().unwrap().notes[0];
            assert_eq!(note.scope.overlay.as_deref(), Some("one"));
            assert_eq!(note.target.as_deref(), Some("region:overlay"));
        });
        let text: String = rusqlite::Connection::open(dir.join("feedback.db"))
            .unwrap()
            .query_one("SELECT target_text FROM note", [], |row| row.get(0))
            .unwrap();
        assert!(text.contains("Confirm this change?"), "{text}");
        assert!(!text.contains("Pin here"), "{text}");
        h.dispatch_key_tokens("enter");
        h.read_shell(|s, _| {
            assert_eq!(
                s.feedback
                    .as_ref()
                    .unwrap()
                    .draft
                    .as_ref()
                    .unwrap()
                    .note
                    .target
                    .as_deref(),
                Some("confirm:accept")
            )
        });
        h.dispatch_key_tokens("escape escape escape f8");
        h.read_shell(|s, _| assert!(s.feedback.as_ref().unwrap().notes.is_empty()));
        h.dispatch_key_tokens("escape");
        open(&mut h, "two");
        h.read_shell(|s, _| assert!(s.feedback.as_ref().unwrap().notes.is_empty()));
        h.dispatch_key_tokens("escape escape");
        open(&mut h, "one");
        h.read_shell(|s, _| assert_eq!(s.feedback.as_ref().unwrap().notes.len(), 1));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn review_isolates_input_and_persists_only_saved_notes() {
        let dir = test_dir("review-test");
        let mut h = ShellTestHarness::new(Example::default());
        h.update_shell(|s, _| s.feedback = Some(Feedback::new(dir.clone(), "test".into())));
        h.dispatch_key_tokens("f8");
        h.read_shell(|s, _| {
            let book = &s.bounds_book;
            let scroll = book.get("scroll:reading").unwrap();
            let (x, y) = book.get("feedback:intro").unwrap().center();
            assert!(x >= scroll.x && x <= scroll.right() && y >= scroll.y && y <= scroll.bottom());
            assert_eq!(
                book.feedback_target(x, y).as_deref(),
                Some("feedback:intro")
            );
            assert!(!book.point_in_clip("feedback:intro", x, scroll.y - 5.));
        });
        for id in ["button", "feedback:intro"] {
            let (x, y) = h.read_shell(|s, _| s.bounds_book.get(id).unwrap().center());
            h.cx.simulate_click(point(px(x), px(y)), Modifiers::default());
            h.run_frame();
            h.read_shell(|s, _| {
                assert_eq!(s.app.activations, 0);
                let draft = s
                    .feedback
                    .as_ref()
                    .unwrap()
                    .draft
                    .as_ref()
                    .expect("click opens editor");
                assert_eq!(draft.note.target.as_deref(), Some(id));
                assert_eq!(draft.note.place.region_target, id == "feedback:intro");
            });
            if id == "button" {
                h.dispatch_key_tokens("q escape");
                assert!(!dir.exists());
            }
        }
        h.dispatch_key_tokens("enter");
        assert!(!dir.exists());
        h.dispatch_key_tokens("a space q shift-enter b enter escape f8");
        h.read_shell(|s, _| {
            let notes = &s.feedback.as_ref().unwrap().notes;
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].text, "a q\nb");
            assert_eq!(notes[0].target.as_deref(), Some("feedback:intro"));
            assert!(notes[0].place.region_target);
            let db = rusqlite::Connection::open(dir.join("feedback.db")).unwrap();
            db.execute("UPDATE note SET resolved_at = 'now'", [])
                .unwrap();
        });
        h.dispatch_key_tokens("r escape enter");
        h.read_shell(|s, _| {
            assert!(s.feedback.as_ref().unwrap().notes.is_empty());
            assert_eq!(s.app.activations, 1);
        });
        h.assert_invariants("review exit");
        fs::remove_dir_all(dir).unwrap();
    }
}
