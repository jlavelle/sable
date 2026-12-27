# Batch actions with table_selection and unmark

Use [stable row keys](collections.md). `x` marks a row. `v j` proposes a range. Enter or `x` marks all of it, or unmarks it when every row is marked. The gutter shows `+` or `−` first. Esc or a change in membership drops it. With `TableOptions { checkboxes: true, ..Default::default() }` focus starts on a checkbox. Enter flips it and `o` opens the row.

```rust
use sable::prelude::*;

#[derive(Clone)]
enum Msg { Review, Clear }

fn toolbar(ui: &mut UiFrame<Msg>) -> SableElement {
    // Construct the table before a toolbar above it.
    let marks = ui.table_selection("jobs").expect("mounted jobs table");
    let count = marks.matching.len();
    let mut actions = vec![SableElement::text(
        format!("{count} here · {} hidden", marks.hidden.len()))];
    if count > 0 {
        actions.push(ui.table_action_button("jobs", "review", "Review", ButtonStyle::Primary, Msg::Review));
    }
    if ui.table_filter("jobs").is_some() {
        actions.push(ui.table_filter_reset("jobs", "clear", "Show all", Msg::Clear));
    }
    SableElement::row(actions)
}

fn finished(ctx: &mut ShellCtx<&'static str, Msg>, succeeded: &[u64]) {
    for id in succeeded { ctx.unmark("jobs", id); }
}
```

Associate Review with its table. Remove one while confirming. Enter should reach that table’s next row or reset. For a `BarCommand`, return that ID from `replacement_focus`. Esc and `Space s c` keep marks. `X` clears them and `u` brings them back, except those you removed. Call `ctx.unmark` when you delete a row. It otherwise counts as hidden.

Use `ctx.set_table_filter("jobs", "")` on Clear. In Review, `ctx.table_selection("jobs")` returns the current partition. `matching` has string keys in view order. `hidden` holds the rest. `ctx.selected_keys("jobs")` gives just the matching slice. Without a mounted table they are `None` and empty. Store submitted keys.

A count in a button label moves its neighbors, so put it beside them. Filter matching keys by eligibility. Keep list and order for [confirmation](confirm.md). Recheck both first. A claim can change recipients but not the total. Retire that decision and say why. Keep failed and hidden marks. Name the retries.

Test it. Mark A, B, C. Hide C, sort B first, cancel. Submit B and A, fail B, retry B alone. Reveal C, untouched. `dd` sends matching marks, else the row, to `on_delete_selected` and clears them. To confirm first, [keep them](app-wide.md). See [input tests](testing.md).
