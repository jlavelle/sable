#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{
    prelude::*,
    testkit::{ShellTestHarness, verify_app_laws, verify_zoomed},
};

/// A window for one document.
struct Page {
    screens: usize,
    has_tab: bool,
    did: Vec<usize>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            screens: 1,
            has_tab: false,
            did: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Level(usize),
    Nothing,
}

impl ModalApp for Page {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        let screens = [("page", "Page"), ("notes", "Notes")];
        let spec = |&(id, title)| ScreenSpec {
            id,
            slug: id,
            title,
            has_sidebar: false,
            default_bottom_open: false,
        };
        screens[..self.screens].iter().map(spec).collect()
    }
    fn has_tab(&self) -> bool {
        self.has_tab
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn leader_keymap(&self) -> LeaderKeymap<Msg> {
        let mut keys = LeaderKeymap::for_app(self);
        if self.screens == 1 && !self.has_tab {
            for (key, label) in [("1", "Fold to parts"), ("9", "Unfold everything")] {
                keys.bind(key, label, Msg::Level(key.parse().unwrap()))
                    .unwrap();
            }
        }
        keys
    }
    fn screen_count(&self, _: Self::Screen) -> Option<usize> {
        Some(12)
    }
    fn toolbar_text(&self) -> Option<String> {
        Some("Saved".into())
    }
    fn update(&mut self, msg: Msg, _: &mut ShellCtx<Self::Screen, Msg>) {
        if let Msg::Level(level) = msg {
            self.did.push(level);
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        El::padded(El::stack(vec![
            ui.action_button("print", "Print", None, Msg::Nothing),
            ui.action_button("share", "Share", None, Msg::Nothing),
        ]))
    }
}

fn page() -> ShellTestHarness<Page> {
    ShellTestHarness::with_viewport(Page::default(), 900., 600.)
}

fn did(h: &mut ShellTestHarness<Page>) -> Vec<usize> {
    h.read_app(|app| app.did.clone())
}

#[test]
fn the_top_bar_has_no_tab() {
    for width in [320., 440., 900.] {
        let mut h = ShellTestHarness::with_viewport(Page::default(), width, 500.);
        assert!(!h.has_target("nav:screen:page"));
        assert_eq!(h.region_text("toolbar"), "Saved");
        h.assert_target_visible("nav:btn:palette");
        h.assert_invariants("one screen");
        h.dispatch_key_tokens("ctrl-k");
        assert_eq!(h.observe().focused_id, "nav:btn:palette");
        h.dispatch_key_tokens("ctrl-j");
        assert_eq!(h.observe().focused_id, "print");
    }
}

#[test]
fn the_digits_after_space_run_the_apps_commands() {
    let mut h = page();
    h.dispatch_key_tokens("space");
    let menu = h.observe().leader_menu.unwrap();
    assert_eq!(menu["1"], "Fold to parts");
    assert_eq!(menu["9"], "Unfold everything");
    assert!(!menu.contains_key("v"), "{menu:?}");
    h.dispatch_key_tokens("1");
    h.dispatch_key_tokens("space 9");
    assert_eq!(did(&mut h), [1, 9]);
    for keys in ["2", "v 1", "tab"] {
        h.dispatch_key_tokens(&format!("space {keys}"));
        assert_eq!(h.observe().status_msg, format!("SPC {keys} is undefined"));
    }
    let help = h.leader_help();
    assert!(help.contains(&("SPC 1".into(), "Fold to parts".into())));
    assert!(help.iter().all(|(_, label)| !label.contains("creen")));
    h.dispatch_key_tokens("space space");
    h.simulate_input("unfold");
    h.dispatch_key_tokens("enter");
    assert_eq!(did(&mut h), [1, 9, 9]);
}

#[test]
fn the_command_line_does_not_offer_the_only_screen() {
    let mut h = page();
    h.dispatch_key_tokens(": p a g e enter");
    assert_eq!(h.observe().status_msg, "Unknown command :page");
}

#[test]
fn digits_stay_with_the_screens_everywhere_else() {
    for (screens, has_tab) in [(1, true), (2, true), (2, false)] {
        let app = Page {
            screens,
            has_tab,
            ..Page::default()
        };
        let error = LeaderKeymap::for_app(&app)
            .bind("1", "Fold to parts", Msg::Nothing)
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "[KEYMAP-RESERVED] `SPC 1` clashes with Sable's `SPC 1` (Switch to Screen 1) \
             — pick other keys"
        );
        let mut h = ShellTestHarness::with_viewport(app, 900., 600.);
        assert!(h.has_target("nav:screen:page"));
        h.dispatch_key_tokens("space v 1");
        assert!(!h.observe().status_msg.contains("undefined"));
        h.dispatch_key_tokens("space 2");
        let screen = if screens == 2 { "notes" } else { "page" };
        assert_eq!(h.observe().screen_id, screen);
    }
    let mut keys = LeaderKeymap::for_app(&Page::default());
    for taken in ["v 1", "w", "m", "tab"] {
        assert!(keys.bind(taken, "Taken", Msg::Nothing).is_err(), "{taken}");
    }
}

/// Fails when a check takes the digit for the way to the first screen.
#[derive(Default)]
struct Strict(Page);

impl ModalApp for Strict {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        self.0.screens()
    }
    fn has_tab(&self) -> bool {
        false
    }
    fn local_keymap(&self, screen: Self::Screen) -> LocalKeymap<Msg> {
        self.0.local_keymap(screen)
    }
    fn leader_keymap(&self) -> LeaderKeymap<Msg> {
        self.0.leader_keymap()
    }
    fn update(&mut self, msg: Msg, _: &mut ShellCtx<Self::Screen, Msg>) {
        assert_ne!(msg, Msg::Level(1));
    }
    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        self.0.view(screen, ui)
    }
}

#[test]
fn the_shared_checks_leave_the_digits_alone() {
    verify_app_laws::<Page>();
    verify_zoomed::<Strict>();
}
