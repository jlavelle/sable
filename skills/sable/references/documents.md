# Long documents with list_with

`ui.list_with` draws each row with `ui`, so it can hold links, buttons and fields. It is a [table](collections.md).

```rust
use sable::prelude::*;
use SableElement as El;

#[derive(Clone)]
struct Line { id: u64, text: String }

impl ModalItem for Line {
    type Key = u64;
    fn item_key(&self) -> u64 { self.id }
    fn yank_item(&self) -> YankPayload { YankPayload::line(&self.text) }
    fn search_haystack(&self) -> String { self.text.clone() }
}

#[derive(Clone)]
enum Msg { Open(u64), Draft(String), Send }

fn document(ui: &mut UiFrame<Msg>, lines: &[Line], open: Option<u64>, draft: &str) -> El {
    let spec = TableSpec::new("doc", vec![]);
    ui.list_with(&spec, lines, TableOptions::default(), |line, ui| {
        let mut parts = vec![El::text(&line.text)];
        if open == Some(line.id) {
            let [note, send] = ["note", "send"].map(|id| format!("{id}:{}", line.id));
            parts.push(ui.vim_field(&note, "Note", draft, true, Msg::Draft));
            parts.push(ui.submit_button(send, "Send", Msg::Send));
        }
        El::stack(parts)
    }, |line| Msg::Open(line.id))
}
```

- Past 64 rows only some are drawn, so collect nothing in the closure.
- Put the row key in the ID of each control, as its own word: `note:7`. `ctx.focus_control` and `ctx.type_in_field` find an undrawn row by it.
- `ctx.reveal_row("doc", key, ScrollAlign::Top)` shows a row, drawn or not. A focus in that list goes along. `l`, `}` and, in a form, Tab enter there. Absent keys expire.
- `za`, `zo` and `zc` act like Enter, or send `on_fold_row(table, key, Fold::Toggle)` of `ModalApp`, `Open` or `Close`.
- If `ui.search_matches(&hidden)`, append `ui.search_query()` to a fold haystack so `/` finds it.
- `on_next_match(screen, forward, count)` answers `n` and `N` for the app search. A typed `/` wins until `ctx.clear_search()`, so call it for yours.

`w` `b` `l` `h` step through the controls of a row in creation order. `j` and `k` go to the next row, Esc to the row. `x` and `v` act on the row.

After `v j`, a [range command](batch.md) from `local_keymap` gets the range in `ctx.selected_keys("doc")`. Then `ctx.unmark` each. `ui.open_range("doc")` has it before.

If a field goes away during typing, keys wait for Esc and `on_commit` gets the text.

`ui.live_list_with` is for a [live log](live-log.md).

`spec.in_blocks(|l| l.call.as_deref())` joins adjacent rows of one name, as for code. `TableOptions::hide_position` drops the last line.
