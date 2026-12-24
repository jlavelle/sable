//! Opt-in review layer. The app never sees review keystrokes, draft text or clicks.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Scope {
    screen: String,
    view: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    overlay: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Note {
    id: String,
    app: String,
    #[serde(flatten)]
    scope: Scope,
    theme: String,
    target: Option<String>,
    // Older notes used the same key for a region and a control.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    region_target: bool,
    position: [f32; 2],
    viewport: [f32; 2],
    relative: Option<[f32; 2]>,
    scroll: BTreeMap<String, f32>,
    text: String,
}

impl Note {
    /// Keep the original point for reproduction. Draw both kinds of pins
    /// at the current position of the target, including its scroll clip.
    fn pin(&self, book: &BoundsBook) -> Option<[f32; 2]> {
        let (Some(id), Some([u, v])) = (&self.target, self.relative) else {
            let [x, y] = self.position;
            let vp = book.viewport();
            return (x >= 0. && y >= 0. && x < vp.w && y < vp.h).then_some(self.position);
        };
        let region = if self.region_target {
            book.painted_region(id)?
        } else {
            book.painted_target(id)?
        };
        let r = region.bounds;
        let [x, y] = [r.x + r.w * u, r.y + r.h * v];
        let clip = region.clip?;
        (x >= clip.x && y >= clip.y && x < clip.right() && y < clip.bottom()).then_some([x, y])
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let tmp = dir.join(format!(".{}.tmp", self.id));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = (|| {
            serde_json::to_writer_pretty(&mut file, self)?;
            file.sync_all()?;
            fs::rename(&tmp, dir.join(format!("{}.json", self.id)))
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

struct Draft {
    // The example launcher takes the same lock before replacing the window.
    _guard: Option<File>,
    note: Note,
    input: Entity<VimInputState>,
    panel_at_top: bool,
}

pub(super) struct Feedback {
    dir: PathBuf,
    app: String,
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
            dir,
            app,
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
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "json")
                || path.with_extension("resolved").exists()
            {
                continue;
            }
            if let Ok(file) = File::open(path)
                && let Ok(note) = serde_json::from_reader::<_, Note>(file)
                && note.app == self.app
                && note.scope == self.scope
            {
                self.notes.push(note);
            }
        }
        self.notes.sort_by(|a, b| a.id.cmp(&b.id));
    }

    fn watching(&self) -> bool {
        File::open(self.dir.join(".watch"))
            .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    }
}

impl<A: ModalApp> ModalShell<A> {
    fn feedback_scope(&self) -> Scope {
        Scope {
            screen: self.current_screen_spec().slug.to_owned(),
            view: self.app.feedback_view().to_owned(),
            overlay: self
                .overlays
                .top()
                .map(|frame| frame.id.as_str().to_owned()),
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
        let relative = target
            .as_ref()
            .and_then(|id| {
                if region_target {
                    self.bounds_book.painted_region(id).map(|r| r.bounds)
                } else {
                    self.bounds_book.get(id)
                }
            })
            .map(|r| [(x - r.x) / r.w, (y - r.y) / r.h]);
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
                theme: cx.theme().name.to_string(),
                target,
                region_target,
                position: [x, y],
                viewport: [vp.w, vp.h],
                relative,
                scroll,
                text: String::new(),
            },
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
        } else if let Err(err) = draft.note.save(&f.dir) {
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

    #[derive(Default)]
    struct Example {
        activations: usize,
        extra: Option<String>,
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
                assert_eq!(note.position, [x, y]);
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
            assert_eq!(note.position, [x, y]);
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
                note.position,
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
            let path = dir.join(format!("{}.json", f.notes[0].id));
            let saved: Note = serde_json::from_reader(File::open(path).unwrap()).unwrap();
            assert_eq!(saved.text, format!("{text}\n{}", "x".repeat(240)));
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
                assert_eq!(draft.note.region_target, id == "feedback:intro");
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
            assert!(notes[0].region_target);
            fs::write(dir.join(format!("{}.resolved", notes[0].id)), "").unwrap();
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
