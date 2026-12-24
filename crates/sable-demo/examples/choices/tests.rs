use super::*;
use sable::testkit::ShellTestHarness;

#[test]
fn obeys_shell_laws() {
    sable::testkit::verify_app_laws::<Choices>();
    sable::testkit::verify_local_commands::<Choices>(320., 360.);
    sable::testkit::verify_local_commands::<Choices>(1440., 840.);
    sable::testkit::verify_zoomed::<Choices>();
}

#[test]
fn focus_selection_and_saved_preferences_are_independent() {
    let mut h = ShellTestHarness::with_viewport(Choices::default(), 400., 520.);
    let initial = h.observe().app;
    h.dispatch_key_tokens("l");
    assert_eq!(h.observe().focused_id, "delivery:phone");
    assert_eq!(h.observe().app, initial);
    h.resize(600., 450.);
    h.dispatch_key_tokens("enter j enter");
    assert_eq!(h.observe().focused_id, "changes");
    assert_eq!(h.observe().app["draft"]["destination"], "phone");
    assert_eq!(h.observe().app["draft"]["changes"], false);
    h.dispatch_key_tokens("j enter w o enter");
    let before_save = h.observe().app;
    assert_eq!(before_save["draft"]["phone"], "work");
    assert_eq!(before_save["saved"], initial["saved"]);
    h.dispatch_key_tokens("j enter");
    h.repeat_key("enter");
    assert_eq!(h.observe().app["saved"], before_save["draft"]);
    assert_eq!(h.observe().focused_id, "edit");
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "delivery:phone");
    h.click_target("delivery:both");
    h.click_target("changes");
    h.click_target("device");
    h.click_target("picker:option:travel");
    assert_eq!(h.observe().app["draft"]["phone"], "travel");
    h.click_target("cancel");
    h.click_target("edit");
    let after_cancel = h.observe().app;
    assert_eq!(after_cancel["draft"], before_save["draft"]);
    assert_eq!(after_cancel["saved"], before_save["draft"]);
    h.assert_invariants("cancelled preferences");
}

#[test]
fn picker_keeps_its_query_and_options_in_bounds_and_recovers_from_no_matches() {
    let mut h = ShellTestHarness::new(Choices::default());
    h.click_target("delivery:both");
    h.click_target("device");
    for (w, height) in [(400., 520.), (600., 450.), (360., 400.), (1440., 900.)] {
        h.resize(w, height);
        h.assert_overlay_visible();
        for id in [
            "picker:input",
            "picker:cancel",
            "picker:option:personal",
            "picker:option:spare",
        ] {
            h.assert_target_visible(id);
        }
        h.dispatch_key_tokens("z z enter");
        let obs = h.observe();
        assert_eq!(obs.focused_id, "picker:input");
        assert_eq!(obs.overlay_stack, ["phones"]);
        assert_eq!(obs.app["draft"]["phone"], "personal");
        assert!(
            !obs.visible_targets
                .iter()
                .any(|id| id.starts_with("picker:option:"))
        );
        h.click_target("picker:clear");
        h.dispatch_key_tokens("s p");
        assert!(
            h.observe()
                .visible_targets
                .iter()
                .any(|id| id == "picker:option:spare")
        );
        h.dispatch_key_tokens("ctrl-u");
        assert!(
            h.observe()
                .visible_targets
                .iter()
                .any(|id| id == "picker:option:personal")
        );
        h.assert_invariants("cleared filter");
    }
    h.click_target("picker:cancel");
    assert_eq!(h.observe().focused_id, "device");
    assert_eq!(h.observe().app["draft"]["phone"], "personal");
    h.dispatch_key_tokens("enter up enter");
    assert_eq!(h.observe().app["draft"]["phone"], "spare");
    h.dispatch_key_tokens("enter z ctrl-u enter");
    assert_eq!(h.observe().app["draft"]["phone"], "spare");
}

#[test]
fn a_long_picker_reveals_the_active_item_on_open_resize_and_wrap() {
    let mut h = ShellTestHarness::new(Choices::default());
    let mut picker = PickerSpec::from_items(
        "Choose a phone",
        "Search",
        &PHONES,
        |p| Msg::Choose(*p),
        Msg::Dismiss,
    );
    let first = picker.entries[0].clone();
    picker.entries = (0..38)
        .map(|n| PickerEntry {
            key: n.to_string(),
            label: format!("Item {n}"),
            search_haystack: format!("item {n}"),
            ..first.clone()
        })
        .collect();
    h.update_shell(|s, cx| {
        s.push_test_overlay(
            OverlayId::new("devices"),
            OverlaySpec::Picker(picker.with_active_key("37")),
            cx,
        )
    });
    h.run_frame();
    for (w, height) in [(600., 450.), (400., 520.), (1440., 900.)] {
        h.resize(w, height);
        for (keys, id) in [
            ("", "37"),
            ("down", "0"),
            ("up", "37"),
            ("up", "36"),
            ("down", "37"),
        ] {
            if !keys.is_empty() {
                h.dispatch_key_tokens(keys);
            }
            h.assert_target_visible(&format!("picker:option:{id}"));
        }
    }
}

#[test]
fn a_space_in_the_picker_cannot_redirect_the_reminder() {
    let mut h = ShellTestHarness::with_viewport(Choices::default(), 400., 520.);
    h.dispatch_key_tokens("l enter j j enter down enter enter space enter");
    assert_eq!(h.observe().app["draft"]["phone"], "work");
    h.write_clipboard_text("Travel\n");
    h.dispatch_key_tokens("enter ctrl-v enter");
    assert_eq!(h.observe().app["draft"]["phone"], "travel");
    h.dispatch_key_tokens("enter p h down space enter");
    assert_eq!(h.observe().app["draft"]["phone"], "work");
    assert_eq!(h.observe().app["saved"]["destination"], "desktop");
}

#[test]
fn matches_and_instructions_are_readable_on_the_painted_picker_surfaces() {
    for theme in sable::theme::ThemeSet::builtin().iter() {
        let c = &theme.colors;
        let selected = c.accent.with_alpha(0.20).over(c.overlay);
        for bg in [selected, c.surface_raised] {
            for ink in [c.fg, c.fg_strong] {
                assert!(
                    ink.contrast_on(bg).unwrap() >= 4.5,
                    "{} {ink} over {bg}",
                    theme.name
                );
            }
        }
        assert!(c.fg_alt.contrast_on(c.overlay).unwrap() >= 4.5);
        assert!(c.fg_alt.contrast_on(c.bg_deep).unwrap() >= 4.5);
    }
}

#[test]
fn clicking_a_choice_clears_an_unfinished_hint_before_the_next_key() {
    let mut h = ShellTestHarness::with_viewport(Choices::default(), 400., 520.);
    h.dispatch_key_tokens("l l enter f j");
    assert_eq!(h.observe().mode_kind, "Hint");
    h.click_target("delivery:phone");
    let selected = h.observe();
    assert_eq!(selected.mode_kind, "UiNormal");
    assert!(selected.active_hints.is_empty());
    assert!(!selected.status_msg.contains("matching hint"));
    h.dispatch_key_tokens("l");
    assert_eq!(h.observe().focused_id, "delivery:both");
    assert_eq!(selected.app, h.observe().app);
}

#[test]
fn clicking_the_leader_panel_does_not_save_the_phone_draft() {
    let mut h = ShellTestHarness::with_viewport(Choices::default(), 400., 520.);
    h.dispatch_key_tokens("l enter");
    let before = h.observe().app;
    let (x, y) = h.assert_target_visible("save").center();
    h.dispatch_key_tokens("space");
    h.double_click_at(x, y);
    assert_eq!(h.observe().app, before);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.click_target("save");
    assert_eq!(h.observe().app["saved"], before["draft"]);
}

#[test]
fn delivery_steps_to_the_next_option_and_back() {
    let mut h = ShellTestHarness::with_viewport(Choices::default(), 400., 520.);
    let first = h.observe().app["draft"]["destination"].clone();
    h.dispatch_key_tokens("ctrl-a");
    assert_eq!(h.observe().app["draft"]["destination"], "phone");
    h.dispatch_key_tokens("ctrl-x");
    assert_eq!(h.observe().app["draft"]["destination"], first);
}

#[test]
fn the_save_key_works_only_while_editing() {
    let mut h = ShellTestHarness::new(Choices {
        editing: true,
        ..Choices::default()
    });
    h.dispatch_key_tokens(", s");
    assert!(h.read_app(|a| a.just_saved && !a.editing));
    h.dispatch_key_tokens(", s");
    assert_eq!(h.observe().status_msg, ", s is undefined");
}
