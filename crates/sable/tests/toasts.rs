#![cfg(feature = "testkit")]
//! Floating toast overlay surface: non-reflowing layout, hold-priority eviction,
//! countdown updates, exact action dispatch, and undisturbed keyboard navigation.

use SableElement as El;
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

#[derive(Default)]
struct App {
    toasts: Vec<ToastCard<Msg>>,
    undone: Vec<String>,
    undo_count: usize,
    nav_hits: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    SetToasts(Vec<ToastCard<Msg>>),
    UndoToast(String),
    UndoKey,
    NavAction,
    Tick(String, f32),
}

impl ModalApp for App {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "main",
            slug: "main",
            title: "Inbox",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }

    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("row-a")
    }

    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }

    fn on_undo(&self) -> Option<Msg> {
        Some(Msg::UndoKey)
    }

    fn toasts(&self) -> Vec<ToastCard<Msg>> {
        self.toasts.clone()
    }

    fn update(&mut self, msg: Msg, _ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::SetToasts(next) => self.toasts = next,
            Msg::UndoToast(id) => {
                self.undone.push(id.clone());
                self.toasts.retain(|t| t.id != id);
            }
            Msg::UndoKey => self.undo_count += 1,
            Msg::NavAction => self.nav_hits += 1,
            Msg::Tick(id, remaining) => {
                for toast in &mut self.toasts {
                    if toast.id == id
                        && let Some(cd) = &mut toast.countdown
                    {
                        cd.remaining_secs = remaining;
                    }
                }
            }
        }
    }

    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        El::padded_fill(El::stack(vec![
            El::text("Messages"),
            ui.action_button("row-a", "First message", None, Msg::NavAction),
            ui.action_button("row-b", "Second message", None, Msg::NavAction),
            ui.action_button("row-c", "Third message", None, Msg::NavAction),
        ]))
    }
}

fn hold(id: &str, msg: &str, remaining: f32, total: f32) -> ToastCard<Msg> {
    ToastCard::new(id, msg)
        .tone(ToastTone::Accent)
        .countdown(remaining, total)
        .action("Undo", Msg::UndoToast(id.to_owned()))
}

fn transient(id: &str, msg: &str, tone: ToastTone) -> ToastCard<Msg> {
    ToastCard::new(id, msg).tone(tone)
}

#[test]
fn toast_overlay_never_reflows_underlying_controls() {
    let mut h = ShellTestHarness::with_viewport(App::default(), 800., 600.);
    let base_a = h.target_bounds("row-a");
    let base_b = h.target_bounds("row-b");
    let base_c = h.target_bounds("row-c");

    for count in [1usize, 3, 4] {
        let cards: Vec<ToastCard<Msg>> = (0..count)
            .map(|i| hold(&format!("h{i}"), &format!("Archived #{i}"), 5.0, 5.0))
            .collect();
        h.dispatch_app_msg(Msg::SetToasts(cards));
        assert_eq!(h.target_bounds("row-a"), base_a, "count={count}");
        assert_eq!(h.target_bounds("row-b"), base_b, "count={count}");
        assert_eq!(h.target_bounds("row-c"), base_c, "count={count}");
        h.assert_invariants(&format!("count={count}"));
    }

    h.dispatch_app_msg(Msg::SetToasts(vec![]));
    assert_eq!(h.target_bounds("row-a"), base_a);
    assert_eq!(h.target_bounds("row-b"), base_b);
    assert_eq!(h.target_bounds("row-c"), base_c);
}

#[test]
fn overflow_evicts_non_holds_first_and_shows_overflow_chip_for_four_holds() {
    let mut h = ShellTestHarness::with_viewport(App::default(), 800., 600.);

    // Mixed: non-holds evicted oldest-first before any hold.
    h.dispatch_app_msg(Msg::SetToasts(vec![
        transient("t0", "Old info", ToastTone::Neutral),
        hold("h1", "Hold one", 5.0, 5.0),
        transient("t1", "Middle warning", ToastTone::Danger),
        hold("h2", "Hold two", 4.0, 5.0),
        transient("t2", "Latest saved", ToastTone::Neutral),
    ]));
    let obs = h.observe();
    assert!(!obs.regions.contains_key("toast:t0"));
    assert!(!obs.regions.contains_key("toast:t1"));
    assert!(obs.regions.contains_key("toast:h1"));
    assert!(obs.regions.contains_key("toast:h2"));
    assert!(obs.regions.contains_key("toast:t2"));
    assert!(!obs.regions.contains_key("toast:overflow"));

    // Four holds: keep newest 3 and show +1 more chip at the top of the stack.
    h.dispatch_app_msg(Msg::SetToasts(vec![
        hold("h1", "Hold one", 5.0, 5.0),
        hold("h2", "Hold two", 4.0, 5.0),
        hold("h3", "Hold three", 3.0, 5.0),
        hold("h4", "Hold four", 2.0, 5.0),
    ]));
    let obs = h.observe();
    assert!(!obs.regions.contains_key("toast:h1"));
    let overflow = obs.regions["toast:overflow"].bounds;
    let b2 = obs.regions["toast:h2"].bounds;
    let b3 = obs.regions["toast:h3"].bounds;
    let b4 = obs.regions["toast:h4"].bounds;
    assert!(overflow.y < b2.y, "overflow chip should sit above cards");
    assert!(b2.y < b3.y && b3.y < b4.y, "newest card closest to bottom");
    assert!(
        b4.bottom() <= obs.viewport[1] - 24.0,
        "stays above status bar"
    );
}

#[test]
fn clicking_toast_action_dispatches_exact_message_without_stealing_focus() {
    let mut h = ShellTestHarness::with_viewport(App::default(), 800., 600.);
    h.dispatch_app_msg(Msg::SetToasts(vec![
        hold("h1", "First hold", 5.0, 5.0),
        hold("h2", "Second hold", 4.0, 5.0),
        hold("h3", "Third hold", 3.0, 5.0),
    ]));

    h.keystrokes("j");
    assert_eq!(h.observe().focused_id, "row-b");

    // Click the middle toast's Undo button.
    let btn = h.observe().regions["toast:action:h2"].bounds;
    let (cx, cy) = btn.center();
    h.click_at(cx, cy);

    assert_eq!(h.read_app(|a| a.undone.clone()), vec!["h2"]);
    assert_eq!(
        h.observe().focused_id,
        "row-b",
        "toast action click must not steal keyboard focus"
    );

    // Keyboard undo and spatial navigation continue working undisturbed.
    h.keystrokes("u");
    assert_eq!(h.read_app(|a| a.undo_count), 1);
    h.keystrokes("k");
    assert_eq!(h.observe().focused_id, "row-a");
}

#[test]
fn countdown_text_updates_and_stack_fits_narrow_and_short_viewports() {
    let mut h = ShellTestHarness::with_viewport(App::default(), 320., 360.);
    h.dispatch_app_msg(Msg::SetToasts(vec![
        hold("h1", "Archived message one", 4.2, 5.0),
        hold("h2", "Archived message two", 2.1, 5.0),
    ]));
    let obs_before = h.observe();
    let p1_before = obs_before.regions["toast:progress:h1"].bounds.w;
    let p2_before = obs_before.regions["toast:progress:h2"].bounds.w;
    assert!(
        p1_before > p2_before,
        "more remaining time should render wider progress bar: {p1_before} vs {p2_before}"
    );

    h.dispatch_app_msg(Msg::Tick("h1".into(), 0.5));
    let obs = h.observe();
    let p1_after = obs.regions["toast:progress:h1"].bounds.w;
    assert!(
        p1_after < p1_before,
        "ticking countdown down should shrink progress bar: {p1_before} -> {p1_after}"
    );
    for name in ["toast:h1", "toast:h2"] {
        let r = obs.regions[name].bounds;
        assert!(r.x >= 0.0, "{name} left bound clipped: {r:?}");
        assert!(
            r.right() <= obs.viewport[0] + 0.5,
            "{name} right bound clipped: {r:?}"
        );
        assert!(r.y >= 0.0, "{name} top bound clipped: {r:?}");
        assert!(
            r.bottom() <= obs.viewport[1] - 24.0 + 0.5,
            "{name} bottom bound clipped: {r:?}"
        );
    }

    // Short viewport: cards never extend past the top edge or into the status bar.
    h.resize(400., 180.);
    h.dispatch_app_msg(Msg::SetToasts(vec![
        hold("h1", "Hold one", 5.0, 5.0),
        hold("h2", "Hold two", 4.0, 5.0),
        hold("h3", "Hold three", 3.0, 5.0),
        hold("h4", "Hold four", 2.0, 5.0),
    ]));
    let obs = h.observe();
    assert!(obs.regions.contains_key("toast:overflow"));
    assert!(obs.regions["toast:h4"].bounds.bottom() <= obs.viewport[1] - 24.0 + 0.5);
    assert!(obs.invariants_ok, "{:?}", obs.invariant_errors);
}
