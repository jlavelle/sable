use crate::scale::px;
use gpui::{
    ClipboardItem, Entity, Image, ImageFormat, Keystroke, Size, TestAppContext, VisualContext as _,
    VisualTestContext, size,
};

use sable_core::core::{ModalMode, Rect2D};

use crate::{
    driver::parse_key_sequence,
    framework::{ModalApp, ShellObservation},
    modal_shell::ModalShell,
};

/// `SABLE_TEST_ZOOM=2` draws every test at twice the size in a window twice as
/// large. Logical sizes are the same, so a test fails only where the framework
/// mixes them with pixels on screen.
fn suite_zoom() -> f32 {
    std::env::var("SABLE_TEST_ZOOM").map_or(1., |zoom| {
        zoom.parse().expect("SABLE_TEST_ZOOM is a number")
    })
}

fn window(width: f32, height: f32) -> Size<gpui::Pixels> {
    size(gpui::px(width), gpui::px(height)).map(|side| side * suite_zoom())
}

/// Headless GPUI test harness for driving any `ModalShell<A>` through real
/// `Window::dispatch_keystroke` and `VisualTestContext::simulate_input`.
///
/// Subscriptions are listed but not started, so a slow machine cannot change
/// the order of events. Send a reply with [`Self::dispatch_app_msg`], or call
/// [`Self::run_workers`].
pub struct ShellTestHarness<A: ModalApp> {
    pub view: Entity<ModalShell<A>>,
    pub cx: VisualTestContext,
}

impl<A: ModalApp> ShellTestHarness<A> {
    pub fn new(app: A) -> Self {
        Self::with_viewport(app, 1440., 900.)
    }

    /// Accepts an existing GPUI size. Application tests can pass logical pixels
    /// directly to [`Self::with_viewport`].
    pub fn with_size(app: A, window_size: Size<gpui::Pixels>) -> Self {
        let mut base = TestAppContext::single();
        base.update(crate::theme::init);
        crate::scale::reset(suite_zoom());
        let window_size = window_size.map(|side| side * suite_zoom());
        let win = base.open_window(window_size, |window, cx| {
            ModalShell::with_held_workers(app, window, cx)
        });
        let view = win.entity(&base).expect("ModalShell root view");
        let cx = VisualTestContext::from_window(win.into(), &base);
        cx.run_until_parked();
        Self { view, cx }
    }

    /// Start at the requested logical width and height, such as 400 by 520.
    /// Use [`Self::resize`] to test reflow with the same focus, draft or selection.
    pub fn with_viewport(app: A, width: f32, height: f32) -> Self {
        Self::with_size(app, size(gpui::px(width), gpui::px(height)))
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.cx.simulate_resize(window(width, height));
        self.run_frame();
    }

    pub fn set_display_scale(&mut self, scale: f32) {
        self.cx.simulate_scale_factor_change(scale);
        self.run_frame();
    }

    /// Zoom to `percent` as the user does with Ctrl+plus, in the same window.
    /// Positions and measurements stay in logical pixels, so a window of
    /// 1280 by 1040 at 200% measures 640 by 520.
    pub fn set_zoom(&mut self, percent: u16) {
        self.view
            .update(&mut self.cx, |shell, cx| shell.zoom_to(percent, cx));
        self.run_frame();
    }

    pub fn advance_time(&mut self, duration: std::time::Duration) {
        self.cx.cx.executor().advance_clock(duration);
        self.run_frame();
    }

    /// Start the real worker threads and deliver what they send. They follow
    /// the system clock, which [`Self::advance_time`] does not move.
    pub fn run_workers(&mut self) {
        self.view
            .update(&mut self.cx, |shell, cx| shell.run_workers(cx));
        self.run_frame();
    }

    pub fn run_frame(&mut self) {
        self.cx.run_until_parked();
    }

    pub fn keystrokes(&mut self, seq: &str) {
        self.cx.simulate_keystrokes(seq);
        self.cx.run_until_parked();
    }

    pub fn dispatch_key_tokens(&mut self, seq: &str) {
        let strokes =
            parse_key_sequence(seq).unwrap_or_else(|e| panic!("invalid key sequence `{seq}`: {e}"));
        for ks in strokes {
            self.dispatch_keystroke(ks);
        }
    }

    pub fn dispatch_keystroke(&mut self, ks: Keystroke) {
        let win = self.cx.window_handle();
        self.cx.cx.dispatch_keystroke(win, ks);
        self.cx.run_until_parked();
    }

    /// Press keys faster than the window draws. Each of them acts on what the
    /// last frame showed.
    pub fn dispatch_keys_in_one_frame(&mut self, seq: &str) {
        let strokes =
            parse_key_sequence(seq).unwrap_or_else(|e| panic!("invalid key sequence `{seq}`: {e}"));
        self.view.clone().update_in(&mut self.cx, |shell, win, cx| {
            for keystroke in strokes {
                let event = gpui::KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                };
                shell.on_key_down(&event, win, cx);
            }
        });
        self.run_frame();
    }

    /// Deliver one native key-repeat event, as distinct from a second keypress.
    pub fn repeat_key(&mut self, token: &str) {
        let mut strokes = parse_key_sequence(token).expect("valid key token");
        assert_eq!(strokes.len(), 1, "repeat_key needs exactly one key");
        self.cx.simulate_event(gpui::KeyDownEvent {
            keystroke: strokes.remove(0),
            is_held: true,
            prefer_character_input: false,
        });
        self.run_frame();
    }

    /// Click a point expressed in logical window pixels.
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.cx
            .simulate_click(gpui::point(px(x), px(y)), gpui::Modifiers::default());
        self.run_frame();
    }

    /// Press and release before the next frame, as a fast click on a busy
    /// machine does. The release still sees the layout from before the press.
    pub fn quick_click_at(&mut self, x: f32, y: f32) {
        let position = gpui::point(px(x), px(y));
        let button = gpui::MouseButton::Left;
        self.cx.update(|window, cx| {
            let down = gpui::MouseDownEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            };
            let up = gpui::MouseUpEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            };
            window.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
            window.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
        });
        self.run_frame();
    }

    /// Send a single native double-click gesture, repainting after the
    /// first click. Unlike two independent `click_at` calls the second
    /// press carries a click count of two, even if the target disappears.
    pub fn double_click_at(&mut self, x: f32, y: f32) {
        self.click_at(x, y);
        self.repeat_click_at(x, y);
    }

    /// The digit belongs to the app when its screen has no tab.
    fn open_screen(&mut self, number: usize) {
        if self.read_shell(|shell, _| shell.has_tabs()) {
            self.keystrokes(&format!("space {number}"));
        }
    }

    /// Second press and release of a double click. Call after `click_at`
    /// to deliver an intervening update, such as a background reply.
    pub fn repeat_click_at(&mut self, x: f32, y: f32) {
        self.press(x, y, 2);
        self.release(x, y, 2);
    }

    /// Start a left click. Deliver an update or resize before `release_at`
    /// to check what happens when the target changes underneath a press.
    pub fn press_at(&mut self, x: f32, y: f32) {
        self.press(x, y, 1);
    }

    /// Move the pointer with the left button held, after [Self::press_at].
    pub fn drag_to(&mut self, x: f32, y: f32) {
        let position = gpui::point(px(x), px(y));
        let button = gpui::MouseButton::Left;
        self.cx
            .simulate_mouse_move(position, button, gpui::Modifiers::default());
        self.run_frame();
    }

    /// Finish the click begun with [Self::press_at].
    pub fn release_at(&mut self, x: f32, y: f32) {
        self.release(x, y, 1);
    }

    fn press(&mut self, x: f32, y: f32, click_count: usize) {
        self.cx.simulate_event(gpui::MouseDownEvent {
            position: gpui::point(px(x), px(y)),
            button: gpui::MouseButton::Left,
            modifiers: gpui::Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        self.run_frame();
    }

    fn release(&mut self, x: f32, y: f32, click_count: usize) {
        self.cx.simulate_event(gpui::MouseUpEvent {
            position: gpui::point(px(x), px(y)),
            button: gpui::MouseButton::Left,
            modifiers: gpui::Modifiers::default(),
            click_count,
        });
        self.run_frame();
    }

    /// Send a wheel or touchpad delta, in logical pixels, at a window position.
    pub fn scroll_at(&mut self, x: f32, y: f32, dx: f32, dy: f32) {
        let position = gpui::point(px(x), px(y));
        self.cx
            .simulate_mouse_move(position, None, gpui::Modifiers::default());
        self.cx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(dx), px(dy))),
            modifiers: Default::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        self.run_frame();
    }

    /// Whether a control is mounted on the active layer, including offscreen
    /// rows. Use [Self::assert_target_visible] to require a fit inside its clip.
    /// The focused control. All rows of a table give the same answer.
    fn focused_stop(&mut self) -> String {
        self.read_shell(|s, _| s.focused_stop_id())
    }

    /// Whether the open field shows the line with its caret, and the window shows
    /// the field.
    pub fn caret_in_view(&mut self) -> bool {
        self.read_shell(|s, cx| {
            s.active_vim_entity()
                .is_some_and(|field| field.read(cx).caret_in_view())
                && s.bounds_book.is_visible(&s.focused_id)
        })
    }

    pub fn has_target(&mut self, id: &str) -> bool {
        self.read_shell(|shell, _| shell.locate(id).is_some())
    }

    /// Label registered by the active control. Use this for actions that
    /// change wording while keeping an ID, such as Fix, Save and Retry.
    /// Check [Self::assert_target_visible] separately for clipping.
    #[track_caller]
    pub fn target_label(&mut self, id: &str) -> String {
        self.read_shell(|shell, _| {
            shell
                .active_controls()
                .find(|c| c.id.as_str() == id)
                .map(|c| c.label.clone())
        })
        .unwrap_or_else(|| panic!("missing control {id:?} on the active layer"))
    }

    /// Bounds of an active-layer control in the current frame, even when clipped.
    /// For an on-screen action use [Self::assert_target_visible].
    #[track_caller]
    pub fn target_bounds(&mut self, id: &str) -> Rect2D {
        self.bounds(id, false, false)
    }

    /// Assert that an active-layer control fits inside the viewport and its clips.
    /// Returns its bounds for use with pointer and geometry checks.
    #[track_caller]
    pub fn assert_target_visible(&mut self, id: &str) -> Rect2D {
        self.bounds(id, false, true)
    }

    /// Assert that the active dialog or picker fits in the window.
    #[track_caller]
    pub fn assert_overlay_visible(&mut self) -> Rect2D {
        let obs = self.observe();
        assert!(
            !obs.overlay_stack.is_empty(),
            "no active overlay on {}",
            obs.screen_id
        );
        let panel = self
            .read_shell(|s, _| s.bounds_book.measurement("region:overlay"))
            .expect("missing overlay bounds in the current frame");
        assert!(
            panel.fully_visible,
            "overlay {:?} has bounds {:?} outside {:?}",
            obs.overlay_stack, panel.bounds, panel.clip
        );
        panel.bounds
    }

    /// Logical selectable text inside a mounted `ui.region`. For example,
    /// compare a preview to an expected string before leaving Insert. This
    /// includes offscreen text. Check [Self::assert_region_visible] separately.
    #[track_caller]
    pub fn region_text(&mut self, name: &str) -> String {
        self.read_shell(|s, _| s.bounds_book.text.region_text(name))
            .unwrap_or_else(|| {
                panic!(
                    "missing region {name:?}. Name the preview with ui.region on the active layer."
                )
            })
    }

    /// The keys after Space and their labels, as `?` lists them.
    pub fn leader_help(&mut self) -> Vec<(String, String)> {
        self.read_shell(|s, _| s.leader_help())
    }

    /// The placeholder that a field shows now, if it shows one.
    pub fn placeholder(&mut self, id: &str) -> Option<String> {
        self.read_shell(|s, cx| s.shown_placeholder(id, cx))
    }

    pub fn window_title(&mut self) -> Option<String> {
        self.cx.window_title()
    }

    /// All selectable text in the current frame, including any open dialog.
    /// For the rest, use [Self::overlay_heading] and [Self::target_label].
    /// Compare a whole screen or dialog once to catch a wrong name, time or
    /// count that no narrower assertion mentions.
    pub fn screen_text(&mut self) -> String {
        self.read_shell(|s, _| s.bounds_book.text.screen_text())
    }

    /// The first full line in view of a scroll area, as its place in the text of
    /// the page. A test can check that a change leaves the reader on that line.
    pub fn top_line(&mut self, area: &str) -> std::ops::Range<usize> {
        self.read_shell(|s, _| s.bounds_book.text.top_line(area))
            .unwrap_or_else(|| panic!("no text in the scroll area {area:?}"))
    }

    /// Title and any subtitle line of the open dialog, or an empty string.
    pub fn overlay_heading(&mut self) -> String {
        self.read_shell(|s, _| s.overlay_heading())
            .unwrap_or_default()
    }

    /// Check an entire short result by its `ui.region` name. Returns its
    /// measured bounds. For a long document name the first useful line.
    #[track_caller]
    pub fn assert_region_visible(&mut self, name: &str) -> Rect2D {
        self.bounds(name, true, true)
    }

    #[track_caller]
    fn bounds(&mut self, name: &str, region: bool, check_fit: bool) -> Rect2D {
        let key = if region {
            format!("feedback:{name}")
        } else {
            name.to_owned()
        };
        let kind = if region { "region" } else { "control" };
        let Some(measured) = self.read_shell(|shell, _| {
            if region {
                shell.bounds_book.named_region(&key)
            } else if shell.locate(&key).is_some() {
                shell.bounds_book.measurement(&key)
            } else {
                None
            }
        }) else {
            let obs = self.observe();
            let available: Vec<_> = if region {
                obs.regions.keys().take(8).collect()
            } else {
                obs.visible_targets.iter().take(8).collect()
            };
            panic!(
                "missing {kind} {name:?} in current frame on {} (overlays {:?}). Check the ID and active layer. Available {kind} IDs include {available:?}",
                obs.screen_id, obs.overlay_stack
            );
        };
        assert!(
            !check_fit || measured.fully_visible,
            "{kind} {name:?} has bounds {:?} outside {:?}. Reveal it before acting or measure a smaller result.",
            measured.bounds,
            measured.clip
        );
        measured.bounds
    }

    /// Click the center of a fully visible control. To exercise a clipped
    /// control deliberately, use [Self::target_bounds] and [Self::click_at].
    #[track_caller]
    pub fn click_target(&mut self, id: &str) {
        let (x, y) = self.assert_target_visible(id).center();
        self.click_at(x, y);
    }

    /// Send text to the current input handler. On a focused Vim field with
    /// default bindings, `dispatch_key_tokens("enter i")` enters Insert.
    /// Check `observe().mode_badge == "INSERT"` first. Vim Normal can consume
    /// the first character as a command even while `mode_kind` is `VimEdit`.
    pub fn simulate_input(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// Update the active field's IME preedit. The selection is relative to
    /// `text` in UTF-16 code units, as in GPUI's text input handler.
    pub fn compose_text(&mut self, text: &str, selection: Option<std::ops::Range<usize>>) {
        use gpui::EntityInputHandler as _;
        let field = self.active_editor();
        self.cx.update(|win, cx| {
            field.update(cx, |st, cx| {
                st.replace_and_mark_text_in_range(None, text, selection, win, cx)
            })
        });
        self.run_frame();
    }

    /// Commit one platform input transaction, replacing an active preedit.
    pub fn commit_text(&mut self, text: &str) {
        use gpui::EntityInputHandler as _;
        let field = self.active_editor();
        self.cx.update(|win, cx| {
            field.update(cx, |st, cx| st.replace_text_in_range(None, text, win, cx))
        });
        self.run_frame();
    }

    fn active_editor(&mut self) -> Entity<crate::vim_input::VimInputState> {
        self.read_shell(|shell, cx| {
            shell
                .active_vim_entity()
                .filter(|e| {
                    e.read(cx).is_active_edit()
                        && e.read(cx).submode() == sable_core::core::EmbeddedVimSubmode::Insert
                })
                .expect("enter Insert on a Vim field before simulating composition")
        })
    }

    pub fn observe(&mut self) -> ShellObservation {
        let view = self.view.clone();
        self.cx
            .update(|win, cx| view.read(cx).observe(Some(win), cx))
    }

    pub fn check_invariants(&mut self) -> Result<(), Vec<String>> {
        let view = self.view.clone();
        self.cx
            .update(|win, cx| view.read(cx).check_invariants(Some(win), cx))
    }

    pub fn assert_invariants(&mut self, context: &str) {
        if let Err(errs) = self.check_invariants() {
            let obs = self.observe();
            panic!(
                "sable invariant violation ({context}): {errs:?}\nmode={} screen={} focused={} overlays={:?}",
                obs.mode_kind, obs.screen_id, obs.focused_id, obs.overlay_stack
            );
        }
    }

    pub fn hint_keys_for(&mut self, target_id: &str) -> Option<String> {
        let obs = self.observe();
        obs.active_hints.get(target_id).map(|label| {
            label
                .chars()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    /// Inspect the underlying model, including values omitted from `observe`.
    pub fn read_app<R>(&mut self, read: impl FnOnce(&A) -> R) -> R {
        self.read_shell(|shell, _| read(shell.app()))
    }

    /// Deliver a worker message and paint its effects. Use input events for
    /// user actions so routing and focus still get exercised.
    pub fn dispatch_app_msg(&mut self, msg: A::Msg) {
        self.update_shell(|shell, cx| shell.deliver_app_msg(msg, cx));
        self.run_frame();
    }

    pub fn read_shell<R>(&mut self, f: impl FnOnce(&ModalShell<A>, &gpui::App) -> R) -> R {
        let view = self.view.clone();
        self.cx.update(|_, cx| f(view.read(cx), cx))
    }

    pub fn update_shell<R>(
        &mut self,
        f: impl FnOnce(&mut ModalShell<A>, &mut gpui::Context<ModalShell<A>>) -> R,
    ) -> R {
        let view = self.view.clone();
        self.cx.update(|_, cx| view.update(cx, f))
    }

    pub fn opened_urls(&mut self) -> Vec<String> {
        self.read_shell(|s, _| s.opened_urls().to_vec())
    }

    /// Bring the window to the front, or leave it for another application.
    pub fn set_window_active(&mut self, active: bool) {
        if active {
            self.cx.update(|window, _| window.activate_window());
        } else {
            self.cx.deactivate_window();
        }
        self.run_frame();
    }

    pub fn clipboard_text(&mut self) -> Option<String> {
        self.cx
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }

    /// Seed the test window's clipboard for a real paste key sequence.
    pub fn write_clipboard_text(&mut self, text: impl Into<String>) {
        self.cx
            .update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
    }

    pub fn write_clipboard_image(&mut self, mime: &str, bytes: Vec<u8>) {
        let format = match mime {
            "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
            "image/webp" => ImageFormat::Webp,
            "image/gif" => ImageFormat::Gif,
            "image/svg+xml" => ImageFormat::Svg,
            "image/bmp" => ImageFormat::Bmp,
            "image/tiff" => ImageFormat::Tiff,
            _ => ImageFormat::Png,
        };
        let item = ClipboardItem::new_image(&Image::from_bytes(format, bytes));
        self.cx.update(|_, cx| cx.write_to_clipboard(item));
    }
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        let idx = (self.next_u64() as usize) % slice.len();
        &slice[idx]
    }
}

/// Lay out every row of the tables on this thread, however long they are, to
/// compare a long table with one that leaves nothing out.
pub fn draw_all_rows(on: bool) {
    crate::row_window::DRAWS_ALL.set(on);
}

/// Runs every app command, on `,` and on Space, on every numbered screen at one
/// window size and tabs once through what it shows. Fails on a broken
/// invariant or when focus lands on a control that is not in full view. Run it
/// at the smallest and largest supported sizes. Text is wider or narrower here
/// than on screen, so check a tight label natively before changing it.
pub fn verify_local_commands<A: ModalApp + Default>(width: f32, height: f32) {
    let open = |screen: usize| {
        let mut h = ShellTestHarness::with_viewport(A::default(), width, height);
        if screen > 1 {
            h.keystrokes(&format!("space {screen}"));
        }
        if h.observe().mode_kind == "Capture" {
            h.keystrokes("escape");
        }
        h
    };
    let screens = open(1).read_shell(|s, _| s.app().screens().len()).min(9);
    for screen in 1..=screens {
        let mut h = open(screen);
        h.keystrokes(",");
        let commands = h.observe().local_commands.unwrap_or_default();
        let everywhere = h.read_app(|app| app.leader_keymap().into_entries());
        let commands = commands
            .into_keys()
            .map(|key| format!(", {key}"))
            .chain(everywhere.into_iter().map(|b| format!("space {}", b.keys)));
        for keys in commands {
            let at = format!("screen {screen}, command {keys}, {width}x{height}");
            let mut h = open(screen);
            h.keystrokes(&keys);
            let mut seen = std::collections::BTreeSet::new();
            loop {
                h.assert_invariants(&at);
                let id = h.observe().focused_id;
                if !seen.insert(id.clone()) {
                    break;
                }
                if !id.is_empty() && h.has_target(&id) {
                    h.assert_target_visible(&id);
                }
                h.keystrokes("tab");
            }
        }
    }
}

/// Zooms each numbered screen to 200% in a tall and in a wide window. Fails when
/// the movement keys cannot reach a control, or when one is not in full view on
/// its turn. Rows of a table count as one stop, from which `w` has to reach the
/// controls in a row.
pub fn verify_zoomed<A: ModalApp + Default>() {
    let screens = ShellTestHarness::new(A::default())
        .read_shell(|s, _| s.app().screens().len())
        .min(9);
    for (width, height) in [(800., 1040.), (1280., 720.)] {
        for screen in 1..=screens {
            let at = format!("screen {screen}, {width}x{height} at 200%");
            let mut h = ShellTestHarness::with_viewport(A::default(), width, height);
            h.open_screen(screen);
            if h.observe().mode_kind == "Capture" {
                h.keystrokes("escape");
            }
            for _ in 0..10 {
                h.dispatch_key_tokens("ctrl-+");
            }
            assert_eq!(h.observe().zoom_percent, 200, "{at}");
            let mut seen = std::collections::BTreeSet::new();
            let mut next = vec![h.focused_stop()];
            while let Some(id) = next.pop() {
                if id.is_empty() || !seen.insert(id.clone()) {
                    continue;
                }
                for key in [
                    "j", "k", "h", "l", "tab", "ctrl-j", "ctrl-k", "ctrl-h", "ctrl-l",
                ] {
                    h.view
                        .update(&mut h.cx, |shell, cx| shell.focus_stop_at(&id, cx));
                    h.run_frame();
                    let drawn = h.observe().focused_id;
                    if h.has_target(&drawn) {
                        h.assert_target_visible(&drawn);
                    }
                    h.dispatch_key_tokens(key);
                    h.assert_invariants(&at);
                    next.push(h.focused_stop());
                }
            }
            let missed: Vec<String> = h.read_shell(|s, _| {
                s.control_stops()
                    .filter(|id| !seen.contains(*id))
                    .map(str::to_owned)
                    .collect()
            });
            assert!(missed.is_empty(), "{at}: no key reaches {missed:?}");
            let inner: Vec<_> = h.read_shell(|s, _| s.controls_in_rows().collect());
            for (row, id) in &inner {
                h.view
                    .update(&mut h.cx, |shell, cx| shell.focus_stop_at(row, cx));
                h.run_frame();
                for _ in 0..inner.len() {
                    if h.observe().focused_id == *id {
                        break;
                    }
                    h.dispatch_key_tokens("w");
                }
                assert_eq!(h.observe().focused_id, *id, "{at}: w does not reach it");
                h.assert_target_visible(id);
            }
        }
    }
}

/// Audit the first nine screen shortcuts and exercise the shell with seeded input.
/// Use a deterministic default with fake I/O. For an application workflow, also
/// check the affected record and side effects with [`ShellTestHarness`].
pub fn verify_app_laws<A: ModalApp + Default>() {
    let mut h = ShellTestHarness::new(A::default());
    h.assert_invariants("boot");

    let screen_count = h.read_shell(|s, _| s.app().screens().len());
    assert!(
        screen_count >= 1,
        "ModalApp::screens() must declare at least one screen"
    );

    let suspend_capture = |h: &mut ShellTestHarness<A>| {
        if h.observe().mode_kind == "Capture" {
            h.keystrokes("escape");
        }
    };

    // 1. Check focus, current bounds and yank policy on screens reachable by number.
    for idx in 1..=screen_count.min(9) {
        suspend_capture(&mut h);
        h.open_screen(idx);
        h.assert_invariants(&format!("screen-{idx}-visit"));
        let audit = h.read_shell(|s, _| s.yank_audit_violations());
        assert!(
            audit.is_empty(),
            "yank audit failed on screen {idx}: {audit:?}"
        );
    }
    suspend_capture(&mut h);
    h.open_screen(1);
    h.assert_invariants("return-screen-1");
    suspend_capture(&mut h);

    // 2. Overlay isolation & exact focus restoration (Help + Command Palette).
    let before_obs = h.observe();
    let before_focus = before_obs.focused_id.clone();
    let before_sels = before_obs.selection_counts.clone();
    h.keystrokes("?");
    h.assert_invariants("help-open");
    assert!(
        !h.observe().overlay_stack.is_empty(),
        "`?` must open Help overlay"
    );
    // Attempt background mutations inside overlay: x, d d, j, k
    h.keystrokes("x d d j k");
    h.assert_invariants("help-isolated-keys");
    assert_eq!(
        h.observe().selection_counts,
        before_sels,
        "keys inside Help overlay leaked to background selection"
    );
    h.keystrokes("escape");
    h.assert_invariants("help-close");
    assert!(
        h.observe().overlay_stack.is_empty(),
        "Esc must close Help overlay"
    );
    assert_eq!(
        h.observe().focused_id,
        before_focus,
        "Esc from Help overlay must restore exact pre-overlay focused_id"
    );

    // Command Palette open -> isolate -> Esc restore
    h.keystrokes("space space");
    h.assert_invariants("palette-open");
    assert!(
        !h.observe().overlay_stack.is_empty(),
        "SPC SPC must open Command Palette"
    );
    h.keystrokes("x escape");
    h.assert_invariants("palette-close");
    assert_eq!(
        h.observe().focused_id,
        before_focus,
        "Esc from Command Palette must restore exact pre-overlay focused_id"
    );

    // 3. Dedicated RESIZE mode entry, axis adjustments, equalize, and Esc exit.
    h.keystrokes("space w r");
    h.assert_invariants("resize-enter");
    if h.observe().mode_kind == "Resize" {
        h.keystrokes("l h j k tab = escape");
    } else {
        assert!(
            h.read_shell(|s, _| s.visible_split_slots().is_empty() || s.maximized),
            "a visible split must enter resize mode"
        );
    }
    h.assert_invariants("resize-exit");
    let after_resize = h.observe();
    let has_capture = h.read_shell(|s, _| s.app().capture(s.screen).is_some());
    let expected_mode = if has_capture && !after_resize.capture_suspended {
        ModalMode::Capture
    } else {
        ModalMode::quiescent()
    };
    assert_eq!(
        h.read_shell(|s, _| s.mode.clone()),
        expected_mode,
        "Esc must exit RESIZE mode back to expected rest mode"
    );

    // 4. Real Window::dispatch_keystroke fuzzing across 3 deterministic seeds (100 steps each).
    let pool: &[&str] = &[
        "j",
        "k",
        "h",
        "l",
        "g g",
        "shift-g",
        "ctrl-+",
        "ctrl--",
        "x",
        "shift-v",
        "enter",
        "y y",
        "f",
        "/",
        ":",
        "?",
        "space space",
        "space w r",
        "space w =",
        "escape",
        "tab",
        "space 1",
        "space 2",
        "space 3",
        ",",
        "z z",
        "ctrl-d",
        "ctrl-u",
        "space",
    ];
    for seed in [0x5AB1_E001_u64, 0x5AB1_E002_u64, 0x5AB1_E003_u64] {
        let mut rng = Rng::new(seed);
        h.keystrokes("escape escape escape");
        h.open_screen(1);
        h.assert_invariants(&format!("fuzz-seed-{seed:x}-reset"));
        for step in 0..100 {
            let obs_before = h.observe();
            if obs_before.mode_kind == "Hint" {
                // Map order differs between processes. Seeds must not.
                let mut labels: Vec<_> = obs_before.active_hints.values().collect();
                labels.sort();
                if !labels.is_empty() {
                    let lbl = rng.pick(&labels);
                    let seq = lbl
                        .chars()
                        .map(|c| c.to_string())
                        .collect::<Vec<_>>()
                        .join(" ");
                    h.keystrokes(&seq);
                } else {
                    h.keystrokes("escape");
                }
            } else {
                let tok = *rng.pick(pool);
                h.keystrokes(tok);
            }
            h.assert_invariants(&format!("fuzz-seed-{seed:x}-step-{step}"));
            let obs = h.observe();
            assert!(
                obs.gpui_shell_focused,
                "ModalShell lost GPUI focus at seed {seed:x} step {step}"
            );
        }
        // Escape unwinds any open mode/overlay cleanly.
        h.keystrokes("escape escape escape escape");
        h.assert_invariants(&format!("fuzz-seed-{seed:x}-unwind"));
    }
}
