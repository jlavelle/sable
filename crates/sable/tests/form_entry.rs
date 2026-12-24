#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Default)]
struct Form {
    name: String,
    memo: String,
    commits: Vec<(&'static str, String)>,
    sends: usize,
    swap: bool,
    extras: bool,
    asks: bool,
    urgent: bool,
}

#[derive(Clone)]
struct Bag(&'static str);

impl ModalItem for Bag {
    type Key = &'static str;
    fn item_key(&self) -> &'static str {
        self.0
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.0)
    }
    fn search_haystack(&self) -> String {
        self.0.into()
    }
}

#[derive(Clone)]
enum Msg {
    Name(String),
    Memo(String),
    OpenMemo,
    Swap,
    Arrive(String),
    LoadMemo,
    NameDialog,
    Dialog,
    Close,
    Send,
    Decide,
    TypeMemo,
    Ask,
    Pick,
    CloseList,
    Extras,
    Urgent,
}

impl ModalApp for Form {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "form",
            slug: "form",
            title: "Form",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("name")
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Name(n) => {
                self.name = n.clone();
                if n == "invalid" {
                    ctx.enter_vim_field("name");
                    ctx.set_status("Correct the name");
                } else if n == "zip" {
                    self.name = "ZIP".into();
                    ctx.enter_vim_field("name");
                } else if matches!(n.as_str(), "bundle" | "gone") {
                    self.memo = "attachment".into();
                    ctx.enter_vim_field("memo");
                } else if matches!(n.as_str(), "skip" | "auto") {
                    self.memo = "template".into();
                }
                if self.swap {
                    ctx.enter_vim_field("memo");
                }
                self.commits.push(("name", n));
            }
            Msg::Memo(n) => {
                if n.starts_with("invalid") {
                    ctx.enter_vim_field("detail");
                    ctx.set_status("Correct the note");
                }
                if self.swap {
                    ctx.enter_vim_field("name");
                }
                self.memo = n.clone();
                self.commits.push(("memo", n));
            }
            Msg::Swap => self.swap = true,
            Msg::Arrive(memo) => self.memo = memo,
            Msg::OpenMemo => ctx.enter_vim_field("memo"),
            Msg::LoadMemo => {
                self.memo = "replacement".into();
                ctx.enter_vim_field("memo");
            }
            Msg::NameDialog => ctx.open_modal(
                OverlayId::new("rename"),
                CustomModalSpec::live("Rename", Msg::Send, |app: &Form, ui| {
                    ui.vim_field("detail", "Name", &app.name, false, Msg::Name)
                }),
                "detail",
            ),
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("edit"),
                CustomModalSpec::live("Edit", Msg::Send, |app: &Form, ui| {
                    let mut body = vec![ui.vim_field("detail", "Note", &app.memo, true, Msg::Memo)];
                    if app.extras {
                        if app.memo == "bad" {
                            body.push(El::text("Choose another note\nIt goes to the crew"));
                        }
                        body.push(ui.dismiss_button("leave", "Cancel"));
                    }
                    El::stack(body)
                }),
                "detail",
            ),
            Msg::Close => ctx.close_overlay(OverlayId::new("edit")),
            Msg::Send => self.sends += 1,
            Msg::Decide => ctx.open_confirmation(
                OverlayId::new("decide"),
                ConfirmSpec::new("Send?", "To Maya", "Send", Msg::Send, Msg::Close),
            ),
            Msg::TypeMemo => ctx.type_in_field("memo"),
            Msg::Ask => self.asks = true,
            Msg::Pick => ctx.push_overlay(
                OverlayId::new("places"),
                OverlaySpec::Picker(PickerSpec::from_items(
                    "Places",
                    "Search",
                    &[Bag("basel")],
                    |_| Msg::Send,
                    Msg::Close,
                )),
            ),
            Msg::CloseList => ctx.close_overlay(OverlayId::new("places")),
            Msg::Extras => self.extras = true,
            Msg::Urgent => self.urgent = !self.urgent,
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let mut fields = vec![ui.vim_field("name", "Name", &self.name, false, Msg::Name)];
        if !matches!(self.name.as_str(), "skip" | "gone") {
            fields.push(ui.vim_field("memo", "Memo", &self.memo, true, Msg::Memo));
        }
        if self.name == "bad" {
            fields.push(El::text("Choose another name"));
        }
        let send = if self.asks && self.name == "Maya" {
            "Send to Maya"
        } else {
            "Send"
        };
        fields.push(ui.action_button("send", send, None, Msg::Send));
        if self.extras {
            fields.push(ui.copy_button("copy", "Copy place", "Basel"));
            fields.push(ui.toggle("urgent", "Urgent", self.urgent, Msg::Urgent));
            let spec = TableSpec::new(
                "bags",
                vec![TableColumn::new("name", "Bag", |bag: &Bag| {
                    bag.0.to_owned()
                })],
            );
            fields.push(El::column(
                300.,
                ui.table(&spec, &[Bag("red"), Bag("blue")], |_| Msg::Urgent),
            ));
        }
        El::stack(fields)
    }
}

fn form() -> ShellTestHarness<Form> {
    ShellTestHarness::with_viewport(Form::default(), 400., 520.)
}

#[test]
fn spatial_and_focus_only_navigation_keep_keys_available() {
    let mut h = form();
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "memo");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.dispatch_key_tokens("k shift-f");
    let tag = h.hint_keys_for("memo").unwrap();
    h.dispatch_key_tokens(&tag);
    assert_eq!(h.observe().focused_id, "memo");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.dispatch_key_tokens("e");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
}

#[test]
fn click_and_activation_hint_start_typing_without_consuming_text_or_repeats() {
    let mut h = form();
    h.click_target("name");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.dispatch_key_tokens("shift-m a y a escape escape f");
    let tag = h.hint_keys_for("memo").unwrap();
    h.dispatch_key_tokens(&tag);
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.repeat_key(tag.split_whitespace().last().unwrap());
    h.dispatch_key_tokens("shift-b a s e l escape escape");
    h.read_app(|a| {
        assert_eq!(a.name, "Maya");
        assert_eq!(a.memo, "Basel");
    });
}

#[test]
fn tab_preserves_the_insertion_point_and_commits_each_visit_once() {
    let mut h = form();
    h.dispatch_key_tokens("i a b d left tab");
    assert_eq!(h.observe().focused_id, "memo");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.repeat_key("tab");
    h.dispatch_key_tokens("x enter z shift-tab c tab y tab");
    assert_eq!(h.observe().focused_id, "send");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.read_app(|a| {
        assert_eq!(a.sends, 0);
        assert_eq!(
            a.commits,
            [
                ("name", "abd".into()),
                ("memo", "x\nz".into()),
                ("name", "abcd".into()),
                ("memo", "x\nzy".into())
            ]
        );
    });
    h.dispatch_key_tokens("shift-tab");
    assert_eq!(h.observe().mode_badge, "INSERT");
    assert_eq!(h.observe().focused_id, "memo");
}

#[test]
fn an_insert_quote_belongs_to_vim_and_only_unquoted_tab_leaves_the_editor() {
    let mut h = form();
    h.dispatch_key_tokens("j i a ctrl-q tab b");
    assert_eq!(h.observe().focused_id, "memo");
    h.dispatch_key_tokens("tab");
    h.read_app(|a| assert_eq!(a.memo, "a\tb"));
}

#[test]
fn a_validation_redirect_wins_over_the_next_field() {
    let mut h = form();
    h.dispatch_key_tokens("i i n v a l i d tab");
    assert_eq!(h.observe().focused_id, "name");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    assert_eq!(h.observe().status_msg, "Correct the name");
}

#[test]
fn tab_finishes_a_preedit_in_its_own_field() {
    let mut h = form();
    h.dispatch_key_tokens("i");
    h.compose_text("東京", None);
    h.dispatch_key_tokens("tab");
    h.commit_text("港");
    h.dispatch_key_tokens("tab");
    h.read_app(|a| {
        assert_eq!(a.name, "東京");
        assert_eq!(a.memo, "港")
    });
}

#[test]
fn abandoning_a_literal_prefix_cannot_change_a_draft() {
    let mut h = form();
    h.dispatch_key_tokens("i a ctrl-q");
    h.click_target("memo");
    h.dispatch_key_tokens("b ctrl-q escape c tab");
    h.read_app(|a| {
        assert_eq!(a.name, "a");
        assert_eq!(a.memo, "bc");
    });
}

#[test]
fn traversal_skips_a_field_removed_by_the_commit() {
    let mut h = form();
    h.dispatch_key_tokens("i s k i p tab");
    assert!(!h.has_target("memo"));
    assert_eq!(h.observe().focused_id, "send");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.read_app(|a| assert_eq!(a.commits, [("name", "skip".into())]));
}

#[test]
fn pointer_cannot_override_validation_or_send_the_invalid_name() {
    for target in ["send", "memo", "spill", "double"] {
        let mut h = form();
        h.dispatch_key_tokens("i i n v a l i d");
        match target {
            "spill" => h.dispatch_key_tokens("escape j"),
            "double" => {
                let (x, y) = h.assert_target_visible("send").center();
                h.double_click_at(x, y);
            }
            _ => h.click_target(target),
        }
        h.read_app(|a| {
            assert_eq!(a.sends, 0);
            assert_eq!(a.commits, [("name", "invalid".into())]);
        });
        assert_eq!(h.observe().focused_id, "name");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        assert_eq!(h.observe().status_msg, "Correct the name");
        h.assert_invariants("after validation redirect");
        h.dispatch_key_tokens("0 shift-c z tab a b");
        h.click_target("send");
        h.read_app(|a| {
            assert_eq!(a.name, "z");
            assert_eq!(a.memo, "ab");
            assert_eq!(a.sends, 1);
        });
    }
}

#[test]
fn validation_also_overrides_an_incoming_editor_request() {
    let mut h = form();
    h.dispatch_key_tokens("i i n v a l i d");
    h.dispatch_app_msg(Msg::OpenMemo);
    assert_eq!(h.observe().focused_id, "name");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    assert_eq!(h.observe().status_msg, "Correct the name");
    h.dispatch_key_tokens("0 shift-c z");
    h.dispatch_app_msg(Msg::OpenMemo);
    assert_eq!(h.observe().focused_id, "memo");
    h.dispatch_key_tokens("i b");
    h.click_target("send");
    h.read_app(|a| {
        assert_eq!(a.name, "z");
        assert_eq!(a.memo, "b");
        assert_eq!(a.sends, 1);
    });
    h.click_target("name");
    assert_eq!(h.observe().mode_badge, "INSERT");
}

#[test]
fn entering_a_field_retires_a_submit_press_still_in_progress() {
    for keys in ["", "i a"] {
        let mut h = form();
        h.dispatch_key_tokens(keys);
        let (x, y) = h.assert_target_visible("send").center();
        h.press_at(x, y);
        h.dispatch_app_msg(Msg::OpenMemo);
        h.release_at(x, y);
        h.read_app(|a| assert_eq!(a.sends, 0));
        assert_eq!(h.observe().focused_id, "memo");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        h.assert_invariants("worker moved into Memo while Submit held");
        h.dispatch_key_tokens("i b escape escape");
        h.press_at(100., 450.);
        h.release_at(x, y);
        h.read_app(|a| assert_eq!(a.sends, 0));
        h.click_target("send");
        h.read_app(|a| {
            assert_eq!(a.memo, "b");
            assert_eq!(a.sends, 1);
        });
    }
}

#[test]
fn an_editor_removed_during_handoff_cannot_overwrite_its_replacement() {
    for input in ["tab", "press", "worker"] {
        let mut h = form();
        h.dispatch_key_tokens("i s k i p");
        match input {
            "press" => h.click_target("memo"),
            "worker" => h.dispatch_app_msg(Msg::OpenMemo),
            _ => h.dispatch_key_tokens("tab"),
        }
        assert!(!h.has_target("memo"));
        h.read_app(|a| {
            assert_eq!(a.memo, "template", "{input}");
            assert_eq!(a.commits, [("name", "skip".into())]);
            assert_eq!(a.sends, 0);
        });
        h.assert_invariants("removed destination");
    }
}

#[test]
fn a_populated_destination_uses_the_value_from_the_previous_commit() {
    for input in ["tab", "press", "worker"] {
        let mut h = form();
        h.dispatch_key_tokens("i a u t o");
        match input {
            "press" => h.click_target("memo"),
            "worker" => h.dispatch_app_msg(Msg::OpenMemo),
            _ => h.dispatch_key_tokens("tab"),
        }
        assert_eq!(h.observe().focused_id, "memo");
        if input != "worker" {
            h.dispatch_key_tokens("escape");
        }
        h.dispatch_key_tokens("escape");
        h.read_app(|a| {
            assert_eq!(
                a.commits,
                [("name", "auto".into()), ("memo", "template".into())],
                "{input}"
            );
        });
    }
}

#[test]
fn a_field_id_in_a_second_dialog_has_its_own_buffer_and_line_mode() {
    let mut h = form();
    h.dispatch_app_msg(Msg::NameDialog);
    h.dispatch_key_tokens("i a");
    h.dispatch_app_msg(Msg::Dialog);
    h.advance_time(std::time::Duration::from_secs(1));
    h.dispatch_key_tokens("i x enter y");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.dispatch_app_msg(Msg::Close);
    assert_eq!(h.observe().overlay_stack, ["rename"]);
    assert_eq!(h.observe().focused_id, "detail");
    h.advance_time(std::time::Duration::from_secs(1));
    h.dispatch_key_tokens("A b enter enter");
    h.read_app(|a| {
        assert_eq!(a.name, "ab");
        assert_eq!(a.memo, "x\ny");
        assert_eq!(a.commits.len(), 3);
    });
}

#[test]
fn closing_a_form_cannot_redirect_validation_to_another_record() {
    let mut h = form();
    h.dispatch_app_msg(Msg::NameDialog);
    h.dispatch_key_tokens("i shift-a n n escape escape");
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i i n v a l i d");
    h.dispatch_app_msg(Msg::Close);
    let after = h.observe();
    // If the note's correction reached the name, x would delete a letter.
    h.dispatch_key_tokens("x escape");
    h.read_app(|a| {
        assert_eq!(a.name, "Ann");
        assert_eq!(a.memo, "invalid");
        assert_eq!(a.commits.len(), 2);
    });
    assert_eq!(after.overlay_stack, ["rename"]);
    assert_eq!(after.focused_id, "detail");
    assert_eq!(after.mode_kind, "UiNormal");
    assert_ne!(after.status_msg, "Correct the note");
}

#[test]
fn closing_a_live_form_commits_its_editor_without_dismissing_it_again() {
    for composing in [false, true] {
        let mut h = form();
        h.dispatch_app_msg(Msg::Dialog);
        h.dispatch_key_tokens("i");
        if composing {
            h.compose_text("東京", None);
        } else {
            h.simulate_input("東京");
        }
        h.dispatch_app_msg(Msg::Close);
        assert!(h.observe().overlay_stack.is_empty());
        h.read_app(|a| {
            assert_eq!(a.commits, [("memo", "東京".into())]);
            assert_eq!(a.sends, 0);
        });
        h.dispatch_app_msg(Msg::Dialog);
        h.click_target("detail");
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.assert_invariants("reopen");
    }
}

#[test]
fn opening_a_field_in_the_update_that_supplies_its_draft_reads_the_new_value() {
    for (action, expected) in [
        ("worker", "replacement"),
        ("tab", "attachment"),
        ("button", "attachment"),
    ] {
        let mut h = form();
        h.dispatch_key_tokens("tab a escape escape");
        if action == "worker" {
            h.dispatch_app_msg(Msg::LoadMemo);
        } else {
            h.dispatch_key_tokens("shift-tab b u n d l e");
            if action == "tab" {
                h.dispatch_key_tokens("tab");
            } else {
                h.click_target("send");
            }
        }
        assert_eq!(h.observe().focused_id, "memo");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        h.dispatch_key_tokens("escape");
        h.read_app(|a| {
            assert_eq!(a.memo, expected, "{action}");
            assert_eq!(a.commits.last(), Some(&("memo", expected.to_owned())));
            assert_eq!(a.sends, 0);
        });
    }
}

#[test]
fn a_redirect_to_a_field_removed_in_that_update_cannot_commit_a_stale_value() {
    let mut h = form();
    h.dispatch_key_tokens("i g o n e tab");
    assert!(!h.has_target("memo"));
    h.read_app(|a| {
        assert_eq!(a.memo, "attachment");
        assert_eq!(a.commits, [("name", "gone".into())]);
    });
}

#[test]
fn a_correction_can_reopen_the_same_field_with_a_normalized_value() {
    let mut h = form();
    h.dispatch_key_tokens("i z i p tab");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    h.dispatch_key_tokens("escape");
    h.read_app(|a| assert_eq!(a.commits, [("name", "zip".into()), ("name", "ZIP".into())]));
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn a_held_letter_stays_with_the_previous_editor_across_a_worker_redirect() {
    for start in ["i", "click", "shift-tab"] {
        let mut h = form();
        match start {
            "click" => h.click_target("name"),
            "shift-tab" => h.dispatch_key_tokens("j shift-tab"),
            _ => h.dispatch_key_tokens("i"),
        }
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.dispatch_key_tokens("x");
        h.dispatch_app_msg(Msg::LoadMemo);
        assert_eq!(h.observe().focused_id, "memo");
        assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
        h.repeat_key("x");
        h.repeat_key("x");
        h.dispatch_key_tokens("escape");
        h.read_app(|a| {
            assert_eq!(
                a.commits,
                [("name", "x".into()), ("memo", "replacement".into())]
            )
        });

        h.dispatch_app_msg(Msg::OpenMemo);
        h.dispatch_key_tokens("0 x");
        h.repeat_key("x");
        h.dispatch_key_tokens("escape");
        h.read_app(|a| assert_eq!(a.memo, "placement"));
    }
}

#[test]
fn closing_a_dialog_cannot_turn_a_held_letter_into_navigation() {
    let mut h = form();
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i j");
    h.dispatch_app_msg(Msg::Close);
    assert_eq!(h.observe().focused_id, "name");
    h.repeat_key("j");
    assert_eq!(h.observe().focused_id, "name");
    h.advance_time(std::time::Duration::from_secs(1));
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "memo");
    h.read_app(|a| assert_eq!(a.commits, [("memo", "j".into())]));
}

fn edit_note(keys: &str) -> ShellTestHarness<Form> {
    let mut h = form();
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens(keys);
    h
}

#[test]
fn close_finishes_an_edit_and_dismisses_on_the_same_click() {
    for width in [320., 400., 900.] {
        let mut h = ShellTestHarness::with_viewport(Form::default(), width, 520.);
        h.dispatch_app_msg(Msg::Dialog);
        h.dispatch_key_tokens("i o k");
        h.click_target("custom:close");
        assert!(h.observe().overlay_stack.is_empty(), "{width}");
        h.read_app(|a| {
            assert_eq!(a.commits, [("memo", "ok".into())], "{width}");
            assert_eq!(a.sends, 1, "{width}");
        });
    }
}

#[test]
fn dismissal_abandons_a_form_even_when_its_draft_is_invalid() {
    for backdrop in [false, true] {
        let mut h = edit_note("i i n v a l i d");
        if backdrop {
            h.click_at(200., 5.);
        } else {
            h.click_target("custom:close");
        }
        assert!(h.observe().overlay_stack.is_empty(), "{backdrop}");
        assert_eq!(h.observe().focused_id, "name");
        assert_eq!(h.observe().mode_kind, "UiNormal");
        h.read_app(|a| {
            assert_eq!(a.commits, [("memo", "invalid".into())]);
            assert_eq!(a.sends, 1);
        });
    }
}

#[test]
fn escape_leaves_an_unchanged_correction_and_then_the_form() {
    let mut h = edit_note("i i n v a l i d escape escape");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "detail");
    h.dispatch_key_tokens("escape");
    assert!(h.observe().overlay_stack.is_empty());
    assert_eq!(h.read_app(|a| a.sends), 1);
}

#[test]
fn an_edited_correction_is_checked_again() {
    let mut h = edit_note("i i n v a l i d escape escape");
    h.dispatch_key_tokens("0 shift-c o k escape escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    // The accepted draft must not excuse the next mistake.
    h.dispatch_key_tokens("e 0 shift-c i n v a l i d escape escape");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    assert_eq!(h.observe().focused_id, "detail");
}

#[test]
fn escape_leaves_two_fields_that_reopen_each_other() {
    let mut h = form();
    // Each invalid value sends the user to the other field.
    h.dispatch_app_msg(Msg::Swap);
    h.dispatch_key_tokens("i s w a p escape escape");
    assert_eq!(h.observe().focused_id, "memo");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.read_app(|a| assert_eq!(a.commits.len(), 2));
}

#[test]
fn a_cancelled_correction_does_not_excuse_the_next_record() {
    let mut h = edit_note("i i n v a l i d escape escape");
    h.click_target("custom:close");
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i escape escape");
    assert_eq!(h.observe().focused_id, "detail");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
}

#[test]
fn an_edited_correction_that_is_still_wrong_returns_once_more() {
    let mut h = edit_note("i i n v a l i d escape escape");
    h.dispatch_key_tokens("shift-a 2 escape escape");
    assert_eq!(h.read_app(|a| a.memo.clone()), "invalid2");
    assert_eq!(h.observe().mode_badge, "VIM·NORMAL");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn visiting_a_field_never_restores_a_value_the_app_replaced() {
    for leave in ["tab", "escape escape"] {
        let mut h = form();
        h.click_target("memo");
        h.dispatch_app_msg(Msg::Arrive("newer".into()));
        h.dispatch_key_tokens(leave);
        h.read_app(|a| {
            assert_eq!(a.memo, "newer", "{leave}");
            assert!(a.commits.is_empty());
        });
    }
    // An actual edit still belongs to the user.
    let mut h = form();
    h.click_target("memo");
    h.dispatch_key_tokens("x");
    h.dispatch_app_msg(Msg::Arrive("newer".into()));
    h.dispatch_key_tokens("tab");
    h.read_app(|a| assert_eq!(a.memo, "x"));
}

#[test]
fn returning_after_escape_replaces_the_whole_value() {
    for back in ["shift-tab", "i"] {
        let mut h = form();
        h.dispatch_key_tokens("i 1 0 escape escape");
        if back == "shift-tab" {
            h.dispatch_key_tokens("tab shift-tab");
        } else {
            h.dispatch_key_tokens(back);
        }
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.dispatch_key_tokens("ctrl-u 5 escape escape");
        h.read_app(|a| assert_eq!(a.name, "5", "{back}"));
    }
}

#[test]
fn only_a_click_that_stays_on_the_backdrop_dismisses_a_dialog() {
    let mut h = edit_note("i o k escape escape");
    let panel = h.assert_overlay_visible();
    let inside = (panel.x + 20., panel.bottom() - 10.);
    let outside = (panel.x + 20., panel.y - 8.);
    for (press, release) in [(inside, outside), (outside, inside)] {
        h.press_at(press.0, press.1);
        h.release_at(release.0, release.1);
        assert_eq!(h.observe().overlay_stack.len(), 1);
    }
    h.click_at(outside.0, outside.1);
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn a_sentence_cut_short_by_the_app_never_runs_as_commands() {
    let mut h = form();
    h.click_target("name");
    h.dispatch_key_tokens("escape escape j j");
    assert_eq!(h.observe().focused_id, "send");
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i m e e t");
    h.dispatch_app_msg(Msg::Close);
    h.dispatch_key_tokens("k enter : f x");
    assert_eq!(h.observe().focused_id, "send");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().status_msg.contains("Pause to continue"));
    h.read_app(|a| {
        assert_eq!(a.memo, "meet");
        assert_eq!(a.sends, 0);
    });
    // A pause ends it. Esc was aimed at the field as well.
    h.advance_time(std::time::Duration::from_millis(800));
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.sends, 1));
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i !");
    h.dispatch_app_msg(Msg::Close);
    h.dispatch_key_tokens("x escape escape enter");
    h.read_app(|a| assert_eq!(a.sends, 1));
    h.advance_time(std::time::Duration::from_secs(1));
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.sends, 2));
    // Vim Normal commands were for the field too.
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("enter");
    h.dispatch_app_msg(Msg::Close);
    h.dispatch_key_tokens("k k");
    assert_eq!(h.observe().focused_id, "send");
    // A click names its target.
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_key_tokens("i ?");
    h.dispatch_app_msg(Msg::Close);
    h.click_target("send");
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.sends, 4));
}

#[test]
fn a_field_that_leaves_the_page_mid_sentence_takes_the_rest_with_it() {
    let mut h = form();
    h.click_target("memo");
    h.dispatch_key_tokens("m e e t");
    h.dispatch_app_msg(Msg::Name("gone".into()));
    assert!(!h.has_target("memo"));
    let focus = h.observe().focused_id;
    h.dispatch_key_tokens("j k enter i x");
    assert_eq!(h.observe().focused_id, focus);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    h.read_app(|a| {
        assert_eq!(a.memo, "meet");
        assert_eq!(a.sends, 0);
    });
}

#[test]
fn one_click_sends_when_the_correction_moves_the_button() {
    let mut h = form();
    h.click_target("name");
    h.commit_text("bad");
    h.dispatch_key_tokens("escape escape");
    let below = h.assert_target_visible("send").y;
    h.click_target("name");
    h.commit_text("ge");
    h.click_target("send");
    assert!(h.assert_target_visible("send").y < below);
    h.read_app(|a| {
        assert_ne!(a.name, "bad");
        assert_eq!(a.sends, 1);
    });
    h.click_target("send");
    h.read_app(|a| assert_eq!(a.sends, 2));
}

#[test]
fn dragging_away_from_a_button_cancels_the_click_that_saved_a_field() {
    let mut h = form();
    h.click_target("name");
    h.commit_text("Maya");
    let (x, y) = h.assert_target_visible("send").center();
    h.press_at(x, y);
    h.release_at(x, y + 80.);
    h.read_app(|a| {
        assert_eq!(a.name, "Maya");
        assert_eq!(a.sends, 0);
    });
}

#[test]
fn editing_keys_never_answer_a_dialog_that_interrupts_typing() {
    for keys in [
        "right enter",
        "left l enter",
        "down enter",
        "home enter",
        "end enter",
        "delete enter",
        "tab enter",
        "ctrl-w enter",
        "ctrl-u enter",
        "ctrl-h l enter",
    ] {
        let mut h = form();
        h.click_target("name");
        h.commit_text("Maya");
        h.dispatch_app_msg(Msg::Decide);
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().focused_id, "confirm:cancel", "{keys}");
        h.read_app(|a| assert_eq!((a.name.as_str(), a.sends), ("Maya", 0), "{keys}"));
        h.advance_time(std::time::Duration::from_secs(1));
        h.dispatch_key_tokens("l enter");
        h.read_app(|a| assert_eq!(a.sends, 1, "{keys}"));
    }
}

#[test]
fn a_command_that_asks_for_text_types_at_the_end() {
    for before in ["", "e", "e v l", "e d", "i a escape g g"] {
        let mut h = form();
        h.dispatch_app_msg(Msg::Memo("one\ntwo".into()));
        if !before.is_empty() {
            h.dispatch_key_tokens("j");
            assert_eq!(h.observe().focused_id, "memo");
            h.dispatch_key_tokens(before);
        }
        h.dispatch_app_msg(Msg::TypeMemo);
        assert_eq!(h.observe().mode_badge, "INSERT", "{before}");
        h.dispatch_key_tokens("d e l a y e d escape escape");
        h.read_app(|a| assert!(a.memo.ends_with("\ntwodelayed"), "{before}: {:?}", a.memo));
    }
}

#[test]
fn one_click_works_on_every_control_that_a_correction_moves() {
    for (id, expect) in [
        ("copy", "Basel"),
        ("urgent", "on"),
        ("bags:row:blue", "focus"),
    ] {
        let mut h = form();
        h.dispatch_app_msg(Msg::Extras);
        h.write_clipboard_text("old");
        h.click_target("name");
        h.commit_text("bad");
        h.dispatch_key_tokens("escape escape");
        h.click_target("name");
        h.commit_text("ge");
        let before = h.target_bounds(id).y;
        h.click_target(id);
        assert!(h.target_bounds(id).y < before, "{id}");
        h.read_app(|a| assert_eq!(a.urgent, id == "urgent", "{id}"));
        match expect {
            "Basel" => assert_eq!(h.clipboard_text().as_deref(), Some("Basel")),
            "on" => {}
            _ => assert_eq!(h.observe().focused_id, "bags:row:blue"),
        }
    }
}

#[test]
fn returning_to_a_field_follows_an_edit_made_outside_insert() {
    for (start, keys, expected) in [
        ("", "i a escape x escape", "Q"),
        ("", "i a escape u escape", "Q"),
        ("", "i a escape d d escape", "Q"),
        ("IC 108", "i ctrl-u I C escape u escape", ""),
        ("one", "e 0 i z escape u escape", "Qone"),
        ("one", "e 0 i z escape x escape", "Qone"),
        ("one", "e 0 i z escape escape", "zQone"),
    ] {
        for back in ["i", "tab shift-tab", "click"] {
            let mut h = form();
            if !start.is_empty() {
                h.dispatch_app_msg(Msg::Name(start.into()));
            }
            h.dispatch_key_tokens(keys);
            if back == "click" {
                h.click_target("memo");
                h.click_target("name");
            } else {
                h.dispatch_key_tokens(back);
            }
            h.commit_text("Q");
            assert_eq!(h.observe().mode_badge, "INSERT", "{keys} {back}");
            h.dispatch_key_tokens("escape escape");
            let name = h.read_app(|a| a.name.clone());
            if back != "click" && !expected.is_empty() {
                assert_eq!(name, expected, "{keys} then {back}");
            }
            assert!(name.contains('Q'), "{keys} then {back}: {name}");
        }
    }
}

#[test]
fn a_worker_cannot_turn_a_query_into_an_answer() {
    for typing in ["/ s e", ": f i l", "space space s e"] {
        let mut h = form();
        h.dispatch_key_tokens(typing);
        h.dispatch_app_msg(Msg::Decide);
        h.dispatch_key_tokens("l enter");
        h.read_app(|a| assert_eq!(a.sends, 0, "{typing}"));
        h.advance_time(std::time::Duration::from_secs(1));
        h.dispatch_key_tokens("l enter");
        h.read_app(|a| assert_eq!(a.sends, 1, "{typing}"));
    }
}

#[test]
fn letters_meant_for_a_closed_picker_do_nothing_behind_it() {
    let mut h = form();
    h.click_target("name");
    h.dispatch_key_tokens("escape escape");
    h.dispatch_app_msg(Msg::Pick);
    h.dispatch_key_tokens("b a");
    h.dispatch_app_msg(Msg::CloseList);
    h.dispatch_key_tokens("j j enter");
    h.read_app(|a| assert_eq!(a.sends, 0));
    assert_eq!(h.observe().focused_id, "name");
}

#[test]
fn an_answer_the_user_opened_takes_keys_at_once() {
    let mut h = form();
    h.dispatch_app_msg(Msg::Pick);
    h.dispatch_key_tokens("enter");
    h.read_app(|a| assert_eq!(a.sends, 1));
    h.dispatch_key_tokens("j");
    assert_ne!(h.observe().focused_id, "name");
}

#[test]
fn one_click_works_when_saving_renames_the_button() {
    let mut h = form();
    h.dispatch_app_msg(Msg::Ask);
    h.click_target("name");
    h.commit_text("Maya");
    h.click_target("send");
    assert_eq!(h.target_label("send"), "Send to Maya");
    h.read_app(|a| assert_eq!(a.sends, 1));
}

#[test]
fn asking_for_text_ends_replace_mode() {
    let mut h = form();
    h.dispatch_app_msg(Msg::Memo("one".into()));
    h.dispatch_key_tokens("j e shift-r");
    h.dispatch_app_msg(Msg::TypeMemo);
    h.dispatch_key_tokens("x y escape escape");
    h.read_app(|a| assert_eq!(a.memo, "onexy"));
}

#[test]
fn a_click_inside_a_dialog_that_shrinks_keeps_it_open() {
    for worker in [false, true] {
        let mut h = form();
        h.dispatch_app_msg(Msg::Extras);
        h.dispatch_app_msg(Msg::Memo("bad".into()));
        h.dispatch_app_msg(Msg::Dialog);
        if !worker {
            h.click_target("detail");
            h.commit_text("ge");
        }
        let card = h.assert_overlay_visible();
        let (x, y) = (card.x + card.w / 2., card.bottom() - 4.);
        h.press_at(x, y);
        if worker {
            h.dispatch_app_msg(Msg::Arrive("fine".into()));
        }
        assert!(h.assert_overlay_visible().bottom() < y, "{worker}");
        h.release_at(x, y);
        assert_eq!(h.observe().overlay_stack, ["edit"], "{worker}");
        h.click_at(5., 5.);
        assert!(h.observe().overlay_stack.is_empty(), "{worker}");
    }
}

#[test]
fn dragging_off_a_moved_cancel_keeps_the_dialog() {
    let mut h = form();
    h.dispatch_app_msg(Msg::Extras);
    h.dispatch_app_msg(Msg::Memo("bad".into()));
    h.dispatch_app_msg(Msg::Dialog);
    h.click_target("detail");
    h.commit_text("ge");
    let (x, y) = h.assert_target_visible("leave").center();
    h.press_at(x, y);
    h.release_at(5., 5.);
    assert_eq!(h.observe().overlay_stack, ["edit"]);
}

#[test]
fn cancel_leaves_a_dialog_with_an_invalid_field() {
    let mut h = form();
    h.dispatch_app_msg(Msg::Extras);
    h.dispatch_app_msg(Msg::Dialog);
    h.click_target("detail");
    h.commit_text("invalid");
    h.click_target("leave");
    assert!(h.observe().overlay_stack.is_empty());
}

#[test]
fn a_short_drag_off_a_moved_button_cancels() {
    let mut h = form();
    h.click_target("name");
    h.commit_text("bad");
    h.dispatch_key_tokens("escape escape");
    h.click_target("name");
    h.commit_text("ge");
    let (x, y) = h.assert_target_visible("send").center();
    h.press_at(x, y);
    h.release_at(x + 12., y);
    h.read_app(|a| assert_eq!((a.name.as_str(), a.sends), ("badge", 0)));
}

#[test]
fn half_a_second_is_not_yet_a_pause() {
    let mut h = form();
    h.click_target("name");
    h.commit_text("Maya");
    h.dispatch_app_msg(Msg::Decide);
    h.advance_time(std::time::Duration::from_millis(500));
    h.dispatch_key_tokens("l enter");
    h.read_app(|a| assert_eq!(a.sends, 0));
}
