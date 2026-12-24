use super::*;
use sable::testkit::ShellTestHarness;

fn shell(w: f32, h: f32) -> ShellTestHarness<Surfaces> {
    ShellTestHarness::with_viewport(
        Surfaces {
            grouping: true,
            ..Surfaces::default()
        },
        w,
        h,
    )
}

fn check_confirm(h: &mut ShellTestHarness<Surfaces>, control: &str) {
    let obs = h.observe();
    assert_eq!(obs.overlay_stack, ["dispatch"]);
    assert_eq!(obs.focused_id, control);
    assert_eq!(obs.app["board"], 4);
    h.assert_overlay_visible();
    for id in ["confirm:accept", "confirm:cancel"] {
        h.assert_target_visible(id);
    }
    h.assert_invariants("confirmation");
}

#[test]
fn surfaces_obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Surfaces>();
    sable::testkit::verify_local_commands::<Surfaces>(400., 520.);
    sable::testkit::verify_local_commands::<Surfaces>(1440., 840.);
    sable::testkit::verify_zoomed::<Surfaces>();
}

#[test]
fn key_repeat_cannot_confirm_a_change_or_reset_it() {
    let mut h = shell(600., 450.);
    h.dispatch_key_tokens("enter");
    check_confirm(&mut h, "confirm:accept");
    h.repeat_key("enter");
    check_confirm(&mut h, "confirm:accept");
    h.dispatch_key_tokens("enter");
    h.repeat_key("enter");
    let s = h.observe();
    assert!(s.overlay_stack.is_empty());
    assert_eq!(s.app["board"], 8);
    assert_eq!(s.focused_id, "review");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().app["board"], 4);
}

#[test]
fn cancel_by_key_or_click_restores_focus_and_never_updates_the_display() {
    let mut h = shell(1440., 900.);
    h.dispatch_key_tokens("enter");
    for (w, height) in [(600., 450.), (400., 520.), (820., 600.), (1440., 900.)] {
        h.resize(w, height);
        check_confirm(&mut h, "confirm:accept");
        h.dispatch_key_tokens("h");
        check_confirm(&mut h, "confirm:cancel");
        h.dispatch_key_tokens("l");
    }
    h.dispatch_key_tokens("shift-tab");
    check_confirm(&mut h, "confirm:cancel");
    h.dispatch_key_tokens("tab");
    check_confirm(&mut h, "confirm:accept");
    h.dispatch_key_tokens("tab enter");
    assert_eq!(h.observe().app["board"], 4);
    assert_eq!(h.observe().focused_id, "review");
    h.dispatch_key_tokens("enter escape");
    assert_eq!(h.observe().focused_id, "review");
    h.resize(400., 520.);
    h.click_target("group:plain");
    let before = h.observe();
    assert_eq!(before.app["view"], "plain");
    let view_point = h.assert_target_visible("view:anatomy").center();
    let style_point = h.assert_target_visible("group:inset").center();
    h.click_target("review");
    check_confirm(&mut h, "confirm:accept");
    for (x, y) in [view_point, style_point] {
        h.click_at(x, y);
        check_confirm(&mut h, "confirm:accept");
    }
    h.click_target("confirm:cancel");
    assert_eq!(h.observe().focused_id, "review");
    assert_eq!(h.observe().theme, before.theme);
    assert_eq!(h.observe().app, before.app);
    h.click_target("review");
    h.click_target("confirm:accept");
    assert_eq!(h.observe().focused_id, "review");
    assert_eq!(h.observe().app["board"], 8);
    h.assert_invariants("click after cancellation");
}

#[test]
fn grouping_keeps_the_comparison_and_focus_in_place() {
    for (w, height) in [(400., 520.), (600., 450.), (1440., 900.)] {
        let mut h = shell(w, height);
        let geometry = |h: &mut ShellTestHarness<Surfaces>| {
            h.read_shell(|s, _| {
                [
                    "feedback:board",
                    "feedback:dispatch",
                    "feedback:delivery",
                    "review",
                ]
                .map(|id| s.bounds_book.get(id).unwrap())
            })
        };
        let before = geometry(&mut h);
        let view = h.observe().app["view"].clone();
        for _ in 0..3 {
            h.dispatch_key_tokens(", p space t t");
            assert_eq!(geometry(&mut h), before);
            assert_eq!(h.observe().focused_id, "review");
            h.assert_invariants("grouping");
        }
        assert_eq!(h.observe().app["view"], view);
    }
}

#[test]
fn the_inspector_uses_available_space_and_preserves_place_only_on_cancel() {
    let mut h = shell(1440., 900.);
    h.dispatch_key_tokens(", i");
    assert_eq!(h.observe().content_scroll["workspace"].max_offset_px, 0.);
    h.resize(600., 450.);
    h.dispatch_key_tokens("shift-g");
    let bottom = h.observe().content_scroll["workspace"].offset_px;
    assert!(bottom > 0.);
    h.dispatch_key_tokens("enter escape");
    assert_eq!(h.observe().content_scroll["workspace"].offset_px, bottom);
    h.dispatch_key_tokens("enter enter");
    assert_eq!(h.observe().content_scroll["workspace"].offset_px, 0.);
    assert_eq!(h.observe().app["board"], 8);
    h.dispatch_key_tokens("shift-g enter");
    assert_eq!(h.observe().content_scroll["workspace"].offset_px, 0.);
    assert_eq!(h.observe().app["board"], 4);
}

#[test]
fn layers_report_the_color_the_theme_actually_paints() {
    for theme in sable::theme::ThemeSet::builtin().iter() {
        let c = &theme.colors;
        for role in [Pane, Sunken, Deep, Card, Raised] {
            assert!(c.entries().contains(&(role.token(), role.color(c))));
            for ink in [c.fg, c.fg_alt, c.fg_strong] {
                assert!(
                    ink.contrast_on(role.color(c)).unwrap() >= 4.5,
                    "{} {role:?} {ink}",
                    theme.name
                );
            }
        }
    }
}

#[test]
fn anatomy_switches_fills_without_moving_content_and_returns_from_its_overlay() {
    let mut h = ShellTestHarness::new(Surfaces::default());
    for (w, height) in [(1440., 900.), (600., 450.), (400., 520.), (320., 240.)] {
        h.resize(w, height);
        let geometry = |h: &mut ShellTestHarness<Surfaces>| {
            h.read_shell(|s, _| {
                [
                    "feedback:context",
                    "feedback:editor",
                    "feedback:preview",
                    "message",
                    "dialog",
                ]
                .map(|id| s.bounds_book.get(id).unwrap())
            })
        };
        let before = geometry(&mut h);
        h.dispatch_key_tokens(", f");
        assert_eq!(h.observe().app["fills"], false);
        assert_eq!(geometry(&mut h), before);
        h.dispatch_key_tokens(", f enter");
        assert_eq!(h.observe().focused_id, "custom:close");
        let panel = h.assert_overlay_visible();
        let content = h.assert_region_visible("dialog-layers");
        assert!(
            content.bottom() <= panel.bottom(),
            "{content:?} in {panel:?}"
        );
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "dialog");
        h.assert_invariants("return from anatomy");
    }
}

#[test]
fn pointer_clicks_keep_drafts_and_commit_before_the_view_changes() {
    for id in ["fills", "dialog", "view:grouping", "nav:btn:help"] {
        let mut h = ShellTestHarness::with_viewport(Surfaces::default(), 600., 450.);
        h.dispatch_key_tokens("k shift-a");
        h.simulate_input(" · draft");
        h.click_target("message");
        assert_eq!(h.observe().mode_badge, "INSERT", "click in field");
        h.click_target(id);
        assert_ne!(h.observe().mode_kind, "VimEdit", "click on {id}");
        assert!(
            h.read_app(|app| app.message().ends_with(" · draft")),
            "click on {id}"
        );
        h.assert_invariants(id);
    }
}

#[test]
fn preview_grows_during_insert_and_remains_visible_on_commit() {
    for (w, height) in [
        (360., 445.),
        (380., 445.),
        (400., 450.),
        (360., 490.),
        (360., 520.),
        (360., 560.),
        (500., 445.),
        (400., 520.),
        (600., 450.),
        (1440., 900.),
        (640., 360.),
    ] {
        let mut h = ShellTestHarness::with_viewport(Surfaces::default(), w, height);
        let first = h.assert_region_visible("preview");
        h.dispatch_key_tokens("k shift-a");
        h.commit_text(" Please use the north exit. The south passage is closed until noon.");
        assert!(!h.read_app(|app| app.message.is_some()));
        assert!(h.region_text("preview").ends_with("until noon."));
        assert!(h.region_text("editor").contains("north exit"));
        assert!(!h.region_text("context").contains("north exit"));
        assert!(h.assert_region_visible("preview").h > first.h);
        h.dispatch_key_tokens("escape enter");
        h.assert_target_visible("message");
        h.assert_region_visible("preview");
        assert!(h.read_app(|app| app.message().ends_with("until noon.")));
    }
}

#[test]
fn editor_reveals_the_field_on_entry_and_after_resize() {
    let mut h = ShellTestHarness::with_viewport(Surfaces::default(), 600., 320.);
    h.dispatch_key_tokens("shift-g k g g shift-a");
    let check = |h: &mut ShellTestHarness<Surfaces>| {
        assert_eq!(h.observe().focused_id, "message");
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.assert_target_visible("message");
    };
    check(&mut h);
    let tail = " Please use the other entrance.".repeat(12);
    h.simulate_input(&tail);
    for (w, height) in [(400., 520.), (320., 260.), (600., 320.)] {
        h.resize(w, height);
        check(&mut h);
    }
    h.dispatch_key_tokens("escape enter shift-g i");
    check(&mut h);
    h.dispatch_key_tokens("escape enter y y");
    assert!(h.clipboard_text().unwrap().trim_end().ends_with(&tail));
}

#[test]
fn a_click_in_a_panned_field_edits_the_visible_part_of_the_line() {
    let mut h = ShellTestHarness::with_viewport(Surfaces::default(), 400., 520.);
    h.dispatch_key_tokens("k shift-a");
    let original = "W".repeat(160);
    h.simulate_input(&original);
    h.click_target("message");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.simulate_input("!");
    h.dispatch_key_tokens("escape enter");
    h.read_shell(|s, _| {
        let value = s.app().message();
        let (_, tail) = value.split_once('!').unwrap();
        assert!(tail.len() < 70 && !tail.is_empty(), "{value}");
        assert!(value.replace('!', "").ends_with(&original));
    });
}

#[test]
fn the_review_key_opens_the_review_once() {
    let mut h = shell(600., 450.);
    h.click_target("view:grouping");
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().overlay_stack, ["dispatch"]);
    h.click_target("confirm:accept");
    h.dispatch_key_tokens(", r");
    assert_eq!(h.observe().status_msg, ", r is undefined");
}
