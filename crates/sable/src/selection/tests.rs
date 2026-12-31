use super::*;
use crate::{
    framework::{
        LocalKeymap, SourceDocument, SourceOptions, SourceSyntax, SourceView, TextRole, TypeStyle,
    },
    testkit::ShellTestHarness,
    vim_input::read_unnamed_register,
};
use gpui::Modifiers;

struct Example {
    content: fn(&str) -> SableElement,
    show_register: bool,
}

impl ModalApp for Example {
    type Screen = &'static str;
    type Msg = ();

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "test",
            slug: "test",
            title: "Text",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
        LocalKeymap::new()
    }
    fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {}
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<()>) -> SableElement {
        SableElement::padded_fill(SableElement::fill_stack(vec![
            ui.action_button("button", "Run", None, ()),
            ui.scroll_area("reading", |ui| {
                let body = (self.content)(ui.focused_id());
                if self.show_register {
                    SableElement::stack(vec![
                        SableElement::text(format!("Register {}", ui.unnamed_register())),
                        body,
                    ])
                } else {
                    body
                }
            }),
        ]))
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("button")
    }
}

fn open(content: fn(&str) -> SableElement) -> ShellTestHarness<Example> {
    ShellTestHarness::with_viewport(
        Example {
            content,
            show_register: false,
        },
        400.,
        520.,
    )
}

#[test]
fn caret_and_clipboard_respect_extended_graphemes() {
    let mut h = open(|_| SableElement::text("e\u{301} 👩🏽‍💻 🇨🇭 東京"));
    for (keys, expected) in [
        ("v v y", "e\u{301}"),
        ("v l l v y", "👩🏽‍💻"),
        ("v l l l l v y", "🇨🇭"),
        ("v l l l l v h h ctrl-c", "👩🏽‍💻 🇨🇭"),
        ("ctrl-t $ v h ctrl-c", "東京"),
        ("v v l l v y", "e\u{301} 👩🏽‍💻 🇨🇭 東京"),
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.clipboard_text().as_deref(), Some(expected), "{keys}");
        let register = h.read_shell(|s, _| read_unnamed_register(&s.register_store).unwrap());
        assert_eq!(register, expected);
        assert_eq!(h.observe().mode_kind, "TextCursor");
        h.assert_invariants(keys);
        h.dispatch_key_tokens("escape");
    }
}

#[test]
fn visual_yank_returns_to_the_start_and_block_copy_keeps_the_caret() {
    let mut h = open(|_| SableElement::text("Platform 8 changed"));
    h.dispatch_key_tokens("ctrl-t");
    let before = h.read_shell(|s, _| s.text_caret_bounds().unwrap().center());
    h.dispatch_key_tokens("v e y");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform"));
    assert!(h.observe().status_msg.contains("Copied"));
    assert_eq!(
        h.read_shell(|s, _| s.text_caret_bounds().unwrap().center()),
        before
    );
    h.dispatch_key_tokens("w");
    assert!(h.observe().status_msg.contains("v select"));
    h.dispatch_key_tokens("v ctrl-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("8"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("$ v b ctrl-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("changed"));
    let caret = h.read_shell(|s, _| s.reading.as_ref().unwrap().vim.cursor().caret);
    assert_eq!(caret, 11);
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform 8 changed"));
    assert_eq!(
        h.read_shell(|s, _| s.reading.as_ref().unwrap().vim.cursor().caret),
        caret
    );
    h.advance_time(Duration::from_secs(11));
    assert!(h.observe().status_msg.contains("v select"));
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.observe().focused_id, "button");
}

#[test]
fn visual_yank_and_escape_match_vim_in_both_directions() {
    // Positions are zero-based grapheme indices, with no stop on newlines.
    for (keys, expected, caret) in [
        ("v e y", "Inline", 0),
        ("w v e ctrl-c", "styles", 7),
        ("$ v b y", "styles", 7),
        ("l l l v j y", "ine styles\nPlat", 3),
        ("w j v k ctrl-c", "styles\nPlatform", 7),
    ] {
        let mut h = open(|_| SableElement::text("Inline styles\nPlatform 8 changed"));
        h.dispatch_key_tokens("ctrl-t");
        h.dispatch_key_tokens(keys);
        assert_eq!(h.clipboard_text().as_deref(), Some(expected), "{keys}");
        assert_eq!(h.observe().mode_kind, "TextCursor");
        h.read_shell(|s, _| {
            let cursor = s.reading.as_ref().unwrap().vim.cursor();
            assert_eq!(cursor.caret, caret, "{keys}");
            assert!(cursor.anchor.is_none());
            assert_eq!(
                read_unnamed_register(&s.register_store).as_deref(),
                Some(expected)
            );
        });
    }
    let mut h = open(|_| SableElement::text("Inline styles"));
    h.dispatch_key_tokens("ctrl-t v e escape");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert_eq!(
        h.read_shell(|s, _| s.reading.as_ref().unwrap().vim.cursor().caret),
        5
    );
}

#[test]
fn updating_a_register_preview_keeps_the_caret_in_the_unchanged_block() {
    let mut h = open(|_| SableElement::text("Platform 8 changed"));
    h.update_shell(|s, cx| {
        s.app.show_register = true;
        cx.notify();
    });
    h.run_frame();
    h.dispatch_key_tokens("ctrl-t shift-g 0 v e y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("w v y");
    assert_eq!(h.clipboard_text().as_deref(), Some("8"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.assert_invariants("register preview follows the yank");
}

#[test]
fn a_change_inside_a_selection_cancels_it_even_if_both_ends_still_match() {
    fn blocks(middle: &str) -> SableElement {
        SableElement::stack(vec![
            SableElement::text("Start"),
            SableElement::text(middle.to_owned()),
            SableElement::text("End"),
        ])
    }
    let mut h = open(|_| blocks("Before"));
    h.dispatch_key_tokens("ctrl-t ctrl-a");
    h.update_shell(|s, cx| {
        s.app.content = |_| blocks("After");
        cx.notify();
    });
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().status_msg.contains("Text changed"));
}

#[test]
fn text_toggle_requires_control_alone_and_ignores_auto_repeat() {
    let mut h = open(|_| SableElement::text("Platform 8 changed"));
    for (keys, mode) in [
        ("", "UiNormal"),
        ("ctrl-t v e", "TextSelection"),
        ("ctrl-t", "UiNormal"),
    ] {
        h.dispatch_key_tokens(keys);
        for (modifiers, is_held) in [
            (
                Modifiers {
                    shift: true,
                    ..Modifiers::control()
                },
                false,
            ),
            (
                Modifiers {
                    alt: true,
                    ..Modifiers::control()
                },
                false,
            ),
            (Modifiers::control(), true),
        ] {
            let event = KeyDownEvent {
                keystroke: Keystroke {
                    key: "t".into(),
                    key_char: None,
                    modifiers,
                },
                is_held,
                prefer_character_input: false,
            };
            h.update_shell(|s, cx| s.handle_text_key(&event, cx));
            assert_eq!(h.observe().mode_kind, mode, "{event:?}");
        }
    }
}

#[test]
fn escape_backs_up_one_step_and_the_text_toggle_always_returns_to_controls() {
    let mut h = open(|_| SableElement::text("Platform 8 changed"));
    h.dispatch_key_tokens("ctrl-t v e");
    for key in ["g", "?", "f"] {
        h.dispatch_key_tokens(key);
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().mode_kind, "TextSelection", "{key}");
        assert!(h.observe().active_hints.is_empty());
        assert!(h.observe().status_msg.contains("Esc clear"));
    }
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("escape");
    assert_eq!(h.observe().mode_kind, "UiNormal");
    for keys in [
        "ctrl-t v e f ctrl-t",
        "ctrl-t v ? ctrl-t",
        "ctrl-t g ctrl-t",
        "ctrl-t v e ctrl-t",
    ] {
        h.dispatch_key_tokens(keys);
        assert_eq!(h.observe().mode_kind, "UiNormal", "{keys}");
        assert_eq!(h.observe().focused_id, "button");
    }
}

#[test]
fn whitespace_in_the_reading_pane_does_not_exit() {
    let mut h = open(|_| SableElement::text("Short"));
    h.dispatch_key_tokens("ctrl-t v e");
    let (gap, button) = h.read_shell(|s, _| {
        let doc = s.bounds_book.text.document(PaneId::Main);
        let last = doc.cells.last().unwrap().rect;
        let (x, y) = s.bounds_book.get("button").unwrap().center();
        (
            point(px(last.right() + 18.), px(last.center().1)),
            point(px(x), px(y)),
        )
    });
    h.cx.simulate_click(gap, Modifiers::default());
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.cx.simulate_click(button, Modifiers::default());
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "UiNormal");
}

#[test]
fn ordinary_click_preserves_navigation_and_drags_work_in_both_directions() {
    let mut h = open(|_| SableElement::text("Platform 8 changed"));
    let (start, end) = h.read_shell(|s, _| {
        let doc = s.bounds_book.text.document(PaneId::Main);
        let a = doc.cells[0].rect;
        let b = doc.cells[7].rect;
        (
            point(px(a.x + 0.1), px(a.center().1)),
            point(px(b.right() - 0.1), px(b.center().1)),
        )
    });
    h.cx.simulate_click(start, Modifiers::default());
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "UiNormal");
    for (a, b) in [(start, end), (end, start)] {
        h.cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
        h.cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
        h.cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
        h.run_frame();
        assert_eq!(h.observe().mode_kind, "TextSelection");
        h.dispatch_key_tokens("ctrl-c");
        assert_eq!(h.clipboard_text().as_deref(), Some("Platform"));
        assert_eq!(h.observe().mode_kind, "TextCursor");
        h.dispatch_key_tokens("escape");
        assert_eq!(h.observe().focused_id, "button");
    }
}

#[test]
fn dragging_past_the_end_of_a_short_line_stays_on_that_line() {
    let mut h = open(|_| {
        SableElement::text("Longer line above the target\nsector C.\nLonger line below the target")
    });
    let (first, last) = h.read_shell(|s, _| {
        let doc = s.bounds_book.text.document(PaneId::Main);
        let start = doc.cell_at(doc.text.find("sector C.").unwrap());
        (doc.cells[start].rect, doc.cells[start + 8].rect)
    });
    for y in [first.y + 1., first.center().1, first.bottom() - 1.] {
        let a = point(px(first.x + 0.1), px(y));
        let b = point(px(last.right() + 72.), px(y));
        h.cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
        h.cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
        h.cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
        h.run_frame();
        h.dispatch_key_tokens("ctrl-c");
        assert_eq!(h.clipboard_text().as_deref(), Some("sector C."), "{y}");
        h.dispatch_key_tokens("escape");
    }
}

#[test]
fn moving_vertically_keeps_the_preferred_column_across_a_short_line() {
    let mut h = open(|_| {
        SableElement::text("first long long long long line\nx\nthird long long long long line")
    });
    h.dispatch_key_tokens("v $ j v y");
    assert_eq!(h.clipboard_text().as_deref(), Some("x"));
    h.dispatch_key_tokens("escape v $ j j v ? escape y");
    assert_eq!(h.clipboard_text().as_deref(), Some("e"));
}

#[test]
fn horizontal_source_tracks_the_caret_and_preserves_the_original_line() {
    const LINE: &str = "fn delayed(departure: &Departure, expected: &str) -> bool { departure.platform != expected }";
    let mut h = open(|_| SableElement::source("sample", LINE, SourceView::Pan(0), 1.));
    h.resize(340., 330.);
    assert_eq!(h.observe().horizontal_scroll["sample"].offset_px, 0.);
    h.dispatch_key_tokens("ctrl-t $");
    let end = &h.observe().horizontal_scroll["sample"];
    assert!(end.max_offset_px > 100.);
    assert!((end.max_offset_px - end.offset_px).abs() < 8.);
    h.assert_invariants("end of a long source line");
    h.dispatch_key_tokens("v 0 y");
    assert_eq!(h.clipboard_text().as_deref(), Some(LINE));
    assert_eq!(h.observe().horizontal_scroll["sample"].offset_px, 0.);
    h.resize(1500., 330.);
    assert_eq!(h.observe().horizontal_scroll["sample"].max_offset_px, 0.);
    h.assert_invariants("the source now fits");
}

#[test]
fn the_preferred_column_moves_with_the_source_during_horizontal_scrolling() {
    const SOURCE: &str = "{\n  \"notice\": \"Use the west footbridge to reach platform 8 for the train to Basel SBB.\"\n}";
    for motion in ["k j", "j k"] {
        let mut h = open(|_| SableElement::source("sample", SOURCE, SourceView::Pan(0), 1.));
        h.dispatch_key_tokens("ctrl-t g g j $");
        let end = h.observe().horizontal_scroll["sample"].offset_px;
        assert!(end > 100.);
        h.dispatch_key_tokens(motion);
        assert!((h.observe().horizontal_scroll["sample"].offset_px - end).abs() < 1.);
        h.dispatch_key_tokens("v 0 y");
        assert_eq!(h.clipboard_text().as_deref(), SOURCE.lines().nth(1));
        h.assert_invariants("round trip through a shorter line");
    }
}

#[test]
fn a_prose_tab_separates_digits_and_copies_as_a_single_character() {
    const TEXT: &str = "“1\t2”\nZürich\tHB";
    let mut h = open(|_| SableElement::typeset(TextRole::Body, TEXT));
    h.read_shell(|s, _| {
        let doc = s.bounds_book.text.document(PaneId::Main);
        let gap = doc.cells[2].rect.w;
        assert!(gap >= doc.cells[1].rect.w, "Prose tab width {gap}");
    });
    h.dispatch_key_tokens("ctrl-t g g 0 l l v y");
    assert_eq!(h.clipboard_text().as_deref(), Some("\t"));
    h.dispatch_key_tokens("l v y");
    assert_eq!(h.clipboard_text().as_deref(), Some("2"));
    h.dispatch_key_tokens("ctrl-a y");
    assert_eq!(h.clipboard_text().as_deref(), Some(TEXT));
}

#[test]
fn visual_line_breaks_are_never_added_to_copied_text() {
    const CODE: &str =
        "\tlet stop = departures.lookup(\"Zürich HB\", \"Basel SBB\");\n\n    print(stop);\n";
    const MIXED: &str = "القطار IC 108 إلى بازل يغادر من الرصيف ٨ الساعة 07:18\nרכבת IC 108 לבזל יוצאת מרציף 8 בשעה 07:18";
    for (mut h, expected) in [
        (
            open(|_| SableElement::source("example", CODE, SourceView::Wrap, 1.35)),
            CODE,
        ),
        (
            open(|_| SableElement::source("example", CODE, SourceView::Pan(4), 1.35)),
            CODE,
        ),
        (open(|_| TypeStyle::new(TextRole::Title).text(MIXED)), MIXED),
    ] {
        h.dispatch_key_tokens("v y");
        assert_eq!(h.clipboard_text().as_deref(), Some(expected));
        h.dispatch_key_tokens("ctrl-a y");
        assert_eq!(h.clipboard_text().as_deref(), Some(expected));
    }
}

#[test]
fn highlighted_source_copies_original_bytes_after_reflow() {
    const LINE: &str = "\tlet stop = departures.lookup(\"Zürich HB\", \"Basel SBB\", departure.station, scheduled_time);";
    const BLOCK: &str = "/* Zürich HB\r\n\r\nBasel SBB */\n\tlet stop = departures.lookup(departure.station, scheduled_time);\r\n";
    for (mut h, expected) in [
        (
            open(|_| {
                SableElement::source_with_options(
                    "code",
                    BLOCK,
                    SourceOptions {
                        syntax: SourceSyntax::Rust,
                        ..Default::default()
                    },
                )
            }),
            BLOCK,
        ),
        (
            open(|_| {
                SourceDocument::new(LINE, SourceSyntax::Rust)
                    .render_line(0, TypeStyle::new(TextRole::Code))
                    .unwrap()
            }),
            LINE,
        ),
    ] {
        h.resize(1280., 700.);
        h.dispatch_key_tokens("ctrl-t ctrl-a");
        h.resize(360., 520.);
        h.dispatch_key_tokens("y");
        assert_eq!(h.clipboard_text().as_deref(), Some(expected));
    }
}

#[test]
fn wrapped_code_and_diff_copy_original_bytes_without_line_numbers() {
    const CONTENT: &str = "\n+one\r\n\n-two\n";
    for mut h in [
        open(|_| SableElement::diff(CONTENT)),
        open(|_| SableElement::code_block("patch", CONTENT)),
    ] {
        h.dispatch_key_tokens("ctrl-t y");
        assert_eq!(h.clipboard_text().as_deref(), Some(CONTENT));
        for keys in ["ctrl-a y", "shift-g v g g y"] {
            h.dispatch_key_tokens(keys);
            assert_eq!(h.clipboard_text().as_deref(), Some(CONTENT), "{keys}");
            assert_eq!(
                h.read_shell(|s, _| s.reading.as_ref().unwrap().vim.cursor().caret),
                0
            );
        }
    }
}

#[test]
fn resizing_reveals_the_same_text_and_replacement_cancels_a_stale_range() {
    let mut h = open(|_| {
        SableElement::text(
            (0..30)
                .map(|i| format!("Line {i}"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    });
    h.resize(1000., 1060.);
    h.dispatch_key_tokens("v shift-g v b");
    h.resize(400., 450.);
    assert!(h.observe().content_scroll["reading"].offset_px > 0.);
    assert!(h.read_shell(|s, _| s.text_caret_bounds().is_some()));
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("29"));
    assert_eq!(h.observe().mode_kind, "TextCursor");
    assert!(h.observe().content_scroll["reading"].offset_px > 0.);
    h.dispatch_key_tokens("g g pagedown");
    assert!(h.read_shell(|s, _| s.text_caret_bounds().is_some()));
    h.dispatch_key_tokens("g g v shift-g");
    h.update_shell(|s, cx| {
        s.app.content = |_| SableElement::text("Replacement");
        cx.notify();
    });
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert_eq!(h.clipboard_text().as_deref(), Some("29"));
    assert_eq!(h.observe().focused_id, "button");
    h.assert_invariants("replacement does not copy stale content");
}

#[test]
fn a_wrapped_token_stays_selected_across_reflow() {
    const SOURCE: &str = "let destination = query.lookup(service_id, departure.station, local_time).unwrap_or_else(fallback);";
    let mut h = open(|_| SableElement::source("snippet", SOURCE, SourceView::Wrap, 1.35));
    h.resize(1700., 800.);
    // In Vim, the trailing punctuation ");" is a separate word.
    h.dispatch_key_tokens("v shift-g b b v e");
    h.resize(400., 470.);
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("fallback"));
}

#[test]
fn holding_a_drag_at_the_edge_scrolls_until_release() {
    let mut h = open(|_| {
        SableElement::text(
            (0..80)
                .map(|i| format!("Row {i}"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    });
    let (start, edge) = h.read_shell(|s, _| {
        let doc = s.bounds_book.text.document(PaneId::Main);
        let a = doc.cells[0].rect;
        let bottom = doc.blocks[0].scroll.as_ref().unwrap().bounds().bottom();
        (
            point(px(a.x + 0.1), px(a.center().1)),
            point(px(a.x + 20.), bottom - px(1.)),
        )
    });
    h.cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    // A first motion mounts the reading layer. Further events must reach
    // it while the button is still held, before the eventual mouse-up.
    h.cx.simulate_mouse_move(
        point(start.x + px(18.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "TextSelection");
    h.cx.simulate_mouse_move(edge, MouseButton::Left, Modifiers::default());
    h.run_frame();
    assert_eq!(h.observe().mode_kind, "TextSelection");
    for _ in 0..8 {
        h.advance_time(Duration::from_millis(35));
    }
    let offset = h.observe().content_scroll["reading"].offset_px;
    assert!(offset > 50., "{offset}");
    h.cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
    h.advance_time(Duration::from_millis(250));
    assert_eq!(h.observe().content_scroll["reading"].offset_px, offset);
    h.dispatch_key_tokens("ctrl-c");
    assert!(
        h.clipboard_text()
            .unwrap()
            .starts_with("Row 0\nRow 1\nRow 2")
    );
    h.assert_invariants("drag released");
}

#[test]
fn a_preview_derived_from_focus_keeps_the_same_item_while_reading() {
    let mut h = open(|focused| SableElement::text(format!("Preview for {focused}")));
    h.dispatch_key_tokens("v");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Preview for button"));
}

#[test]
fn double_click_selects_a_word_triple_click_a_block_and_shift_click_extends() {
    let mut h = open(|_| SableElement::text("Platform 8 changed"));
    let click = |h: &mut ShellTestHarness<Example>, index, count, shift| {
        let position = h.read_shell(|s, _| {
            let doc = s.bounds_book.text.document(PaneId::Main);
            let cell: &document::Cell = &doc.cells[index];
            let (x, y) = cell.rect.center();
            point(px(x), px(y))
        });
        let modifiers = Modifiers {
            shift,
            ..Default::default()
        };
        h.cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: count,
            first_mouse: false,
        });
        h.cx.simulate_mouse_up(position, MouseButton::Left, modifiers);
        h.run_frame();
    };
    click(&mut h, 3, 2, false);
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform"));
    click(&mut h, 9, 3, false);
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform 8 changed"));
    h.dispatch_key_tokens("0");
    click(&mut h, 9, 1, true);
    h.dispatch_key_tokens("ctrl-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("Platform 8"));
}

#[test]
fn jump_labels_track_visible_blocks_after_resize() {
    let mut h = open(|_| {
        SableElement::stack(
            (0..25)
                .map(|i| SableElement::text(format!("Item {i}")))
                .collect(),
        )
    });
    h.resize(1000., 1150.);
    h.dispatch_key_tokens("v f");
    assert_eq!(h.observe().active_hints.len(), 25);
    h.resize(400., 430.);
    assert!(h.hint_keys_for("text:24").is_none());
    assert!(h.hint_keys_for("text:0").is_some());
    let shortcut = h.hint_keys_for("text:3").unwrap();
    h.dispatch_key_tokens(&shortcut);
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Item 3"));
}

#[test]
fn a_selection_in_repeated_text_follows_its_neighbors_or_ends() {
    fn blocks(lines: &[&'static str]) -> SableElement {
        SableElement::stack(lines.iter().map(|s| SableElement::text(*s)).collect())
    }
    for copied in [Some("Gate shut\nQuee"), None] {
        let mut h = open(|_| blocks(&["Gate shut", "Gate shut", "Queen seen"]));
        h.dispatch_key_tokens("ctrl-t g g j v e");
        assert_eq!(h.observe().mode_kind, "TextSelection");
        let follows = copied.is_some();
        h.update_shell(move |s, cx| {
            s.app.content = if follows {
                |_| blocks(&["Gate shut", "Gate shut", "Gate shut", "Queen seen"])
            } else {
                |_| blocks(&["Gate shut", "Queen seen", "Gate shut", "Gate shut"])
            };
            cx.notify();
        });
        h.run_frame();
        if let Some(copied) = copied {
            h.dispatch_key_tokens("j y");
            assert_eq!(h.clipboard_text().as_deref(), Some(copied));
        } else {
            assert_eq!(h.observe().mode_kind, "UiNormal");
        }
    }
}
