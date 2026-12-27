#![cfg(feature = "testkit")]

use SableElement as El;
use proptest::prelude::*;
use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Kind {
    #[default]
    OneLine,
    Lines,
    /// One line until someone types in it.
    LinesInUse,
    /// As many rows as the text has lines, up to four.
    Grows,
}

#[derive(Default)]
struct Note {
    kind: Kind,
    draft: String,
    in_dialog: bool,
}

#[derive(Clone)]
enum Msg {
    Open,
    Kind(Kind),
    Draft(String),
    Both(Kind, String),
    Edit,
    Close,
}

impl Note {
    fn form(&self, ui: &mut UiFrame<'_, Msg>) -> El {
        let note = ui.vim_editor("note", &self.draft);
        let is_one_line = match self.kind {
            Kind::OneLine => true,
            Kind::Lines | Kind::Grows => false,
            Kind::LinesInUse => note.mode().is_none(),
        };
        let field = if is_one_line {
            note.single_line(ui, "Note", Msg::Draft)
        } else if self.kind == Kind::Grows {
            let rows = note.value().split('\n').count().min(4);
            note.multiline_rows(ui, "Note", rows, Msg::Draft)
        } else {
            note.multiline(ui, "Note", Msg::Draft)
        };
        let live = ui.region("live", El::text(format!("[{}]", note.value())));
        let done = ui.action_button("done", "Done", None, Msg::Close);
        El::stack(vec![field, live, done])
    }
}

impl ModalApp for Note {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "note",
            slug: "note",
            title: "Note",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Open => {
                self.in_dialog = true;
                let form = CustomModalSpec::live("Note", Msg::Close, Self::form);
                ctx.open_modal(OverlayId::new("form"), form, "note");
            }
            Msg::Kind(kind) => self.kind = kind,
            Msg::Draft(text) => self.draft = text,
            Msg::Both(kind, text) => (self.kind, self.draft) = (kind, text),
            Msg::Edit => ctx.enter_vim_field("note"),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        if self.in_dialog {
            return El::text("Behind the form");
        }
        self.form(ui)
    }
}

fn note(kind: Kind, draft: &str) -> ShellTestHarness<Note> {
    let draft = draft.to_owned();
    let app = Note {
        kind,
        draft,
        in_dialog: false,
    };
    ShellTestHarness::with_viewport(app, 700., 500.)
}

fn draft(h: &mut ShellTestHarness<Note>) -> String {
    h.read_app(|app| app.draft.clone())
}

fn height(h: &mut ShellTestHarness<Note>) -> f32 {
    h.assert_target_visible("note").h
}

#[test]
fn a_message_box_of_one_row_grows_with_its_lines() {
    let mut h = note(Kind::Grows, "");
    let one = height(&mut h);
    h.dispatch_app_msg(Msg::Kind(Kind::OneLine));
    let line = height(&mut h);
    assert!((one - line).abs() < 8., "{one} beside {line} of one line");
    h.dispatch_app_msg(Msg::Kind(Kind::Grows));
    h.click_target("note");
    let mut heights = Vec::new();
    for text in ["a", "b", "c", "d", "e"] {
        if !heights.is_empty() {
            h.dispatch_key_tokens("enter");
        }
        h.simulate_input(text);
        heights.push(height(&mut h));
    }
    assert_eq!(heights[0], one);
    assert!(
        heights[..4].is_sorted_by(|a, b| a + 10. < *b),
        "{heights:?}"
    );
    assert_eq!(heights[4], heights[3]);
    h.assert_invariants("four rows");
    h.click_target("done");
    assert_eq!(draft(&mut h), "a\nb\nc\nd\ne");
    h.dispatch_app_msg(Msg::Draft(String::new()));
    assert_eq!(height(&mut h), one);
}

#[test]
fn a_field_takes_lines_while_it_is_typed_in() {
    for in_dialog in [false, true] {
        let mut h = note(Kind::OneLine, "");
        if in_dialog {
            h.dispatch_app_msg(Msg::Open);
        }
        h.click_target("note");
        h.simulate_input("onetwo");
        h.dispatch_key_tokens("left left left");
        h.dispatch_app_msg(Msg::Kind(Kind::Lines));
        assert_eq!(h.region_text("live"), "[onetwo]");
        assert_eq!(h.observe().focused_id, "note");
        h.simulate_input("-");
        h.dispatch_key_tokens("enter");
        h.simulate_input("and ");
        h.click_target("done");
        assert_eq!(draft(&mut h), "one-\nand two", "dialog {in_dialog}");
        h.assert_invariants("lines");
    }
}

#[test]
fn a_field_of_one_line_of_text_goes_back_to_one_line() {
    let mut h = note(Kind::Lines, "");
    h.click_target("note");
    let tall = height(&mut h);
    h.simulate_input("onetwo");
    h.dispatch_key_tokens("left left left");
    h.dispatch_app_msg(Msg::Kind(Kind::OneLine));
    assert!(height(&mut h) < tall);
    h.simulate_input("-");
    h.dispatch_key_tokens("enter");
    assert_eq!(draft(&mut h), "one-two");
    h.assert_invariants("one line");
}

#[test]
fn a_draft_keeps_its_line_breaks_when_the_field_opens() {
    let text = "first\nsecond\n\nlast";
    let mut h = note(Kind::LinesInUse, text);
    h.click_target("note");
    h.click_target("done");
    assert_eq!(draft(&mut h), text);
    h.dispatch_key_tokens("g i");
    h.simulate_input("!");
    h.dispatch_key_tokens("escape escape");
    let now = draft(&mut h);
    assert_eq!(now.replace('!', ""), text);
    assert_eq!(now.matches('!').count(), 1);

    // The field takes a letter before it is drawn again.
    let mut h = note(Kind::OneLine, text);
    h.click_target("note");
    h.dispatch_key_tokens("home");
    h.simulate_input("The ");
    h.dispatch_app_msg(Msg::Kind(Kind::Lines));
    h.simulate_input("very ");
    h.click_target("done");
    assert_eq!(draft(&mut h), "The very first\nsecond\n\nlast");
}

#[test]
fn an_idle_field_shows_the_lines_of_its_draft() {
    let mut h = note(Kind::OneLine, "one\ntwo");
    h.dispatch_app_msg(Msg::Kind(Kind::Lines));
    h.click_target("note");
    h.dispatch_key_tokens("ctrl-end");
    h.simulate_input("!");
    h.click_target("done");
    let now = draft(&mut h);
    assert_eq!(now.replace('!', ""), "one\ntwo");
}

#[test]
fn a_field_with_line_breaks_does_not_become_one_line() {
    let names_field = |h: &mut ShellTestHarness<Note>| {
        let errors = h.observe().invariant_errors;
        errors
            .iter()
            .any(|e| e.contains("`note`") && e.contains("multiline"))
    };
    let mut h = note(Kind::Lines, "");
    h.click_target("note");
    h.simulate_input("one");
    h.dispatch_key_tokens("enter");
    h.simulate_input("two");
    h.dispatch_app_msg(Msg::Kind(Kind::OneLine));
    assert!(names_field(&mut h));
    h.simulate_input("!");
    h.click_target("done");
    assert_eq!(draft(&mut h), "one\ntwo!");
    assert!(names_field(&mut h));
    h.dispatch_app_msg(Msg::Draft("short".into()));
    h.assert_invariants("one line fits again");

    let mut h = note(Kind::Lines, "");
    h.dispatch_app_msg(Msg::Both(Kind::OneLine, "one\ntwo".into()));
    assert!(names_field(&mut h));
}

#[test]
fn a_composition_goes_on_when_the_field_changes_its_kind() {
    let cases = [
        (Kind::OneLine, Kind::Lines, ""),
        (Kind::Lines, Kind::OneLine, ""),
        (Kind::OneLine, Kind::Lines, "a\nb"),
    ];
    for (from, to, text) in cases {
        for keys in ["home", "home right", "end"] {
            let mut h = note(from, text);
            h.click_target("note");
            h.dispatch_key_tokens(keys);
            h.compose_text("ni", None);
            h.dispatch_app_msg(Msg::Kind(to));
            h.compose_text("nih", None);
            h.commit_text("\u{4f60}");
            h.simulate_input("!");
            h.click_target("done");
            let place = match (text, keys) {
                ("", _) | (_, "home") => 0,
                (_, "end") => text.len(),
                _ => 1,
            };
            let wanted = format!("{}\u{4f60}!{}", &text[..place], &text[place..]);
            assert_eq!(draft(&mut h), wanted, "{from:?} to {to:?} at {keys}");
        }
    }
}

#[test]
fn undo_goes_on_when_the_field_changes_its_kind() {
    let text = "one\ntwo";
    for (keys, changed) in [
        ("0 x x", "e\ntwo"),
        ("0 w x", "one\nwo"),
        ("0 l d 2 e", "o"),
    ] {
        let mut h = note(Kind::OneLine, text);
        h.dispatch_app_msg(Msg::Edit);
        h.dispatch_key_tokens(keys);
        h.dispatch_app_msg(Msg::Kind(Kind::Lines));
        let live = |h: &mut ShellTestHarness<Note>| h.region_text("live");
        assert_eq!(live(&mut h), format!("[{changed}]"), "{keys}");
        h.dispatch_key_tokens("u u");
        assert_eq!(live(&mut h), format!("[{text}]"), "{keys}");
        h.dispatch_key_tokens("ctrl-r ctrl-r");
        assert_eq!(live(&mut h), format!("[{changed}]"), "{keys}");
        assert_eq!(h.observe().mode_badge, "VIM\u{b7}NORMAL");
        h.dispatch_key_tokens("escape");
        assert_eq!(draft(&mut h), changed);
        h.assert_invariants(keys);
    }
}

#[test]
fn one_undo_takes_back_what_was_typed_through_a_change_of_kind() {
    let mut h = note(Kind::OneLine, "one\ntwo");
    h.click_target("note");
    h.dispatch_key_tokens("home");
    h.simulate_input("ab");
    h.dispatch_app_msg(Msg::Kind(Kind::Lines));
    h.simulate_input("cd");
    assert_eq!(h.region_text("live"), "[abcdone\ntwo]");
    h.dispatch_key_tokens("escape u");
    assert_eq!(h.region_text("live"), "[one\ntwo]");
}

#[test]
fn a_selection_goes_on_when_the_field_changes_its_kind() {
    for (keys, left) in [("0 v l l", "\ntwo"), ("0 v w", "wo"), ("$ v b", "one\n")] {
        let mut h = note(Kind::OneLine, "one\ntwo");
        h.dispatch_app_msg(Msg::Edit);
        h.dispatch_key_tokens(keys);
        let badge = h.observe().mode_badge;
        h.dispatch_app_msg(Msg::Kind(Kind::Lines));
        assert_eq!(h.observe().mode_badge, badge);
        h.dispatch_key_tokens("d");
        assert_eq!(h.region_text("live"), format!("[{left}]"), "{keys}");
        h.dispatch_key_tokens("u");
        assert_eq!(h.region_text("live"), "[one\ntwo]", "{keys}");
        h.dispatch_key_tokens("escape");
        h.assert_invariants(keys);
    }
}

#[test]
fn typing_goes_on_where_it_stopped_after_a_change_of_kind() {
    for steps in 0..8 {
        for text in ["", "ab"] {
            let typed = [Kind::OneLine, Kind::Lines].map(|kind| {
                let mut h = note(Kind::OneLine, "one\ntwo");
                h.click_target("note");
                h.dispatch_key_tokens("home");
                (0..steps).for_each(|_| h.dispatch_key_tokens("right"));
                h.simulate_input(text);
                h.dispatch_key_tokens("escape escape");
                h.dispatch_app_msg(Msg::Kind(kind));
                h.dispatch_key_tokens("i");
                h.simulate_input("c");
                h.region_text("live").replace('\n', " ")
            });
            assert_eq!(typed[1], typed[0], "{steps} {text}");
        }
    }
}

const EDITS: [&str; 14] = [
    "x",
    "d w",
    "w",
    "b",
    "0",
    "$",
    "y w",
    "p",
    "shift-d",
    "u",
    "ctrl-r",
    "i a b escape",
    "c w c escape",
    "v l d",
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    /// A field that stays one line shows the same text at every step of the
    /// history, and the first step has the breaks of the app's text.
    #[test]
    fn the_history_is_the_same_after_a_change_of_kind(
        edits in prop::collection::vec(prop::sample::select(&EDITS[..]), 0..14),
        steps in prop::collection::vec(prop::sample::select(vec!["u", "u u", "ctrl-r"]), 0..12),
    ) {
        let text = "one\ntwo a\n\nb three\n";
        let mut fields = [(); 2].map(|()| {
            let mut h = note(Kind::OneLine, text);
            h.dispatch_app_msg(Msg::Edit);
            for keys in &edits {
                h.dispatch_key_tokens(keys);
            }
            h
        });
        let [changed, same] = &mut fields;
        changed.dispatch_app_msg(Msg::Kind(Kind::Lines));
        let flat = |h: &mut ShellTestHarness<Note>| h.region_text("live").replace('\n', " ");
        prop_assert_eq!(flat(changed), flat(same));
        for keys in steps {
            changed.dispatch_key_tokens(keys);
            same.dispatch_key_tokens(keys);
            prop_assert_eq!(flat(changed), flat(same), "{}", keys);
        }
        for _ in 0..40 {
            changed.dispatch_key_tokens("u");
        }
        prop_assert_eq!(changed.region_text("live"), format!("[{text}]"));
    }
}
