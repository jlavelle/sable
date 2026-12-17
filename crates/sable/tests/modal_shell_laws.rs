use std::{cmp::Ordering, fmt};

use sable::{
    prelude::*,
    testkit::{ShellTestHarness, verify_app_laws},
};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum LawScreen {
    Items,
    Form,
}

impl fmt::Display for LawScreen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Items => f.write_str("items"),
            Self::Form => f.write_str("form"),
        }
    }
}

#[derive(Clone, Debug)]
struct LawRow {
    id: String,
    title: String,
    status: String,
}

impl ModalItem for LawRow {
    type Key = String;

    fn item_key(&self) -> String {
        self.id.clone()
    }
    fn search_haystack(&self) -> String {
        format!("{} {} {}", self.id, self.title, self.status).to_lowercase()
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(format!("{}\t{}\t{}", self.id, self.title, self.status))
    }

    fn yank_selection(items: &[&Self]) -> YankPayload {
        let csv = items
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        YankPayload::line(format!("BATCH:{csv}"))
    }
}

#[derive(Clone, Debug)]
enum LawMsg {
    RenameRow(String, String),
    UpdateNote(String),
    SetStrategy(String),
    SetTraffic(String),
    TriggerLocalSync,
    OpenConfirm,
    ToggleOpt,
    ConfirmAccepted,
    OpenCustomModal,
    CustomModalAction,
    CustomModalDismissed,
    ConfirmDismissed,
    Noop,
}

struct LawTestApp {
    rows: Vec<LawRow>,
    note: String,
    strategy: String,
    traffic: String,
    local_sync_count: usize,
    confirm_opt: bool,
    confirm_count: usize,
    dismiss_count: usize,
    custom_action_count: usize,
    custom_dismiss_count: usize,
    drop_ghost_button: bool,
}

impl Default for LawTestApp {
    fn default() -> Self {
        let rows = (1..=30)
            .map(|i| LawRow {
                id: format!("ITEM-{i:03}"),
                title: format!("Service record {i:03}"),
                status: if i % 3 == 0 {
                    "failing".into()
                } else {
                    "healthy".into()
                },
            })
            .collect();
        Self {
            rows,
            note: "abc".into(),
            strategy: "rolling".into(),
            traffic: "25%".into(),
            local_sync_count: 0,
            confirm_opt: false,
            confirm_count: 0,
            dismiss_count: 0,
            custom_action_count: 0,
            custom_dismiss_count: 0,
            drop_ghost_button: false,
        }
    }
}

fn row_id_cell(r: &LawRow) -> String {
    r.id.clone()
}
fn row_title_cell(r: &LawRow) -> String {
    r.title.clone()
}
fn row_status_cell(r: &LawRow) -> String {
    r.status.clone()
}
fn cmp_id(a: &LawRow, b: &LawRow) -> Ordering {
    a.id.cmp(&b.id)
}
fn cmp_title(a: &LawRow, b: &LawRow) -> Ordering {
    a.title.cmp(&b.title)
}
fn commit_title(row: &LawRow, next: String) -> LawMsg {
    LawMsg::RenameRow(row.id.clone(), next)
}

impl ModalApp for LawTestApp {
    type Screen = LawScreen;
    type Msg = LawMsg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![
            ScreenSpec {
                id: LawScreen::Items,
                slug: "items",
                title: "Items",
                has_sidebar: false,
                default_bottom_open: false,
            },
            ScreenSpec {
                id: LawScreen::Form,
                slug: "form",
                title: "Form",
                has_sidebar: false,
                default_bottom_open: false,
            },
        ]
    }

    fn local_keymap(&self, screen: Self::Screen) -> LocalKeymap<Self::Msg> {
        let mut km = LocalKeymap::new();
        if screen == LawScreen::Items {
            km.bind('s', "Run Local Sync", LawMsg::TriggerLocalSync)
                .expect("valid local key");
            km.bind('d', "Open Confirm", LawMsg::OpenConfirm)
                .expect("valid local key");
        }
        km
    }

    fn update(&mut self, msg: Self::Msg, shell: &mut ShellCtx<Self::Screen, Self::Msg>) {
        match msg {
            LawMsg::RenameRow(id, next) => {
                if let Some(r) = self.rows.iter_mut().find(|r| r.id == id) {
                    r.title = next;
                }
            }
            LawMsg::UpdateNote(next) => {
                self.note = next;
            }
            LawMsg::SetStrategy(next) => {
                self.strategy = next;
            }
            LawMsg::SetTraffic(next) => {
                self.traffic = next;
            }
            LawMsg::TriggerLocalSync => {
                self.local_sync_count += 1;
                shell.set_status("Local sync executed");
            }
            LawMsg::OpenConfirm => {
                shell.push_overlay(
                    OverlayId::new("confirm:deploy"),
                    OverlaySpec::Confirm(
                        ConfirmSpec::new(
                            "Deploy Selection",
                            "Confirm rollout",
                            "Confirm Deploy",
                            LawMsg::ConfirmAccepted,
                            LawMsg::ConfirmDismissed,
                        )
                        .with_option(ConfirmOption::Toggle {
                            id: "auto_rollback".into(),
                            label: "Auto rollback".into(),
                            checked: self.confirm_opt,
                            on_toggle: LawMsg::ToggleOpt,
                        }),
                    ),
                );
            }
            LawMsg::ToggleOpt => {
                self.confirm_opt = !self.confirm_opt;
                shell.replace_overlay(
                    OverlayId::new("confirm:deploy"),
                    OverlaySpec::Confirm(
                        ConfirmSpec::new(
                            "Deploy Selection",
                            "Confirm rollout",
                            "Confirm Deploy",
                            LawMsg::ConfirmAccepted,
                            LawMsg::ConfirmDismissed,
                        )
                        .with_option(ConfirmOption::Toggle {
                            id: "auto_rollback".into(),
                            label: "Auto rollback".into(),
                            checked: self.confirm_opt,
                            on_toggle: LawMsg::ToggleOpt,
                        }),
                    ),
                );
            }
            LawMsg::ConfirmAccepted => {
                self.confirm_count += 1;
            }
            LawMsg::ConfirmDismissed => {
                self.dismiss_count += 1;
            }
            LawMsg::OpenCustomModal => {
                shell.push_overlay(
                    OverlayId::new("custom:details"),
                    OverlaySpec::CustomModal(
                        CustomModalSpec::new(
                            "Custom Details Modal",
                            LawMsg::CustomModalDismissed,
                            |ui| {
                                SableElement::stack(vec![
                                    SableElement::text("Custom modal content"),
                                    ui.vim_field(
                                        "custom:note",
                                        "Modal Note",
                                        "",
                                        false,
                                        LawMsg::UpdateNote,
                                    ),
                                    ui.button(
                                        "custom:run",
                                        "Run Custom Action",
                                        YankPayload::inline("custom-action"),
                                        LawMsg::CustomModalAction,
                                    ),
                                ])
                            },
                        )
                        .subtitle("Rendered via UiFrame scoped to PaneId::Overlay"),
                    ),
                );
            }
            LawMsg::CustomModalAction => {
                self.custom_action_count += 1;
            }
            LawMsg::CustomModalDismissed => {
                self.custom_dismiss_count += 1;
            }
            LawMsg::Noop => {}
        }
    }

    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
        match screen {
            LawScreen::Items => {
                let spec = TableSpec::new(
                    "items",
                    vec![
                        TableColumn::new("id", "ID", row_id_cell)
                            .width(110.0)
                            .sortable(cmp_id),
                        TableColumn::new("title", "Title", row_title_cell)
                            .width(260.0)
                            .sortable(cmp_title)
                            .editable(row_title_cell, commit_title),
                        TableColumn::new("status", "Status", row_status_cell).width(100.0),
                    ],
                );
                let bar = vec![
                    ui.action_button("act:confirm", "Deploy", None, LawMsg::OpenConfirm),
                    ui.button(
                        "act:ping",
                        "Ping",
                        YankPayload::inline("ping"),
                        LawMsg::Noop,
                    ),
                ];
                if self.drop_ghost_button {
                    let _dropped = ui.button(
                        "ghost:btn",
                        "Dropped Ghost",
                        YankPayload::inline("ghost"),
                        LawMsg::Noop,
                    );
                }
                let top = SableElement::row(bar);
                let tbl = ui.table(&spec, &self.rows, |_| LawMsg::Noop);
                SableElement::fill_stack(vec![top, tbl])
            }
            LawScreen::Form => {
                let note_field = ui.vim_field(
                    "field:notes",
                    "Rollout Note",
                    &self.note,
                    false,
                    LawMsg::UpdateNote,
                );
                let strategy = ui.radio_group(
                    "form:strategy",
                    "Strategy",
                    &self.strategy,
                    &[
                        ("rolling", "Rolling"),
                        ("blue-green", "Blue/Green"),
                        ("canary", "Canary"),
                    ],
                    LawMsg::SetStrategy,
                );
                let traffic = ui.segmented(
                    "form:traffic",
                    "Traffic",
                    &self.traffic,
                    &[("10%", "10%"), ("25%", "25%"), ("50%", "50%")],
                    LawMsg::SetTraffic,
                );
                let save = ui.action_button("form:save", "Save", None, LawMsg::Noop);
                SableElement::stack(vec![note_field, strategy, traffic, save])
            }
        }
    }

    fn observe(&self) -> serde_json::Value {
        json!({
            "first_title": self.rows.first().map(|r| r.title.clone()).unwrap_or_default(),
            "note": self.note,
            "strategy": self.strategy,
            "traffic": self.traffic,
            "local_sync_count": self.local_sync_count,
            "confirm_opt": self.confirm_opt,
            "confirm_count": self.confirm_count,
            "dismiss_count": self.dismiss_count,
            "custom_action_count": self.custom_action_count,
            "custom_dismiss_count": self.custom_dismiss_count,
        })
    }
}

#[test]
fn dropped_builder_element_fails_bounds_invariant() {
    let app = LawTestApp {
        drop_ghost_button: true,
        ..Default::default()
    };
    let mut h = ShellTestHarness::new(app);
    let err = h
        .check_invariants()
        .expect_err("dropping a builder element must fail the bounds invariant");
    assert!(
        err.iter().any(|e| e.contains("ghost:btn")),
        "the bounds error must name the dropped control `ghost:btn`, got: {err:?}"
    );
}

#[test]
fn offscreen_search_reveals_row_and_passes_bounds_invariant() {
    // Use a shorter window so ITEM-028 is guaranteed below the initial viewport.
    let mut h = ShellTestHarness::with_size(
        LawTestApp::default(),
        gpui::size(gpui::px(1200.0), gpui::px(520.0)),
    );
    h.assert_invariants("boot");
    // Verify ITEM-028 starts clipped outside the initial 520px viewport AND scroll indicator reports remaining_below > 0.
    let init_obs = h.observe();
    let scroll_init = init_obs
        .table_scroll_status
        .get("items")
        .expect("items table scroll status must be reported");
    assert!(
        scroll_init.remaining_below > 0,
        "scroll indicator must report hidden rows below viewport: {scroll_init:?}"
    );
    assert!(
        !h.read_shell(|s, _| s.bounds_book.is_visible("items:row:ITEM-028")),
        "ITEM-028 must start off-screen so this test genuinely exercises scroll reveal"
    );
    h.keystrokes("/ I T E M - 0 2 8 enter");
    let obs = h.observe();
    assert_eq!(obs.focused_id, "items:row:ITEM-028");
    assert!(
        h.read_shell(|s, _| s.bounds_book.is_visible("items:row:ITEM-028")),
        "ITEM-028 must be visible inside its scroll clip after / reveal"
    );
    h.assert_invariants("after-offscreen-search");
}

#[test]
fn inline_cell_edit_commits_through_mvu_update() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 1 enter");
    assert_eq!(h.observe().focused_id, "items:row:ITEM-001");
    h.keystrokes("c l e");
    h.keystrokes("shift-a");
    h.simulate_input("!");
    h.keystrokes("escape enter");
    h.assert_invariants("after-inline-cell-edit");
    let obs = h.observe();
    assert_eq!(
        obs.app["first_title"].as_str(),
        Some("Service record 001!"),
        "inline cell edit must commit through MVU on_commit"
    );
}

#[test]
fn ime_simulate_input_reaches_active_vim_field() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("space 2"); // Form screen
    h.assert_invariants("form-boot");
    assert_eq!(h.observe().focused_id, "field:notes");

    // Enter VimEdit Insert at end of "abc": A -> simulate_input("é") + "A!" + Tab (must NOT insert \t)
    h.keystrokes("shift-a");
    h.simulate_input("é");
    h.simulate_input("A!");
    h.keystrokes("tab");
    // Exit Insert to Vim Normal submode and delete last char ('!') using Normal-mode `x`
    h.keystrokes("escape x enter");
    h.assert_invariants("after-ime-and-normal-x");

    let obs = h.observe();
    assert!(obs.gpui_shell_focused, "shell must retain sole FocusHandle");
    assert_eq!(
        obs.app["note"].as_str(),
        Some("abcéA"),
        "IME input (é, Shift-A, !), Tab non-insertion, and Normal-mode x must all take effect"
    );
}

#[test]
fn palette_executes_local_keymap_app_msg() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.assert_invariants("boot");
    h.keystrokes("space space");
    h.assert_invariants("palette-open");
    h.keystrokes("s y n c enter");
    h.assert_invariants("palette-exec");
    let obs = h.observe();
    assert_eq!(
        obs.app["local_sync_count"].as_u64(),
        Some(1),
        "Command Palette must dispatch LocalKeymap ShellOrAppMsg::App to ModalApp::update"
    );
}

#[test]
fn confirm_space_never_confirms_and_on_dismiss_is_exactly_once() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 1 enter");
    let pre_focus = h.observe().focused_id;
    assert_eq!(pre_focus, "items:row:ITEM-001");

    // Open Confirm via localleader `, d`
    h.keystrokes(", d");
    h.assert_invariants("confirm-open");
    assert_eq!(h.observe().overlay_stack, vec!["confirm:deploy"]);

    // `x` inside Confirm must NOT leak to background table selection!
    h.keystrokes("x");
    assert_eq!(
        h.observe()
            .selection_counts
            .get("items")
            .copied()
            .unwrap_or(0),
        0,
        "x inside Confirm must not leak to background selection"
    );

    // Space on confirm:accept must NEVER fire confirm_msg!
    h.keystrokes("j j space");
    assert_eq!(h.observe().focused_id, "confirm:accept");
    assert_eq!(
        h.observe().app["confirm_count"].as_u64(),
        Some(0),
        "Space on confirm:accept must NEVER dispatch confirm_msg"
    );

    // RET on confirm:accept fires confirm_msg ONCE and NEVER fires on_dismiss!
    h.keystrokes("enter");
    h.assert_invariants("confirm-accepted");
    let after_accept = h.observe();
    assert!(after_accept.overlay_stack.is_empty());
    assert_eq!(after_accept.focused_id, pre_focus);
    assert_eq!(after_accept.app["confirm_count"].as_u64(), Some(1));
    assert_eq!(after_accept.app["dismiss_count"].as_u64(), Some(0));

    // Re-open Confirm and verify duplicate OverlayId triggers [OVERLAY-DUP]!
    h.keystrokes(", d");
    h.update_shell(|shell, cx| {
        shell.push_test_overlay(
            OverlayId::new("confirm:deploy"),
            OverlaySpec::Confirm(ConfirmSpec::new(
                "Dup",
                "Dup",
                "Ok",
                LawMsg::ConfirmAccepted,
                LawMsg::ConfirmDismissed,
            )),
            cx,
        );
    });
    let dup_err = h
        .check_invariants()
        .expect_err("duplicate OverlayId must record [OVERLAY-DUP]");
    assert!(
        dup_err.iter().any(|e| e.contains("[OVERLAY-DUP]")),
        "expected [OVERLAY-DUP], got: {dup_err:?}"
    );

    // Esc dismisses Confirm and fires on_dismiss ONCE, restoring exact focus!
    h.keystrokes("escape");
    let after_dismiss = h.observe();
    assert!(after_dismiss.overlay_stack.is_empty());
    assert_eq!(after_dismiss.focused_id, pre_focus);
    assert_eq!(after_dismiss.app["dismiss_count"].as_u64(), Some(1));
}

#[test]
fn visual_mode_renders_live_range_and_keeps_selection_on_ret() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 1 enter");
    assert_eq!(h.observe().focused_id, "items:row:ITEM-001");

    // Enter UiVisual and extend down 2 rows; rendered visual_range MUST be non-empty while in UiVisual!
    h.keystrokes("shift-v j j");
    let vis_obs = h.observe();
    assert_eq!(vis_obs.mode_kind, "UiVisual");
    assert_eq!(
        vis_obs.visual_range,
        vec!["ITEM-001", "ITEM-002", "ITEM-003"],
        "UiVisual must render the live visual selection range on every frame"
    );

    // RET converts visual range into persistent selection and clears UiVisual
    h.keystrokes("enter");
    let after = h.observe();
    assert_eq!(after.mode_kind, "UiNormal");
    assert!(after.visual_range.is_empty());
    assert_eq!(after.selection_counts.get("items").copied(), Some(3));
}

#[test]
fn every_listed_leader_binding_resolves_to_typed_shell_cmd() {
    let bindings = sable::core::universal_leader_bindings();
    let mut leaders = std::collections::HashSet::new();
    for b in &bindings {
        assert!(
            sable::core::ShellCmd::from_id(&b.id).is_some(),
            "leader binding {} has no typed ShellCmd handler",
            b.id
        );
        let chord = b.leader.as_deref().expect("leader binding must have chord");
        assert!(
            leaders.insert(chord.to_owned()),
            "duplicate leader chord: SPC {chord}"
        );
    }

    // Verify SPC h k opens the Help overlay
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("space h k");
    assert_eq!(h.observe().overlay_stack, vec!["help"]);
    h.keystrokes("escape");
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn radio_group_and_segmented_expose_individual_targets_and_select_via_spatial_nav() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("space 2");
    assert_eq!(h.observe().screen_id, "form");

    // Radio group options must each be registered as an individual target with strictly increasing X bounds
    let bounds: Vec<(String, f32)> = h.read_shell(|s, _| {
        [
            "form:strategy:rolling",
            "form:strategy:blue-green",
            "form:strategy:canary",
            "form:traffic:10%",
            "form:traffic:25%",
            "form:traffic:50%",
        ]
        .iter()
        .map(|id| {
            let r = s
                .bounds_book
                .get_current_epoch(id)
                .unwrap_or_else(|| panic!("missing individual target bounds for {id}"));
            ((*id).to_owned(), r.x)
        })
        .collect()
    });
    assert!(bounds[0].1 < bounds[1].1 && bounds[1].1 < bounds[2].1);
    assert!(bounds[3].1 < bounds[4].1 && bounds[4].1 < bounds[5].1);

    // Navigate to Rolling via j, then l -> Blue/Green -> Canary WITHOUT mutating selection!
    h.keystrokes("j");
    assert_eq!(h.observe().focused_id, "form:strategy:rolling");
    assert_eq!(h.observe().app["strategy"].as_str(), Some("rolling"));

    h.keystrokes("l");
    assert_eq!(h.observe().focused_id, "form:strategy:blue-green");
    assert_eq!(
        h.observe().app["strategy"].as_str(),
        Some("rolling"),
        "h/l across radio options must be pure navigation, never silent mutation"
    );

    h.keystrokes("l");
    assert_eq!(h.observe().focused_id, "form:strategy:canary");
    assert_eq!(h.observe().app["strategy"].as_str(), Some("rolling"));

    // RET selects the focused radio option directly
    h.keystrokes("enter");
    assert_eq!(h.observe().app["strategy"].as_str(), Some("canary"));

    // Move down into segmented control and step horizontally with x to select 50%
    h.keystrokes("j");
    assert!(
        h.observe().focused_id.starts_with("form:traffic:"),
        "j from radio option must land on an individual segmented option, got {}",
        h.observe().focused_id
    );
    h.keystrokes("/ 5 0 % enter x");
    assert_eq!(h.observe().focused_id, "form:traffic:50%");
    assert_eq!(h.observe().app["traffic"].as_str(), Some("50%"));

    // Hint mode assigns distinct 2-char hints to every individual radio option
    h.keystrokes("f");
    let hints = h.observe().active_hints;
    let h_roll = hints.get("form:strategy:rolling").cloned();
    let h_bg = hints.get("form:strategy:blue-green").cloned();
    let h_can = hints.get("form:strategy:canary").cloned();
    assert!(h_roll.is_some() && h_bg.is_some() && h_can.is_some());
    assert_ne!(h_roll, h_bg);
    assert_ne!(h_bg, h_can);
    assert_ne!(h_roll, h_can);
    h.keystrokes("escape");
}

#[test]
fn custom_modal_renders_ui_frame_in_overlay_and_restores_focus_on_esc() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 2 enter");
    let pre_focus = h.observe().focused_id;
    assert_eq!(pre_focus, "items:row:ITEM-002");

    // Push CustomModal and verify UiFrame controls register in PaneId::Overlay with valid bounds
    h.update_shell(|s, cx| {
        s.dispatch_app_msg(LawMsg::OpenCustomModal, cx);
    });
    h.run_frame();
    let open_obs = h.observe();
    assert_eq!(open_obs.overlay_stack, vec!["custom:details"]);
    h.assert_invariants("custom modal open");

    // Focus VimField inside CustomModal, enter Insert, type 'q' (MUST insert 'q', NOT dismiss modal!)
    h.keystrokes("/ M o d a l enter i");
    h.simulate_input("q");
    assert_eq!(
        h.observe().overlay_stack,
        vec!["custom:details"],
        "typing 'q' in VimEdit inside CustomModal must not close the modal"
    );
    h.keystrokes("escape enter");
    assert_eq!(h.observe().app["note"].as_str(), Some("q"));

    // Activate app button inside CustomModal via / search + RET
    h.keystrokes("/ R u n enter enter");
    assert_eq!(h.observe().app["custom_action_count"].as_u64(), Some(1));

    // Esc dismisses CustomModal, fires on_dismiss ONCE, and restores exact pre_focus
    h.keystrokes("escape");
    let closed_obs = h.observe();
    assert!(closed_obs.overlay_stack.is_empty());
    assert_eq!(closed_obs.focused_id, pre_focus);
    assert_eq!(closed_obs.app["custom_dismiss_count"].as_u64(), Some(1));
}

#[test]
fn custom_modal_item_yank_selection_override_executes_on_visual_yank() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 1 enter shift-v j y");
    let reg = h.read_shell(|s, _| {
        sable::vim_input::read_unnamed_register(&s.register_store).unwrap_or_default()
    });
    assert_eq!(
        reg, "BATCH:ITEM-001,ITEM-002",
        "Visual yank must invoke the table item's custom ModalItem::yank_selection override in view order"
    );
}

#[test]
fn ex_commands_support_documented_aliases_and_explicit_dark_light_modes() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    // :dark is idempotent (stays Dark, does not toggle to Light!)
    h.keystrokes(": d a r k enter");
    assert_eq!(h.observe().theme, "nebula-dark");
    h.keystrokes(": l i g h t enter");
    assert_eq!(h.observe().theme, "nebula-light");
    h.keystrokes(": l i g h t enter");
    assert_eq!(h.observe().theme, "nebula-light");
    h.keystrokes(": d a r k enter");
    assert_eq!(h.observe().theme, "nebula-dark");

    // :sidebar / :aside / :bottom / :reset-splits all resolve cleanly (never Unknown command)
    for cmd in [
        ": s i d e b a r enter",
        ": a s i d e enter",
        ": b o t t o m enter",
        ": r e s e t - s p l i t s enter",
    ] {
        h.keystrokes(cmd);
        let status = h.observe().status_msg;
        assert!(
            !status.starts_with("Unknown command"),
            "command {cmd} failed: {status}"
        );
    }
}

#[test]
fn ex_theme_with_a_name_selects_that_theme() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes(": t h e m e space n e b u l a - l i g h t enter");
    assert_eq!(h.observe().theme, "nebula-light");
    h.keystrokes(": d a r k enter");
    assert_eq!(h.observe().theme, "nebula-dark");
}

#[test]
fn law_test_app_passes_generic_verify_app_laws() {
    verify_app_laws::<LawTestApp>();
}

#[test]
fn subscription_applies_in_order_closes_on_removal_and_restarts_on_rekey() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };

    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum SubScreen {
        Main,
    }
    impl fmt::Display for SubScreen {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("main")
        }
    }

    #[derive(Clone)]
    enum SubMsg {
        Event(u32),
        SetKey(Option<String>),
        Noop,
    }

    struct SubApp {
        key: Option<String>,
        received: Vec<u32>,
        starts: Arc<AtomicUsize>,
        emitter_tx: Arc<Mutex<mpsc::Sender<Emitter<u32>>>>,
    }

    impl ModalApp for SubApp {
        type Screen = SubScreen;
        type Msg = SubMsg;

        fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
            vec![ScreenSpec {
                id: SubScreen::Main,
                slug: "main",
                title: "Main",
                has_sidebar: false,
                default_bottom_open: false,
            }]
        }

        fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Self::Msg> {
            LocalKeymap::new()
        }

        fn subscriptions(&self) -> Vec<Subscription<Self::Msg>> {
            let Some(key) = self.key.clone() else {
                return Vec::new();
            };
            let starts = Arc::clone(&self.starts);
            let tx = Arc::clone(&self.emitter_tx);
            vec![Subscription::thread(
                key,
                move |emitter: Emitter<u32>| {
                    starts.fetch_add(1, Ordering::SeqCst);
                    let _ = tx.lock().unwrap().send(emitter);
                },
                SubMsg::Event,
            )]
        }

        fn update(&mut self, msg: Self::Msg, _ctx: &mut ShellCtx<Self::Screen, Self::Msg>) {
            match msg {
                SubMsg::Event(v) => self.received.push(v),
                SubMsg::SetKey(next) => self.key = next,
                SubMsg::Noop => {}
            }
        }

        fn view(&self, _: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
            ui.action_button("sub:noop", "Noop", None, SubMsg::Noop)
        }

        fn observe(&self) -> serde_json::Value {
            json!({ "received": self.received })
        }
    }

    let starts = Arc::new(AtomicUsize::new(0));
    let (emitter_tx, emitter_rx) = mpsc::channel::<Emitter<u32>>();
    let app = SubApp {
        key: Some("feed:v1".into()),
        received: Vec::new(),
        starts: Arc::clone(&starts),
        emitter_tx: Arc::new(Mutex::new(emitter_tx)),
    };
    let mut h = ShellTestHarness::new(app);
    assert_eq!(h.observe().subscriptions, vec!["feed:v1"]);

    let emitter_v1 = emitter_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("v1 emitter");
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert!(!emitter_v1.is_closed());

    emitter_v1.emit(10).expect("emit 10");
    emitter_v1.emit(20).expect("emit 20");
    emitter_v1.emit(30).expect("emit 30");
    h.run_frame();
    assert_eq!(h.observe().app["received"], json!([10, 20, 30]));

    // Unchanged key must not restart the subscription thread.
    h.update_shell(|s, cx| s.dispatch_app_msg(SubMsg::Noop, cx));
    h.run_frame();
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert_eq!(h.observe().subscriptions, vec!["feed:v1"]);

    // Removing the key closes the channel; subsequent emit fails and nothing is applied.
    h.update_shell(|s, cx| s.dispatch_app_msg(SubMsg::SetKey(None), cx));
    h.run_frame();
    assert!(h.observe().subscriptions.is_empty());
    assert!(emitter_v1.is_closed());
    assert_eq!(emitter_v1.emit(99), Err(Closed));
    h.run_frame();
    assert_eq!(h.observe().app["received"], json!([10, 20, 30]));

    // Re-keying starts a fresh subscription thread and applies its payloads.
    h.update_shell(|s, cx| s.dispatch_app_msg(SubMsg::SetKey(Some("feed:v2".into())), cx));
    h.run_frame();
    assert_eq!(h.observe().subscriptions, vec!["feed:v2"]);
    let emitter_v2 = emitter_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("v2 emitter");
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    emitter_v2.emit(40).expect("emit 40");
    h.run_frame();
    assert_eq!(h.observe().app["received"], json!([10, 20, 30, 40]));
}

#[test]
fn scroll_content_tracks_offset_and_keeps_invariants_clean() {
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum ScrollScreen {
        Main,
    }
    impl fmt::Display for ScrollScreen {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("main")
        }
    }

    #[derive(Clone)]
    enum ScrollMsg {
        Noop,
    }

    struct ScrollApp;

    impl ModalApp for ScrollApp {
        type Screen = ScrollScreen;
        type Msg = ScrollMsg;

        fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
            vec![ScreenSpec {
                id: ScrollScreen::Main,
                slug: "main",
                title: "Main",
                has_sidebar: false,
                default_bottom_open: false,
            }]
        }

        fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Self::Msg> {
            LocalKeymap::new()
        }

        fn update(&mut self, _: Self::Msg, _: &mut ShellCtx<Self::Screen, Self::Msg>) {}

        fn view(&self, _: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
            let mut items = vec![ui.action_button("body:top", "Top Action", None, ScrollMsg::Noop)];
            for i in 1..=50 {
                items.push(SableElement::text(format!("Scrollable line {i:02}")));
            }
            items.push(ui.action_button("body:bottom", "Bottom Action", None, ScrollMsg::Noop));
            SableElement::fill_stack(vec![ui.scroll_content("body", SableElement::stack(items))])
        }
    }

    let mut h =
        ShellTestHarness::with_size(ScrollApp, gpui::size(gpui::px(800.0), gpui::px(360.0)));
    h.assert_invariants("boot");
    let before = h.observe();
    assert_eq!(before.focused_id, "body:top");
    let info = before
        .content_scroll
        .get("body")
        .expect("body content scroll must be reported");
    assert_eq!(info.offset_px, 0.0);
    assert!(
        info.max_offset_px > 100.0,
        "tall content must overflow clip: {info:?}"
    );

    h.update_shell(|s, cx| s.scroll_content_by("body", 200.0, cx));
    h.run_frame();
    let after = h.observe();
    let info_after = after
        .content_scroll
        .get("body")
        .expect("body content scroll after scroll");
    assert!(
        info_after.offset_px > 100.0,
        "content scroll offset must advance: {info_after:?}"
    );
    h.assert_invariants("after-content-scroll");
}

#[test]
fn set_bottom_visible_and_lazy_enter_vim_field_mount_and_commit() {
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum EffScreen {
        Main,
    }
    impl fmt::Display for EffScreen {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("main")
        }
    }

    #[derive(Clone)]
    enum EffMsg {
        OpenNote,
        CloseNote,
        CommitNote(String),
        Noop,
    }

    struct EffApp {
        note: String,
    }

    impl ModalApp for EffApp {
        type Screen = EffScreen;
        type Msg = EffMsg;

        fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
            vec![ScreenSpec {
                id: EffScreen::Main,
                slug: "main",
                title: "Main",
                has_sidebar: false,
                default_bottom_open: false,
            }]
        }

        fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Self::Msg> {
            LocalKeymap::new()
        }

        fn update(&mut self, msg: Self::Msg, ctx: &mut ShellCtx<Self::Screen, Self::Msg>) {
            match msg {
                EffMsg::OpenNote => {
                    ctx.set_bottom_visible(true);
                    ctx.enter_vim_field("note:input");
                }
                EffMsg::CloseNote => {
                    ctx.set_bottom_visible(false);
                }
                EffMsg::CommitNote(val) => {
                    self.note = val;
                }
                EffMsg::Noop => {}
            }
        }

        fn view(&self, _: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
            ui.action_button("main:noop", "Noop", None, EffMsg::Noop)
        }

        fn view_pane(
            &self,
            screen: Self::Screen,
            pane: PaneId,
            ui: &mut UiFrame<'_, Self::Msg>,
        ) -> Option<SableElement> {
            match pane {
                PaneId::Main => Some(self.view(screen, ui)),
                PaneId::Bottom => {
                    Some(ui.vim_field("note:input", "Note", &self.note, false, EffMsg::CommitNote))
                }
                _ => None,
            }
        }

        fn observe(&self) -> serde_json::Value {
            json!({ "note": self.note })
        }
    }

    let mut h = ShellTestHarness::new(EffApp {
        note: String::new(),
    });
    h.assert_invariants("boot");
    assert!(!h.observe().bottom_split_visible);

    h.update_shell(|s, cx| s.dispatch_app_msg(EffMsg::OpenNote, cx));
    h.run_frame();
    let obs = h.observe();
    assert!(obs.bottom_split_visible);
    assert_eq!(obs.mode_kind, "VimEdit");
    assert_eq!(obs.focused_id, "note:input");
    h.assert_invariants("lazy-vim-field-entered");

    h.keystrokes("i");
    h.simulate_input("saved");
    h.keystrokes("escape enter");
    assert_eq!(h.observe().app["note"].as_str(), Some("saved"));
    h.assert_invariants("after-lazy-vim-commit");

    h.update_shell(|s, cx| s.dispatch_app_msg(EffMsg::CloseNote, cx));
    h.run_frame();
    assert!(!h.observe().bottom_split_visible);
    h.assert_invariants("after-bottom-closed");
}

#[test]
fn capture_mode_dispatches_scrolls_suspends_rearms_and_passes_app_laws() {
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum CapScreen {
        Rate,
        Browse,
    }
    impl fmt::Display for CapScreen {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Rate => f.write_str("rate"),
                Self::Browse => f.write_str("browse"),
            }
        }
    }

    #[derive(Clone)]
    enum CapMsg {
        Score(u8),
        Commit,
        Back,
        OpenNote,
        SaveNote(String),
        BumpSpecId,
        Noop,
    }

    struct CapApp {
        spec_epoch: usize,
        events: Vec<String>,
        note: String,
    }

    impl Default for CapApp {
        fn default() -> Self {
            Self {
                spec_epoch: 1,
                events: Vec::new(),
                note: String::new(),
            }
        }
    }

    impl ModalApp for CapApp {
        type Screen = CapScreen;
        type Msg = CapMsg;

        fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
            vec![
                ScreenSpec {
                    id: CapScreen::Rate,
                    slug: "rate",
                    title: "Rate",
                    has_sidebar: false,
                    default_bottom_open: false,
                },
                ScreenSpec {
                    id: CapScreen::Browse,
                    slug: "browse",
                    title: "Browse",
                    has_sidebar: false,
                    default_bottom_open: false,
                },
            ]
        }

        fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Self::Msg> {
            LocalKeymap::new()
        }

        fn capture(&self, screen: Self::Screen) -> Option<CaptureSpec<Self::Msg>> {
            if screen != CapScreen::Rate {
                return None;
            }
            let mut spec = CaptureSpec::new(format!("cap:{}", self.spec_epoch));
            spec.bind(CaptureKey::Char('1'), "One", CapMsg::Score(1))
                .unwrap();
            spec.bind(CaptureKey::Enter, "Commit", CapMsg::Commit)
                .unwrap();
            spec.bind(CaptureKey::Backspace, "Back", CapMsg::Back)
                .unwrap();
            spec.bind(CaptureKey::Char('n'), "Note", CapMsg::OpenNote)
                .unwrap();
            spec.scroll_target("cap-body");
            Some(spec)
        }

        fn update(&mut self, msg: Self::Msg, ctx: &mut ShellCtx<Self::Screen, Self::Msg>) {
            match msg {
                CapMsg::Score(n) => self.events.push(format!("score:{n}")),
                CapMsg::Commit => self.events.push("commit".into()),
                CapMsg::Back => self.events.push("back".into()),
                CapMsg::OpenNote => {
                    ctx.set_bottom_visible(true);
                    ctx.enter_vim_field("cap:note");
                }
                CapMsg::SaveNote(val) => {
                    self.note = val;
                    ctx.set_bottom_visible(false);
                }
                CapMsg::BumpSpecId => {
                    self.spec_epoch += 1;
                }
                CapMsg::Noop => {}
            }
        }

        fn view(&self, screen: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
            match screen {
                CapScreen::Rate => {
                    let mut lines = Vec::new();
                    for i in 1..=50 {
                        lines.push(SableElement::text(format!("Capture body line {i:02}")));
                    }
                    SableElement::fill_stack(vec![
                        ui.action_button("cap:noop", "Noop", None, CapMsg::Noop),
                        ui.scroll_content("cap-body", SableElement::stack(lines)),
                    ])
                }
                CapScreen::Browse => ui.action_button("browse:noop", "Browse", None, CapMsg::Noop),
            }
        }

        fn view_pane(
            &self,
            screen: Self::Screen,
            pane: PaneId,
            ui: &mut UiFrame<'_, Self::Msg>,
        ) -> Option<SableElement> {
            match (screen, pane) {
                (CapScreen::Rate, PaneId::Bottom) => {
                    Some(ui.vim_field("cap:note", "Note", &self.note, false, CapMsg::SaveNote))
                }
                (_, PaneId::Main) => Some(self.view(screen, ui)),
                _ => None,
            }
        }

        fn observe(&self) -> serde_json::Value {
            json!({ "events": self.events, "note": self.note })
        }
    }

    let mut h = ShellTestHarness::with_size(
        CapApp::default(),
        gpui::size(gpui::px(800.0), gpui::px(360.0)),
    );
    let boot = h.observe();
    assert_eq!(boot.mode_kind, "Capture");
    assert_eq!(boot.mode_badge, "CAPTURE");
    assert!(!boot.capture_suspended);
    let cap = boot.capture.expect("capture observation present");
    assert_eq!(cap.id, "cap:1");
    assert_eq!(cap.scroll_target.as_deref(), Some("cap-body"));
    assert_eq!(cap.legend[0], ("1".into(), "One".into()));

    // Bound keys dispatch; unbound keys (?, j, space) are dropped without opening overlays.
    h.keystrokes("1 enter backspace ? j space");
    let obs = h.observe();
    assert_eq!(obs.mode_kind, "Capture");
    assert!(obs.overlay_stack.is_empty());
    assert_eq!(obs.app["events"], json!(["score:1", "commit", "back"]));

    // Scroll keys scroll the declared target clip.
    h.keystrokes("ctrl-d shift-j");
    let scrolled = h.observe().content_scroll["cap-body"].offset_px;
    assert!(scrolled > 100.0, "expected scroll > 100px, got {scrolled}");
    h.keystrokes("shift-k");
    let scrolled_up = h.observe().content_scroll["cap-body"].offset_px;
    assert!(
        scrolled_up < scrolled,
        "K must scroll up: before={scrolled} after={scrolled_up}"
    );

    // Entering a VimField from capture and exiting returns to Capture via rest_mode().
    h.keystrokes("n");
    assert_eq!(h.observe().mode_kind, "VimEdit");
    h.keystrokes("i");
    h.simulate_input("ok");
    h.keystrokes("escape enter");
    assert_eq!(h.observe().app["note"].as_str(), Some("ok"));
    assert_eq!(h.observe().mode_kind, "Capture");

    // Esc suspends capture; SPC 1 (same screen) re-arms it.
    h.keystrokes("escape");
    let susp = h.observe();
    assert_eq!(susp.mode_kind, "UiNormal");
    assert!(susp.capture_suspended);
    assert!(susp.capture.is_none());

    h.keystrokes("space 1");
    assert_eq!(h.observe().mode_kind, "Capture");
    assert!(!h.observe().capture_suspended);

    // Spec id change re-arms capture even while suspended.
    h.keystrokes("escape");
    assert!(h.observe().capture_suspended);
    h.update_shell(|s, cx| s.dispatch_app_msg(CapMsg::BumpSpecId, cx));
    h.run_frame();
    let rearmed = h.observe();
    assert_eq!(rearmed.mode_kind, "Capture");
    assert!(!rearmed.capture_suspended);
    assert_eq!(rearmed.capture.unwrap().id, "cap:2");

    // Generic verify_app_laws must pass for an app declaring capture on its initial screen.
    verify_app_laws::<CapApp>();
}

#[test]
fn visible_targets_tracks_active_layer_only() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    let base = h.observe();
    assert!(
        base.visible_targets.iter().any(|id| id == "act:confirm"),
        "base layer must list base controls: {:?}",
        base.visible_targets
    );
    assert!(
        !base
            .visible_targets
            .iter()
            .any(|id| id.starts_with("confirm:")),
        "base layer must not list overlay controls"
    );

    h.keystrokes(", d");
    let overlay = h.observe();
    assert!(
        overlay
            .visible_targets
            .iter()
            .any(|id| id == "confirm:accept"),
        "overlay layer must list overlay controls: {:?}",
        overlay.visible_targets
    );
    assert!(
        !overlay.visible_targets.iter().any(|id| id == "act:confirm"),
        "overlay layer must exclude background controls"
    );
}

#[test]
fn ux_toggles_hidden_and_inert_by_default_but_opt_in_cycles() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    let initial = h.read_shell(|s, _| s.ux);
    assert!(!h.read_shell(|s, _| s.show_ux_toggles()));

    // Default: F1/F2/F3, SPC t 1, and Command Palette "axis 1" must leave UxConfig unchanged.
    h.keystrokes("f1 f2 f3 space t 1");
    assert_eq!(h.read_shell(|s, _| s.ux), initial);

    h.keystrokes("space space");
    h.simulate_input("axis 1");
    h.keystrokes("enter escape");
    assert_eq!(h.read_shell(|s, _| s.ux), initial);

    // Opt-in: enabling show_ux_toggles allows F1 and F3 to cycle FieldCoupling and HintSemantics.
    h.update_shell(|s, cx| {
        s.set_show_ux_toggles(true);
        cx.notify();
    });
    h.run_frame();
    h.keystrokes("f1 f3");
    let after = h.read_shell(|s, _| s.ux);
    assert_ne!(after.field_coupling, initial.field_coupling);
    assert_ne!(after.hint_semantics, initial.hint_semantics);
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum SingleScreen {
    Main,
}

impl fmt::Display for SingleScreen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("main")
    }
}

fn single_screen_spec() -> Vec<ScreenSpec<SingleScreen>> {
    vec![ScreenSpec {
        id: SingleScreen::Main,
        slug: "main",
        title: "Main",
        has_sidebar: false,
        default_bottom_open: false,
    }]
}

#[test]
fn in_pane_and_scroll_area_propagate_height_and_unbounded_scroll_fails_invariant() {
    #[derive(Clone)]
    enum M {
        Noop,
    }
    struct App {
        bounded: bool,
    }
    impl ModalApp for App {
        type Screen = SingleScreen;
        type Msg = M;
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<M> {
            LocalKeymap::new()
        }
        fn update(&mut self, _: M, _: &mut ShellCtx<SingleScreen, M>) {}
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<'_, M>) -> SableElement {
            ui.in_pane(PaneId::Main, |ui| {
                let body = ui.scroll_area("pure-body", |_| {
                    let lines = (1..=60)
                        .map(|i| SableElement::text(format!("Tall pure content line {i:02}")))
                        .collect();
                    SableElement::stack(lines)
                });
                let footer = ui.action_button("foot:ok", "Done", None, M::Noop);
                if self.bounded {
                    SableElement::padded_fill(SableElement::fill_stack(vec![body, footer]))
                } else {
                    SableElement::padded(SableElement::stack(vec![body, footer]))
                }
            })
        }
    }

    let mut bounded = ShellTestHarness::with_size(
        App { bounded: true },
        gpui::size(gpui::px(800.0), gpui::px(360.0)),
    );
    bounded.assert_invariants("bounded-zero-control-scroll-area");
    let info = bounded.observe().content_scroll["pure-body"].clone();
    assert!(
        info.max_offset_px > 100.0,
        "zero-control scroll_area inside in_pane + padded_fill/fill_stack must overflow: {info:?}"
    );

    let mut unbounded = ShellTestHarness::with_size(
        App { bounded: false },
        gpui::size(gpui::px(800.0), gpui::px(360.0)),
    );
    let errs = unbounded
        .check_invariants()
        .expect_err("unbounded scroll_area must fail [SCROLL-UNBOUNDED]");
    assert!(
        errs.iter().any(|e| e.contains("[SCROLL-UNBOUNDED]")),
        "expected [SCROLL-UNBOUNDED], got: {errs:?}"
    );
}

#[test]
fn normal_mode_scrolls_content_reaches_text_only_panes_and_resumes_capture() {
    #[derive(Clone)]
    enum M {
        Accept,
    }
    struct App;
    impl ModalApp for App {
        type Screen = SingleScreen;
        type Msg = M;
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<M> {
            LocalKeymap::new()
        }
        fn capture(&self, _: SingleScreen) -> Option<CaptureSpec<M>> {
            let mut spec = CaptureSpec::new("item:1");
            spec.bind(CaptureKey::Char('a'), "Accept", M::Accept)
                .unwrap();
            spec.scroll_target("main-body");
            Some(spec)
        }
        fn update(&mut self, _: M, _: &mut ShellCtx<SingleScreen, M>) {}
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<'_, M>) -> SableElement {
            let body = ui.scroll_area("main-body", |_| {
                let lines = (1..=60)
                    .map(|i| SableElement::text(format!("Main body line {i:02}")))
                    .collect();
                SableElement::stack(lines)
            });
            let footer = ui.action_button("main:accept", "Accept", None, M::Accept);
            SableElement::padded_fill(SableElement::fill_stack(vec![body, footer]))
        }
        fn view_pane(
            &self,
            screen: SingleScreen,
            pane: PaneId,
            ui: &mut UiFrame<'_, M>,
        ) -> Option<SableElement> {
            match pane {
                PaneId::Main => Some(self.view(screen, ui)),
                PaneId::Inspector => {
                    Some(SableElement::padded_fill(SableElement::fill_stack(vec![
                        ui.scroll_area("insp-body", |_| {
                            let lines = (1..=60)
                                .map(|i| SableElement::text(format!("Rubric line {i:02}")))
                                .collect();
                            SableElement::stack(lines)
                        }),
                    ])))
                }
                _ => None,
            }
        }
    }

    let mut h = ShellTestHarness::with_size(App, gpui::size(gpui::px(900.0), gpui::px(360.0)));
    h.assert_invariants("boot-capture");
    assert_eq!(h.observe().mode_kind, "Capture");

    // Capture ctrl-d scrolls the scroll_area.
    h.keystrokes("ctrl-d");
    let cap_off = h.observe().content_scroll["main-body"].offset_px;
    assert!(cap_off > 50.0, "capture ctrl-d must scroll: {cap_off}");

    // Esc enters Normal mode; focus lands on scroll:main-body (first control in Main).
    h.keystrokes("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().capture_suspended);
    assert_eq!(h.observe().focused_id, "scroll:main-body");

    // Normal mode gg, j, k, ctrl-d, ctrl-u, ctrl-f, ctrl-b, G, and J/K all drive main-body.
    h.keystrokes("g g");
    assert_eq!(h.observe().content_scroll["main-body"].offset_px, 0.0);

    h.keystrokes("j");
    let after_j = h.observe().content_scroll["main-body"].offset_px;
    assert!(after_j > 0.0, "j on ScrollRegion must scroll down");

    h.keystrokes("k");
    assert!(h.observe().content_scroll["main-body"].offset_px < after_j);

    h.keystrokes("ctrl-f");
    let after_cf = h.observe().content_scroll["main-body"].offset_px;
    assert!(after_cf > 100.0, "ctrl-f must page down: {after_cf}");

    h.keystrokes("ctrl-b");
    assert!(h.observe().content_scroll["main-body"].offset_px < after_cf);

    h.keystrokes("shift-g");
    let max_off = h.observe().content_scroll["main-body"].max_offset_px;
    let at_end = h.observe().content_scroll["main-body"].offset_px;
    assert!((at_end - max_off).abs() < 2.0, "G must jump to bottom");

    // At the bottom edge of ScrollRegion, j spills focus down to the footer button.
    h.keystrokes("j");
    assert_eq!(h.observe().focused_id, "main:accept");

    // Ctrl-l crosses into the text-only Inspector pane and scrolls insp-body.
    h.keystrokes("ctrl-l");
    assert_eq!(h.observe().active_pane, PaneId::Inspector);
    assert_eq!(h.observe().focused_id, "scroll:insp-body");
    h.keystrokes("ctrl-d");
    assert!(
        h.observe().content_scroll["insp-body"].offset_px > 50.0,
        "Inspector ScrollRegion must scroll in Normal mode"
    );

    // SPC c resumes Capture; Esc + :capture also resumes Capture.
    h.keystrokes("space c");
    assert_eq!(h.observe().mode_kind, "Capture");
    assert!(!h.observe().capture_suspended);

    h.keystrokes("escape :");
    h.simulate_input("capture");
    h.keystrokes("enter");
    assert_eq!(h.observe().mode_kind, "Capture");
    assert!(!h.observe().capture_suspended);
    h.assert_invariants("end");
}

#[test]
fn scroll_area_with_controls_navigates_offscreen_and_tracks_focus_on_scroll() {
    #[derive(Clone)]
    enum M {
        Pick,
        Footer,
    }
    struct App;
    impl ModalApp for App {
        type Screen = SingleScreen;
        type Msg = M;
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<M> {
            LocalKeymap::new()
        }
        fn update(&mut self, _: M, _: &mut ShellCtx<SingleScreen, M>) {}
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<'_, M>) -> SableElement {
            let list = ui.scroll_area("btn-list", |ui| {
                let rows = (0..20)
                    .map(|i| {
                        ui.action_button(
                            format!("item:{i:02}"),
                            format!("Item {i:02}"),
                            None,
                            M::Pick,
                        )
                    })
                    .collect();
                SableElement::stack(rows)
            });
            let footer = ui.action_button("list:footer", "Footer Action", None, M::Footer);
            SableElement::padded_fill(SableElement::fill_stack(vec![list, footer]))
        }
    }

    let mut h = ShellTestHarness::with_size(App, gpui::size(gpui::px(800.0), gpui::px(320.0)));
    h.assert_invariants("boot-mixed-scroll");
    assert_eq!(h.observe().focused_id, "item:00");
    assert!(h.observe().content_scroll["btn-list"].max_offset_px > 100.0);

    // Stepping j through all 20 in-clip items must NOT jump early to list:footer.
    for i in 1..20 {
        h.keystrokes("j");
        assert_eq!(
            h.observe().focused_id,
            format!("item:{i:02}"),
            "j at step {i} must stay inside clip until last item"
        );
        h.assert_invariants(&format!("step-{i}"));
    }
    assert!(
        h.observe().content_scroll["btn-list"].offset_px > 100.0,
        "navigating to off-screen item:19 must auto-reveal"
    );

    // One more j from the last in-clip item spills cleanly to list:footer.
    h.keystrokes("j");
    assert_eq!(h.observe().focused_id, "list:footer");

    // Return into clip and jump to top via gg: focus tracks back to the top visible item.
    h.keystrokes("k g g");
    assert_eq!(h.observe().focused_id, "item:00");
    h.keystrokes("ctrl-d");
    let after = h.observe();
    assert!(after.content_scroll["btn-list"].offset_px > 50.0);
    assert_ne!(
        after.focused_id, "item:00",
        "ctrl-d scrolling past item:00 must move focus to a visible in-clip button"
    );
    assert!(
        after.focused_id.starts_with("item:"),
        "expected in-clip item focus after ctrl-d, got {}",
        after.focused_id
    );
    h.assert_invariants("after-mixed-ctrl-d");
}

#[test]
fn capture_scroll_hint_and_keys_follow_live_overflow() {
    #[derive(Clone, Copy)]
    enum Body {
        Short,
        Tall,
        OtherClip,
    }
    struct Review(Body);
    impl ModalApp for Review {
        type Screen = SingleScreen;
        type Msg = Body;
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<Body> {
            LocalKeymap::new()
        }
        fn capture(&self, _: SingleScreen) -> Option<CaptureSpec<Body>> {
            let mut spec = CaptureSpec::new("review");
            spec.scroll_target("body");
            spec.bind(CaptureKey::Char('s'), "Short", Body::Short)
                .unwrap();
            spec.bind(CaptureKey::Char('t'), "Tall", Body::Tall)
                .unwrap();
            spec.bind(CaptureKey::Char('o'), "Other", Body::OtherClip)
                .unwrap();
            Some(spec)
        }
        fn update(&mut self, body: Body, _: &mut ShellCtx<SingleScreen, Body>) {
            self.0 = body;
        }
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<'_, Body>) -> SableElement {
            let (id, lines) = match self.0 {
                Body::Short => ("body", 1),
                Body::Tall => ("body", 80),
                Body::OtherClip => ("other", 80),
            };
            ui.scroll_area(id, |_| {
                SableElement::stack(
                    (0..lines)
                        .map(|i| SableElement::text(i.to_string()))
                        .collect(),
                )
            })
        }
    }

    let mut h = ShellTestHarness::new(Review(Body::Short));
    let short = h.observe();
    assert_eq!(short.content_scroll["body"].max_offset_px, 0.0);
    assert_eq!(short.capture.unwrap().scroll_target, None);
    assert!(!short.status_msg.contains("f hints"));
    h.dispatch_key_tokens("t");
    let tall = h.observe();
    assert!(tall.content_scroll["body"].max_offset_px > 100.0);
    assert_eq!(tall.capture.unwrap().scroll_target.as_deref(), Some("body"));
    for (key, down) in [
        ("shift-j", true),
        ("shift-k", false),
        ("ctrl-d", true),
        ("ctrl-u", false),
    ] {
        let before = h.observe().content_scroll["body"].offset_px;
        h.dispatch_key_tokens(key);
        let after = h.observe().content_scroll["body"].offset_px;
        assert!(
            if down { after > before } else { after < before },
            "{key}: {before} -> {after}"
        );
    }

    // A cached handle from the previous view must not receive hidden scrolls.
    h.dispatch_key_tokens("o");
    let other = h.observe();
    assert!(!other.content_scroll.contains_key("body"));
    assert_eq!(other.capture.unwrap().scroll_target, None);
    h.dispatch_key_tokens("shift-j ctrl-d");
    assert_eq!(h.observe().content_scroll["other"].offset_px, 0.0);
    h.dispatch_key_tokens("t");
    assert_eq!(h.observe().content_scroll["body"].offset_px, 0.0);
    h.dispatch_key_tokens("s");
    assert_eq!(h.observe().capture.unwrap().scroll_target, None);
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().status_msg.contains("f hints"));
    h.dispatch_key_tokens("space c");
    assert_eq!(h.observe().mode_kind, "Capture");
    assert!(!h.observe().status_msg.contains("f hints"));
    h.assert_invariants("short capture resumed");
}
