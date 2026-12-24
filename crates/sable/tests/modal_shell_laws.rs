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
    ReviewSync,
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
            LawMsg::ReviewSync => {
                shell.close_overlay(OverlayId::new("confirm:deploy"));
                shell.push_overlay(
                    OverlayId::new("confirm:sync"),
                    OverlaySpec::Confirm(ConfirmSpec::new(
                        "Sync Selection",
                        "Confirm sync",
                        "Confirm Sync",
                        LawMsg::TriggerLocalSync,
                        LawMsg::ConfirmDismissed,
                    )),
                );
                shell.focus_control("confirm:cancel");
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
    h.keystrokes("w w e");
    h.keystrokes("shift-a");
    h.simulate_input("!");
    assert_eq!(h.observe().mode_badge, "CELL·INSERT");
    assert!(h.observe().status_msg.starts_with("Enter done"));
    h.keystrokes("escape");
    let obs = h.observe();
    assert_eq!(obs.mode_badge, "CELL·VIM");
    assert!(obs.status_msg.contains("Enter"));
    assert_eq!(obs.app["first_title"], "Service record 001");
    h.keystrokes("enter");
    h.assert_invariants("after-inline-cell-edit");
    let obs = h.observe();
    assert_eq!(obs.mode_kind, "UiNormal");
    assert!(!obs.status_msg.contains("commit"));
    assert_eq!(
        obs.app["first_title"].as_str(),
        Some("Service record 001!"),
        "inline cell edit must commit through MVU on_commit"
    );
    h.keystrokes("enter");
    assert_eq!(h.observe().mode_badge, "CELL·INSERT");
    h.simulate_input("?");
    h.keystrokes("enter");
    let obs = h.observe();
    assert_eq!(obs.mode_kind, "UiNormal");
    assert_eq!(obs.app["first_title"], "Service record 001!?");
}

// The same editor can move into the main pane and disappear altogether.
// Width changes also reorder or replace the table's editable columns.
#[derive(Default)]
struct ResponsiveForm {
    data: LawTestApp,
    commits: usize,
}

impl ResponsiveForm {
    fn note(&self, ui: &mut UiFrame<LawMsg>) -> SableElement {
        ui.vim_field("note", "Note", &self.data.note, false, LawMsg::UpdateNote)
    }
}

impl ModalApp for ResponsiveForm {
    type Screen = &'static str;
    type Msg = LawMsg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "form",
            slug: "form",
            title: "Form",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("jobs:row:ITEM-001")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Self::Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: LawMsg, _: &mut ShellCtx<Self::Screen, Self::Msg>) {
        self.commits += 1;
        match msg {
            LawMsg::UpdateNote(value) => self.data.note = value,
            LawMsg::RenameRow(_, value) => self.data.rows[0].title = value,
            LawMsg::SetStrategy(value) => self.data.rows[0].status = value,
            _ => panic!("unexpected activation"),
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Self::Msg>) -> SableElement {
        let mut body = vec![];
        if (600.0..1100.0).contains(&ui.viewport_width()) {
            body.push(self.note(ui));
        }
        let title = TableColumn::new("title", "Title", row_title_cell)
            .editable(row_title_cell, commit_title);
        let status = TableColumn::new("status", "Status", row_status_cell)
            .editable(row_status_cell, |_, val| LawMsg::SetStrategy(val));
        let width = ui.pane_width();
        let columns = if width >= 800. {
            vec![title, status]
        } else if width >= 600. {
            vec![status, title]
        } else {
            vec![status]
        };
        body.push(ui.table(
            &TableSpec::new("jobs", columns),
            &self.data.rows[..1],
            |_| LawMsg::Noop,
        ));
        SableElement::fill_stack(body)
    }
    fn view_pane(
        &self,
        screen: Self::Screen,
        pane: PaneId,
        ui: &mut UiFrame<Self::Msg>,
    ) -> Option<SableElement> {
        match pane {
            PaneId::Main => Some(self.view(screen, ui)),
            PaneId::Inspector if ui.viewport_width() >= 1100. => Some(self.note(ui)),
            _ => None,
        }
    }
}

#[test]
fn moving_an_editor_keeps_the_buffer_and_unmount_delivers_it_once() {
    let mut h = ShellTestHarness::new(ResponsiveForm::default());
    h.click_target("note");
    h.dispatch_key_tokens("end");
    h.commit_text(" saved");
    h.resize(720., 660.);
    assert_eq!(h.observe().active_pane, PaneId::Main);
    assert_eq!(h.observe().mode_badge, "INSERT");
    assert_eq!(h.read_app(|a| a.commits), 0);
    h.compose_text("!", Some(1..1));
    h.resize(400., 520.);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "jobs:row:ITEM-001");
    h.resize(1440., 900.);
    assert_eq!(
        h.read_app(|a| (a.data.note.clone(), a.commits)),
        ("abc saved!".into(), 1)
    );
    h.assert_invariants("reappearing field");
}

#[test]
fn reorder_preserves_cell_identity_and_a_replacement_column_never_gets_its_draft() {
    let mut h = ShellTestHarness::with_viewport(ResponsiveForm::default(), 720., 660.);
    h.dispatch_key_tokens("w w e shift-a");
    h.commit_text(" saved");
    h.resize(940., 660.);
    assert_eq!(h.observe().mode_kind, "VimEdit");
    assert_eq!(h.read_app(|a| a.commits), 0);
    h.resize(400., 520.);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().editing_cell_row, None);
    h.resize(720., 660.);
    h.read_app(|a| {
        assert_eq!(a.data.rows[0].title, "Service record 001 saved");
        assert_eq!(a.data.rows[0].status, "healthy");
        assert_eq!(a.commits, 1);
    });
    h.assert_invariants("replacement column");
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
    assert_eq!(h.observe().focused_id, "form:strategy:rolling");
    assert_eq!(h.observe().app["note"], "abcéA!");
    h.keystrokes("shift-tab");
    assert_eq!(h.observe().focused_id, "field:notes");
    assert_eq!(h.observe().mode_badge, "INSERT");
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
fn the_palette_follows_available_panes_and_matches_one_command_name_at_a_time() {
    let mut h = ShellTestHarness::with_viewport(ResponsiveForm::default(), 1200., 600.);
    h.dispatch_key_tokens("space space q u e u e");
    assert!(!h.has_target("picker:option:win-equalize"));
    h.dispatch_key_tokens("ctrl-u w i n - e q u a l i z e");
    assert!(h.has_target("picker:option:win-equalize"));
    h.dispatch_key_tokens("ctrl-u");
    assert!(h.has_target("picker:option:win-right"));
    assert!(h.has_target("picker:option:win-resize-mode"));
    assert!(!h.has_target("picker:option:win-toggle-bottom"));
    h.dispatch_key_tokens("i n s p e c t o r enter");
    assert!(!h.has_target("note"));
    h.dispatch_key_tokens("space space");
    assert!(h.has_target("picker:option:win-toggle-aside"));
    assert!(h.has_target("picker:option:win-equalize"));
    h.dispatch_key_tokens("escape");
    h.resize(320., 360.);
    h.dispatch_key_tokens("space space");
    assert!(!h.has_target("picker:option:win-right"));
    assert!(!h.has_target("picker:option:win-resize-mode"));
    assert!(!h.has_target("picker:option:win-equalize"));
    assert!(!h.has_target("picker:option:win-toggle-aside"));
    assert!(!h.has_target("picker:option:win-toggle-bottom"));
    h.dispatch_key_tokens("escape");
    h.resize(1200., 600.);
    h.dispatch_key_tokens("space space i n s p e c t o r enter");
    assert!(h.has_target("note"));
    h.dispatch_key_tokens("space space m a x i m i z e enter");
    assert!(!h.has_target("note"));
    h.dispatch_key_tokens("space w m");
    assert!(h.has_target("note"));
    h.dispatch_key_tokens(": m a x i m i z e enter");
    assert!(!h.has_target("note"));
    h.dispatch_key_tokens(": m a x i m i z e enter");
    assert!(h.has_target("note"));
    h.assert_invariants("maximize round trip");
}

#[test]
fn palette_executes_local_keymap_app_msg() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.assert_invariants("boot");
    h.keystrokes("space space");
    h.assert_invariants("palette-open");
    // Neither the local shortcut s nor a hidden pane ID completes a name.
    h.keystrokes("s y n c s enter");
    assert_eq!(h.observe().overlay_stack, ["palette"]);
    assert_eq!(h.observe().app["local_sync_count"], 0);
    h.keystrokes("backspace enter");
    h.assert_invariants("palette-exec");
    let obs = h.observe();
    assert_eq!(
        obs.app["local_sync_count"].as_u64(),
        Some(1),
        "Command Palette must dispatch LocalKeymap ShellOrAppMsg::App to ModalApp::update"
    );
}

#[test]
fn named_screens_in_the_palette_still_answer_to_numbered_commands() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    for (query, screen) in [
        ("v i e w - 2", "form"),
        ("s c r e e n space 1", "items"),
        ("f o r m", "form"),
    ] {
        h.dispatch_key_tokens(&format!("space space {query}"));
        assert!(h.has_target(&format!("picker:option:screen:{screen}")));
        assert!(!h.has_target("picker:option:view-2"));
        h.dispatch_key_tokens("enter");
        assert_eq!(h.observe().screen_id, screen);
    }
}

#[test]
fn an_incoming_confirmation_respects_cancel_and_needs_its_own_press() {
    for before in ["press", "ctrl-t", "ctrl-t v l"] {
        let mut h = ShellTestHarness::new(LawTestApp::default());
        if before == "press" {
            h.dispatch_app_msg(LawMsg::OpenConfirm);
            let (x, y) = h.assert_target_visible("confirm:accept").center();
            h.press_at(x, y);
            h.dispatch_app_msg(LawMsg::ReviewSync);
            h.release_at(x, y);
            h.repeat_click_at(x, y);
            h.assert_overlay_visible();
        } else {
            h.dispatch_key_tokens(before);
            assert!(h.observe().mode_kind.starts_with("Text"));
            h.update_shell(|s, cx| {
                s.dispatch_app_msg(LawMsg::ReviewSync, cx);
                // The next key can arrive before the first frame is painted.
                assert_eq!(s.focused_id, "confirm:cancel");
            });
            h.run_frame();
        }
        assert_eq!(h.observe().focused_id, "confirm:cancel");
        h.dispatch_key_tokens("enter");
        h.read_app(|a| {
            assert_eq!(
                (a.confirm_count, a.local_sync_count, a.dismiss_count),
                (0, 0, 1)
            );
        });
        h.dispatch_app_msg(LawMsg::ReviewSync);
        h.click_target("confirm:accept");
        h.read_app(|a| assert_eq!((a.local_sync_count, a.dismiss_count), (1, 1)));
    }
}

#[test]
fn finishing_an_interrupted_tag_cannot_arm_the_next_confirmation() {
    for type_prefix in [false, true] {
        let mut h = ShellTestHarness::with_viewport(LawTestApp::default(), 700., 560.);
        h.update_shell(|shell, cx| {
            shell.push_test_overlay(
                OverlayId::new("details"),
                OverlaySpec::Drawer(DrawerSpec {
                    title: "Track".into(),
                    tabs: vec![],
                    active_tab: String::new(),
                    body_text: Some("Piano and strings".into()),
                    fields: vec![],
                    primary_action: Some(("Replace".into(), LawMsg::ConfirmAccepted)),
                    yank_payload: YankPayload::line("Track"),
                    on_dismiss: LawMsg::ConfirmDismissed,
                }),
                cx,
            );
        });
        h.run_frame();
        h.dispatch_key_tokens("f");
        let tag = h.hint_keys_for("drawer:act:primary").unwrap();
        let (first, last) = tag.split_once(' ').unwrap();
        assert_eq!(last, "l", "The last letter must also move right");
        if type_prefix {
            h.dispatch_key_tokens(first);
        }
        h.dispatch_app_msg(LawMsg::ReviewSync);
        h.dispatch_key_tokens(if type_prefix { last } else { &tag });
        h.repeat_key(last);
        assert_eq!(h.observe().focused_id, "confirm:cancel");
        h.dispatch_key_tokens("enter");
        h.read_app(|a| {
            assert_eq!(
                (a.local_sync_count, a.confirm_count, a.dismiss_count),
                (0, 0, 1)
            );
        });
        h.resize(320., 360.);
        h.assert_overlay_visible();
        for id in ["drawer:close", "drawer:act:primary", "drawer:act:yank"] {
            h.assert_target_visible(id);
        }
        // A new, deliberate movement still reaches the primary action.
        h.dispatch_app_msg(LawMsg::ReviewSync);
        h.dispatch_key_tokens("l enter");
        h.read_app(|a| assert_eq!(a.local_sync_count, 1));
    }
}

#[test]
fn stacked_confirmations_keep_their_own_clicks_and_return_focus() {
    for accept in [true, false] {
        let mut h = ShellTestHarness::with_viewport(LawTestApp::default(), 400., 520.);
        h.dispatch_app_msg(LawMsg::ReviewSync);
        h.dispatch_app_msg(LawMsg::OpenConfirm);
        h.click_target(if accept {
            "confirm:accept"
        } else {
            "confirm:cancel"
        });
        let obs = h.observe();
        assert_eq!(obs.overlay_stack, ["confirm:sync"]);
        assert_eq!(obs.focused_id, "confirm:cancel");
        h.click_target("confirm:accept");
        assert!(h.observe().overlay_stack.is_empty());
        h.read_app(|a| {
            assert_eq!(a.local_sync_count, 1);
            assert_eq!(a.confirm_count, usize::from(accept));
            assert_eq!(a.dismiss_count, usize::from(!accept));
        });
    }
}

#[test]
fn changing_a_confirmation_retires_both_a_press_and_a_partial_tag() {
    for by_hint in [false, true] {
        for target in ["confirm:accept", "confirm:cancel", "auto_rollback"] {
            let mut h = ShellTestHarness::new(LawTestApp::default());
            h.dispatch_app_msg(LawMsg::OpenConfirm);
            let (x, y) = h.assert_target_visible(target).center();
            if by_hint {
                h.dispatch_key_tokens("f");
                let tag = h.hint_keys_for(target).unwrap();
                let (first, last) = tag.split_once(' ').unwrap();
                h.dispatch_key_tokens(first);
                h.dispatch_app_msg(LawMsg::ToggleOpt);
                h.dispatch_key_tokens(last);
                assert_eq!(h.observe().mode_kind, "Hint");
                h.dispatch_key_tokens("escape");
            } else {
                h.press_at(x, y);
                h.dispatch_app_msg(LawMsg::ToggleOpt);
                h.release_at(x, y);
                h.repeat_click_at(x, y);
            }
            h.read_app(|a| {
                assert_eq!((a.confirm_count, a.dismiss_count), (0, 0));
                assert!(a.confirm_opt);
            });
            h.assert_overlay_visible();
            h.click_target("confirm:accept");
            h.read_app(|a| assert_eq!((a.confirm_count, a.dismiss_count), (1, 0)));
        }
    }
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

    // Space opens the command menu and Esc returns to the same decision.
    h.keystrokes("j j space");
    assert_eq!(h.observe().overlay_stack, ["confirm:deploy"]);
    h.keystrokes("escape");
    assert_eq!(h.observe().overlay_stack, ["confirm:deploy"]);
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
fn live_modal_reads_the_app_and_all_cancel_paths_dismiss_once() {
    for exit in ["esc", "button", "enter", "hint", "close"] {
        let mut h = ShellTestHarness::with_viewport(LawTestApp::default(), 400., 520.);
        let trigger = h.observe().focused_id;
        h.update_shell(|shell, cx| {
            let spec = CustomModalSpec::live(
                "Filters",
                LawMsg::CustomModalDismissed,
                |app: &LawTestApp, ui| {
                    SableElement::stack(vec![
                        ui.region(
                            "count",
                            SableElement::text(app.custom_action_count.to_string()),
                        ),
                        ui.dismiss_button("discard", "Cancel"),
                    ])
                },
            );
            shell.push_test_overlay(
                OverlayId::new("filters"),
                OverlaySpec::CustomModal(spec),
                cx,
            );
        });
        h.run_frame();
        assert!(!h.has_target(&trigger));
        assert!(h.has_target("discard"));
        assert_eq!(h.region_text("count"), "0");
        h.dispatch_key_tokens("tab");
        assert_eq!(h.observe().focused_id, "discard");
        h.dispatch_app_msg(LawMsg::CustomModalAction);
        assert_eq!(h.region_text("count"), "1");
        assert_eq!(h.observe().focused_id, "discard");
        match exit {
            "esc" => h.dispatch_key_tokens("escape"),
            "button" => h.click_target("discard"),
            "enter" => h.dispatch_key_tokens("enter"),
            "hint" => {
                h.dispatch_key_tokens("f");
                let keys = h.hint_keys_for("discard").unwrap();
                h.dispatch_key_tokens(&keys);
            }
            _ => h.click_target("custom:close"),
        }
        let result = h.observe();
        assert!(result.overlay_stack.is_empty(), "{exit}");
        assert_eq!(result.app["custom_dismiss_count"], 1, "{exit}");
        assert_eq!(result.focused_id, trigger, "{exit}");
        assert!(h.has_target(&trigger));
        assert!(!h.has_target("discard"));
        h.assert_invariants(exit);
    }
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
fn enter_uses_the_explicit_completion_even_after_an_exact_command_or_space() {
    let mut h = ShellTestHarness::with_viewport(LawTestApp::default(), 640., 360.);
    for (keys, theme) in [
        (": t h e m e down enter", "nebula-dark"),
        (": t h e m e up enter", "nebula-light"),
        (": t h e m e shift-tab enter", "nebula-light"),
        (": t h e m e space n e b tab enter", "nebula-light"),
        (": t h e m e space n e b down down enter", "nebula-dark"),
        (": t h e m e ctrl-n enter", "nebula-dark"),
        (": t h e m e ctrl-p enter", "nebula-light"),
        (": t h e m e down down x backspace enter", "nebula-dark"),
        (": t h e m e enter", "nebula-light"),
    ] {
        h.dispatch_key_tokens(keys);
        let obs = h.observe();
        assert_eq!(obs.theme, theme, "{keys} yielded {}", obs.status_msg);
        assert_eq!(obs.mode_kind, "UiNormal");
    }

    // A prefix of "clear" is a literal search unless navigation accepts a suggestion.
    h.dispatch_key_tokens(": f i l t e r space c enter");
    assert_eq!(h.observe().status_msg, "Filtered items by `c`");
    h.dispatch_key_tokens(": f i l t e r space c tab enter");
    assert_eq!(h.observe().status_msg, "Cleared :filter on items");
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
    assert_eq!(starts.load(Ordering::SeqCst), 0);
    h.run_workers();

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
        FocusNote,
        FocusOnly,
        FocusTitle,
        ShowNote,
        EnterTitle,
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
                EffMsg::FocusNote => {
                    ctx.set_bottom_visible(true);
                    ctx.focus_control("note:input");
                }
                EffMsg::FocusOnly => ctx.focus_control("note:input"),
                EffMsg::FocusTitle => ctx.focus_control("note:title"),
                EffMsg::ShowNote => ctx.set_bottom_visible(true),
                EffMsg::EnterTitle => ctx.enter_vim_field("note:title"),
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
            SableElement::stack(vec![
                ui.action_button("main:noop", "Noop", None, EffMsg::Noop),
                ui.vim_field("note:title", "Title", "Title", false, |_| EffMsg::Noop),
                ui.region("destination", SableElement::text(ui.focus_destination())),
            ])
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

    // A closed pane can be opened without visiting it first.
    h.dispatch_key_tokens("space space b o t t o m");
    assert!(h.has_target("picker:option:win-toggle-bottom"));
    assert!(!h.has_target("note:input"));
    h.dispatch_key_tokens("enter");
    assert!(h.has_target("note:input"));
    h.dispatch_key_tokens("space space b o t t o m enter");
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

    // A worker can request another mounted editor during composition.
    h.dispatch_app_msg(EffMsg::OpenNote);
    h.dispatch_key_tokens("0 shift-r");
    h.compose_text("Saved", Some(5..5));
    h.dispatch_app_msg(EffMsg::EnterTitle);
    assert_eq!(h.observe().focused_id, "note:title");
    assert_eq!(h.observe().mode_kind, "VimEdit");
    assert_eq!(h.observe().app["note"], "Saved");
    h.dispatch_key_tokens("escape");
    h.assert_invariants("handoff between editors");

    h.update_shell(|s, cx| s.dispatch_app_msg(EffMsg::CloseNote, cx));
    h.run_frame();
    assert!(!h.observe().bottom_split_visible);
    h.assert_invariants("after-bottom-closed");

    // An unresolved request expires after one frame, even when another
    // message later mounts a field with the same ID.
    h.dispatch_app_msg(EffMsg::FocusOnly);
    assert_eq!(h.region_text("destination"), "note:title");
    h.dispatch_app_msg(EffMsg::ShowNote);
    assert_eq!(h.observe().focused_id, "note:title");
    h.dispatch_app_msg(EffMsg::CloseNote);
    h.dispatch_app_msg(EffMsg::FocusNote);
    assert_eq!(h.observe().focused_id, "note:input");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.dispatch_key_tokens("enter shift-a");
    h.dispatch_app_msg(EffMsg::FocusTitle);
    assert_eq!(h.observe().focused_id, "note:input");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.assert_invariants("newly mounted control can receive focus without activation");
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
    assert!(base.target_bounds["act:confirm"].fully_visible);
    assert_eq!(
        base.target_bounds["act:confirm"].bounds,
        h.assert_target_visible("act:confirm")
    );
    assert!(!base.target_bounds.contains_key("items:row:ITEM-028"));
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
    assert!(overlay.target_bounds["confirm:accept"].fully_visible);
    assert!(!overlay.target_bounds.contains_key("act:confirm"));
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
fn read_only_scroll_stops_follow_overflow_in_the_same_pane() {
    struct Reader;
    impl ModalApp for Reader {
        type Screen = SingleScreen;
        type Msg = ();
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<()> {
            LocalKeymap::new()
        }
        fn update(&mut self, _: (), _: &mut ShellCtx<SingleScreen, ()>) {}
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<'_, ()>) -> SableElement {
            let title = ui.action_button("start", "Start", None, ());
            let short = ui.scroll_area("summary", |_| SableElement::text("Summary"));
            let long = ui.scroll_area("article", |_| {
                SableElement::stack(
                    (1..=50)
                        .map(|i| SableElement::text(i.to_string()))
                        .collect(),
                )
            });
            let end = ui.action_button("end", "Done", None, ());
            SableElement::padded_fill(SableElement::fill_stack(vec![title, short, long, end]))
        }
    }
    let mut h = ShellTestHarness::with_viewport(Reader, 820., 520.);
    let state = h.observe();
    assert_eq!(state.focused_id, "start");
    assert_eq!(state.content_scroll["summary"].max_offset_px, 0.);
    assert!(state.content_scroll["article"].max_offset_px > 0.);
    assert!(
        !state
            .visible_targets
            .iter()
            .any(|id| id == "scroll:summary")
    );
    h.keystrokes("ctrl-d");
    assert!(h.observe().content_scroll["article"].offset_px > 0.);
    assert_eq!(h.observe().focused_id, "start");
    h.keystrokes("j");
    assert_eq!(h.observe().focused_id, "scroll:article");
    h.keystrokes("g g k");
    assert_eq!(h.observe().focused_id, "start");
    h.assert_invariants("only the long area takes focus");
}

#[test]
fn a_revealed_result_survives_resize_until_the_reader_moves_away() {
    use SableElement as El;
    struct Receipt;
    impl ModalApp for Receipt {
        type Screen = SingleScreen;
        type Msg = ();
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<()> {
            LocalKeymap::new()
        }
        fn update(&mut self, _: (), ctx: &mut ShellCtx<SingleScreen, ()>) {
            ctx.reveal_region("receipt", ScrollAlign::Top);
        }
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<'_, ()>) -> El {
            let action = ui.action_button("save", "Save", None, ());
            let report = ui.scroll_area("report", |ui| {
                let mut rows = (0..22)
                    .map(|_| El::text("A paragraph about where the exported image will appear."))
                    .collect::<Vec<_>>();
                rows.push(ui.region("receipt", El::text("Saved for the team")));
                El::stack(rows)
            });
            El::padded_fill(El::fill_stack(vec![action, report]))
        }
    }

    let mut h = ShellTestHarness::with_viewport(Receipt, 760., 760.);
    h.dispatch_key_tokens("enter");
    for (width, height) in [
        (760., 760.),
        (400., 540.),
        (400., 520.),
        (760., 760.),
        (400., 400.),
    ] {
        h.resize(width, height);
        h.assert_region_visible("receipt");
        assert_eq!(h.observe().focused_id, "save");
    }
    h.scroll_at(100., 230., 0., 2000.);
    assert!(!h.observe().regions["receipt"].fully_visible);
    h.resize(400., 390.);
    assert_eq!(h.observe().content_scroll["report"].offset_px, 0.);
    h.dispatch_key_tokens("enter");
    h.assert_region_visible("receipt");
    h.dispatch_key_tokens("g g");
    h.resize(380., 360.);
    assert!(!h.observe().regions["receipt"].fully_visible);
    h.assert_invariants("reading above the receipt");

    // A deferred reflow from Save can still be queued when one key arrives.
    // A second key would mask the bug by cancelling the resurrected reveal.
    for (key, expected) in [("j", "scroll:report"), ("l", "save")] {
        let mut h = ShellTestHarness::with_viewport(Receipt, 400., 540.);
        h.click_target("save");
        h.assert_region_visible("receipt");
        let offset = h.observe().content_scroll["report"].offset_px;
        h.dispatch_key_tokens(key);
        assert_eq!(h.observe().focused_id, expected);
        h.resize(400., 520.);
        assert_eq!(h.observe().content_scroll["report"].offset_px, offset);
        assert!(!h.observe().regions["receipt"].fully_visible);
        h.assert_invariants("one key ends the reveal");
    }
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
    assert!(!short.visible_targets.iter().any(|id| id == "scroll:body"));
    assert_eq!(short.active_pane, PaneId::Toolbar);
    assert_eq!(short.capture.unwrap().scroll_target, None);
    assert!(!short.status_msg.contains("f jump"));
    h.dispatch_key_tokens("t");
    let tall = h.observe();
    assert!(tall.content_scroll["body"].max_offset_px > 100.0);
    assert!(tall.visible_targets.iter().any(|id| id == "scroll:body"));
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
    assert!(h.observe().status_msg.contains("f jump"));
    h.dispatch_key_tokens("space c");
    assert_eq!(h.observe().mode_kind, "Capture");
    assert!(!h.observe().status_msg.contains("f jump"));
    h.assert_invariants("short capture resumed");
}

#[test]
fn text_toggle_respects_pending_chords_and_editor_input() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 2 enter");
    h.dispatch_key_tokens("f7 shift-t t");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("f7 shift-t t");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("ctrl-t z t");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "items:row:ITEM-002");
    h.dispatch_key_tokens("space t t");
    assert_eq!(h.observe().theme, "nebula-light");
    h.dispatch_key_tokens("g t");
    assert_eq!(h.observe().focused_id, "field:notes");
    h.dispatch_key_tokens("shift-a t escape enter");
    assert_eq!(h.observe().app["note"], "abct");
    h.assert_invariants("text key in the editor");
}

#[test]
fn a_visual_yank_in_read_only_text_can_be_put_in_an_editable_field() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.keystrokes("/ I T E M - 0 0 2 enter");
    h.dispatch_key_tokens("ctrl-t v e y");
    assert_eq!(h.clipboard_text().as_deref(), Some("ITEM"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("escape space 2");
    assert_eq!(h.observe().focused_id, "field:notes");
    h.dispatch_key_tokens("e $ p enter");
    assert_eq!(h.observe().app["note"], "abcITEM");
    h.assert_invariants("text to field through the shared Vim register");
}

#[test]
fn reading_table_cells_preserves_row_navigation_and_selection() {
    let mut h = ShellTestHarness::with_viewport(LawTestApp::default(), 800., 500.);
    h.keystrokes("/ I T E M - 0 0 2 enter");
    let id = h.observe().focused_id;
    assert_eq!(id, "items:row:ITEM-002");
    h.dispatch_key_tokens("ctrl-t y");
    assert_eq!(h.clipboard_text().as_deref(), Some("ITEM-002"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("escape w w ctrl-t y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Service record 002"));
    h.dispatch_key_tokens("escape escape ctrl-t v j $ y");
    assert_eq!(
        h.clipboard_text().as_deref(),
        Some("ITEM-002\tService record 002\thealthy\nITEM-003")
    );
    h.dispatch_key_tokens("shift-g");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.assert_invariants("last cell in the table");
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("failing"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.assert_invariants("yanking the last cell keeps it in view");
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, id);
    h.assert_invariants("row restored after reading");
    h.dispatch_key_tokens("v j");
    assert_eq!(h.observe().mode_kind, "UiVisual");
    h.dispatch_key_tokens("y");
    assert_eq!(
        h.clipboard_text().as_deref(),
        Some("BATCH:ITEM-002,ITEM-003")
    );
}

#[test]
fn an_incoming_confirmation_preserves_the_edit_it_interrupts() {
    let mut h = ShellTestHarness::new(LawTestApp::default());
    h.dispatch_app_msg(LawMsg::OpenCustomModal);
    h.assert_target_visible("custom:note");
    h.click_target("custom:note");
    assert_eq!(h.observe().focused_id, "custom:note");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.commit_text("Draft");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.dispatch_app_msg(LawMsg::OpenConfirm);
    assert_eq!(h.observe().focused_id, "confirm:accept");
    // The rest of the sentence cannot answer the question.
    h.dispatch_key_tokens("enter");
    assert_eq!(h.observe().focused_id, "confirm:accept");
    h.advance_time(std::time::Duration::from_secs(1));
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().focused_id, "custom:note");
    assert_eq!(h.observe().app["note"], "Draft");
}

#[test]
fn pointer_and_keyboard_both_act_on_the_topmost_dialog() {
    use SableElement as El;
    for click in [true, false] {
        let mut h = ShellTestHarness::with_viewport(LawTestApp::default(), 760., 760.);
        h.update_shell(|s, cx| {
            s.push_test_overlay(
                OverlayId::new("options"),
                OverlaySpec::CustomModal(CustomModalSpec::new(
                    "Options",
                    LawMsg::CustomModalDismissed,
                    |ui| {
                        let mut rows = vec![
                            ui.region("result", El::text("First draft")),
                            ui.action_button("deploy", "Review", None, LawMsg::OpenConfirm),
                        ];
                        for i in 0..8 {
                            rows.push(ui.action_button(
                                format!("edit-{i}"),
                                "Edit",
                                None,
                                LawMsg::CustomModalAction,
                            ));
                        }
                        El::stack(rows)
                    },
                )),
                cx,
            );
        });
        h.run_frame();
        h.assert_region_visible("result");
        h.click_target("deploy");
        assert_eq!(h.observe().overlay_stack, ["options", "confirm:deploy"]);
        assert!(h.observe().regions.is_empty());
        h.assert_target_visible("confirm:accept");
        if click {
            h.click_target("confirm:accept");
        } else {
            h.dispatch_key_tokens("enter");
        }
        let obs = h.observe();
        assert_eq!(obs.app["custom_action_count"], 0);
        assert_eq!(obs.app["confirm_count"], 1);
        assert_eq!(obs.overlay_stack, ["options"]);
        assert_eq!(obs.focused_id, "deploy");
        assert_eq!(h.region_text("result"), "First draft");
    }
}

#[test]
fn replacing_a_dense_grid_cannot_turn_a_hint_into_a_normal_command() {
    struct Grid(bool);
    impl ModalApp for Grid {
        type Screen = SingleScreen;
        type Msg = bool;
        fn screens(&self) -> Vec<ScreenSpec<SingleScreen>> {
            single_screen_spec()
        }
        fn local_keymap(&self, _: SingleScreen) -> LocalKeymap<bool> {
            LocalKeymap::new()
        }
        fn update(&mut self, page: bool, _: &mut ShellCtx<SingleScreen, bool>) {
            self.0 = page;
        }
        fn view(&self, _: SingleScreen, ui: &mut UiFrame<bool>) -> SableElement {
            let controls = (0..81)
                .map(|i| {
                    ui.action_button(
                        format!("{}-{i}", self.0),
                        format!("Item {i}"),
                        None,
                        !self.0,
                    )
                })
                .collect();
            SableElement::grid(9, controls)
        }
    }
    let mut h = ShellTestHarness::new(Grid(false));
    h.dispatch_key_tokens("f");
    let hints = h.observe().active_hints;
    assert!(hints.len() > 81);
    assert!(hints.values().any(|key| key == "ff"));
    h.dispatch_app_msg(true);
    // The previous labels occupy every two-letter prefix. Silently
    // returning to Normal would let a leftover f start another hint.
    h.dispatch_key_tokens("f f");
    assert_eq!(h.observe().mode_kind, "Hint");
    assert!(h.observe().active_hints.is_empty());
    assert!(h.observe().status_msg.contains("Esc"));
    h.dispatch_key_tokens("escape f");
    let label = h.hint_keys_for("true-0").unwrap();
    h.dispatch_key_tokens(&label);
    assert!(!h.read_app(|app| app.0));
}
