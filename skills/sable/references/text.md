# TypeStyle, text selection and source_with_options

Use `SableElement::typeset` for a single `TextRole`. Use one paragraph for a sentence. A `row` inserts gaps and splits the wrapping context. `TypeStyle { tone: Some(SableTone::Neutral), ..style }` recolors it.

```rust
use sable::prelude::*;

let sentence = TypeStyle::new(TextRole::Body).paragraph(vec![
    TextSpan::new(SpanStyle::Plain, "Rename "),
    TextSpan::new(SpanStyle::Code, "old.rs"),
    TextSpan::new(SpanStyle::Strong, " before merging."),
]);
let json = SableElement::source_with_options("record", "{\"n\":7}\n", SourceOptions {
    syntax: SourceSyntax::Json,
    numbered: Some(CodeBlockOptions::new().mark_lines(1..=1)),
    ..Default::default()
});
let _body = SableElement::reading_column(SableElement::stack(vec![sentence, json]));
```

- Choose `TextFit::Middle` when the suffix distinguishes filenames. `End` keeps the prefix, `Clamp(2)` limits paragraph height. Provide a full-value action. A caret reads the displayed preview.
- Drag beyond a short wrapped line. Check [clipboard bytes](driver.md) for the last word on that line, then drag back across the wrap.
- `ui.link_paragraph("notice", style, vec![TextSpan::new(SpanStyle::Plain, "Read ").into(), ParagraphSpan::link("why", "the reason", Msg::Why)])` gives every link its own focus as `notice:why`. Enter or a click sends its message and `yy` copies its words. `ParagraphSpan::link_spans(key, spans, msg)` can mark some of its words. Other text only drags and copies.
- Compare `TypeWeight` on identical words. Inspect `style.font_report(sample)` and actual glyphs. Use `TypeAlign`, `FigureStyle::Tabular`, `column` and `baseline` for changing numbers. Test combining marks, emoji and mixed-direction digits. Byte equality cannot establish reading order.
- `SourceView::Wrap` keeps continuations at the text margin with a blank gutter. `Pan(0)` starts at column zero. When a line overflows, a bar below it takes focus as `scroll-x:<id>`: `h` `l` scroll, `0` `$` go to the ends. Add no arrow buttons. `SourceSyntax::{Plain, Json, Diff}` affects presentation. Parse separately for validation.

Test `Ctrl+t`, `f`, a backward selection and `y`. Check copied bytes including tabs and final newline. Select one character again to check the landing position. Click an editable field after a drag or yank. The first typed letter must reach the draft. A click on an action during text mode just exits. See [modes](modes.md) and [native clipboard tests](driver.md).
