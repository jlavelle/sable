# Live text and Vim editing

Bind `ui.vim_editor` once for live preview or validation.

```rust
use sable::prelude::*;
use SableElement as El;

#[derive(Clone)]
enum Msg { Changed(String), Save }

fn form(ui: &mut UiFrame<Msg>, draft: &str, saved: &str) -> El {
    let name = ui.vim_editor("name", draft).required();
    let input = name.single_line(ui, "Name", Msg::Changed);
    let hint = match name.mode() {
        None if ui.focused_id() == "name" => "Enter to type",
        None => "Save applies the draft",
        Some(EmbeddedVimSubmode::Normal) => "i to insert",
        Some(EmbeddedVimSubmode::Insert) => "Ctrl+v to paste",
        Some(_) => "Esc steps back",
    };
    let preview = El::text(format!("{} · {hint}", name.value()));
    let mut rows = vec![
        El::field("Name", None, input),
        ui.region("preview", preview),
    ];
    if name.value() != saved {
        rows.push(ui.submit_button("save", "Save", Msg::Save));
    }
    El::stack(rows)
}
```

`El::field` paints a label and an error line. Pass `Some(" ")` to reserve it. `name.placeholder("Ada")` shows while empty and idle. Use `multiline` for line breaks or `name.multiline_rows(ui, "Notes", 3, Msg::Changed)` for a resizable field. Plain inputs use `ui.vim_field(id, label, draft, multiline, on_commit)`. `editing_value(id)` and `editing_mode(id)` return `None` when idle.

Click an idle field, or press Enter, `i` or `f` and its tag, to type. `cc`, `dd`, `p`, `Ctrl+a` and `Ctrl+x` change it in place through the same `on_commit`, and `u` sends the old value back. Put the record in the ID, like `note:{id}`. In one line, Enter again keeps the text and leaves. `e` and `ctx.enter_vim_field(id)` open Vim Normal. Esc steps back through it. `ctx.type_in_field(id)` types at the end.

`required()` lets `]r` find an empty field. `error(Some("Use a name"))` lets `]e` find a wrong one. Give each page or dialog one `ui.submit_button`, which `Ctrl+Enter` presses from any field. `gi` returns to the last field.

Register in form order. Tab and Shift+Tab commit and move within the pane or dialog. Fields start Insert.

Save commits first. Validate the draft in `update` and open the first invalid field with `ctx.enter_vim_field`. Moving an active editor keeps its buffer. Removal delivers to the original callback. Bind the [owner](list-detail.md) there.

[Test](testing.md) edits from Insert, a dialog and a path through Esc. Use `0C` with `"Cafe\u{301}"`, Esc and `0 .`. Idle, `Ctrl+c` keeps spaces.
