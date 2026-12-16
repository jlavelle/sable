use gpui::{
    ClipboardItem, Entity, Image, ImageFormat, Keystroke, Size, TestAppContext, VisualContext as _,
    VisualTestContext, px, size,
};

use sable_core::core::ModalMode;

use crate::{
    driver::parse_key_sequence,
    framework::{ModalApp, ShellObservation},
    modal_shell::ModalShell,
};

/// Headless GPUI test harness for driving any `ModalShell<A>` through real
/// `Window::dispatch_keystroke` and `VisualTestContext::simulate_input`.
pub struct ShellTestHarness<A: ModalApp> {
    pub view: Entity<ModalShell<A>>,
    pub cx: VisualTestContext,
}

impl<A: ModalApp> ShellTestHarness<A> {
    pub fn new(app: A) -> Self {
        Self::with_size(app, size(px(1440.0), px(900.0)))
    }

    pub fn with_size(app: A, window_size: Size<gpui::Pixels>) -> Self {
        let mut base = TestAppContext::single();
        base.update(crate::theme::init);
        let win = base.open_window(window_size, |window, cx| {
            ModalShell::new(app, Some(window), cx)
        });
        let view = win.entity(&base).expect("ModalShell root view");
        let cx = VisualTestContext::from_window(win.into(), &base);
        cx.run_until_parked();
        Self { view, cx }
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

    pub fn simulate_input(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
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

    pub fn set_window_active(&mut self, active: bool) {
        self.update_shell(|s, _| s.set_window_active(active));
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

/// Reusable generic law-verification gate for ANY `ModalApp + Default`.
/// Callable from plain `#[test]` in zero-`gpui` application crates.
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

    // 1. Audit every declared screen: focus ownership, epoch BoundsBook, yank audit.
    for idx in 1..=screen_count.min(9) {
        suspend_capture(&mut h);
        h.keystrokes(&format!("space {idx}"));
        h.assert_invariants(&format!("screen-{idx}-visit"));
        let audit = h.read_shell(|s, _| s.yank_audit_violations());
        assert!(
            audit.is_empty(),
            "yank audit failed on screen {idx}: {audit:?}"
        );
    }
    suspend_capture(&mut h);
    h.keystrokes("space 1");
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
    h.keystrokes("l h j k tab = escape");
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
        h.keystrokes("escape escape escape space 1");
        h.assert_invariants(&format!("fuzz-seed-{seed:x}-reset"));
        for step in 0..100 {
            let obs_before = h.observe();
            if obs_before.mode_kind == "Hint" {
                if let Some((_tid, lbl)) = obs_before.active_hints.iter().next() {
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
