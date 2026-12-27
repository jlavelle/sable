# ModalItem, table and stable identity

If switching discards work, open with Enter and keep the key. Previews and toolbar buttons follow `ctx.current_row("jobs")`, never the first row. Name it there with `ui.current_row("jobs")` in `TextFit::End`, so rows stay. Keep keys stable on refresh, or rows count as removed. A removed row passes on focus. From the toolbar, `current_row` is then `None`, as when a narrow layout hides the table.

```rust
use sable::prelude::*;

#[derive(Clone)]
struct Job { id: u64, title: String }

impl ModalItem for Job {
    type Key = u64;
    fn item_key(&self) -> u64 { self.id }
    fn yank_item(&self) -> YankPayload { YankPayload::line(&self.title) }
    fn search_haystack(&self) -> String { format!("{} {}", self.id, self.title) }
}

fn jobs(ui: &mut UiFrame<u64>, rows: &[Job]) -> SableElement {
    let title = TableColumn::new("title", "Job", |j: &Job| j.title.clone())
        .sortable(|a, b| a.title.cmp(&b.title));
    let id = TableColumn::new("id", "No.", |j: &Job| j.id.to_string()).width(48.);
    let spec = TableSpec::new("jobs", vec![id, title]);
    let style = TableOptions {
        compact: ui.pane_width() < 500.,
        open_on_double_click: true,
        ..Default::default()
    };
    let table = ui.table_with_options(&spec, rows, style, |j| j.id);
    let n = ui.table_row_count("jobs").unwrap();
    SableElement::fill_stack(vec![SableElement::text(format!("{n} jobs")), table])
}
```

`ui.collection` and pickers use `ModalItem` too. `yank_selection` sets a bulk format. `.render(|j| badge)` draws a cell. `ui.table_with_tone(&spec, rows, tone, on_activate)` colors rows by item and `TableRowState`. `spec.grouped_by(|j| j.state.clone())` draws headings. `counted_by` picks rows to count. `list: true` drops titles and stripes. [Draw rows with `ui`](documents.md) for links.

- `:sort title` uses the key. `:sort none` resets. With `.editable(read, on_commit)`, Enter edits the cell.
- `:filter query` matches a phrase, ignoring case and extra spaces. `/` starts at the focus and prefers literal text. Focus stands on `jobs:row:7`, a cell `jobs:cell:7:title` or a [checkbox](batch.md) `jobs:check:7`. Show `ui.table_filter("jobs")`, a count, `ui.table_filter_reset("jobs", "clear", "Show all", Msg::Clear)` even at 0. `ctx.set_table_filter("jobs", "")` clears it.

Once mounted, guard row hints with `ui.row_commands_available("jobs")`. Enter accepts a range during `v j`. [Batch actions](batch.md) splits matching and hidden marks.
