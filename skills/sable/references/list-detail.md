# List and detail

Focus predicts Enter. Keep the open key and drafts independent of visible rows. Try identical titles. Preserve order. Start on row 2 with [default_focus](api.md) returning `Some("row:2")`.

```rust
use sable::prelude::*;
use SableElement as El;

#[derive(Clone)]
enum Msg { Open(u64), Back }

fn view(ui: &mut UiFrame<Msg>, ids: &[u64], open: u64) -> El {
    let compact = ui.pane_width() < 640.;
    let detail = ui.active_column() == Some("reader");
    let mut columns = Vec::new();
    if !compact || !detail {
        let list = ui.focus_column("list", |ui| ui.scroll_area("rows", |ui| {
            El::stack(ids.iter().map(|&id| ui.choice_card(
                format!("row:{id}"), "Build", format!("#{id}"),
                id == open, None, Msg::Open(id))).collect())
        }));
        columns.push(if compact { list } else { El::column(240., list) });
    }
    if !compact || detail {
        let reader = ui.focus_column("reader", |ui| {
            let mut items = vec![El::text(format!("Build #{open}")),
                ui.copy_button("copy", "Copy ID", open.to_string())];
            if compact {
                items.push(ui.action_button("back", "Back", None, Msg::Back));
            }
            El::stack(items)
        });
        columns.push(El::grow(reader));
    }
    El::padded_fill(El::fill_row(columns))
}

fn navigate(msg: Msg, open: &mut u64, ctx: &mut ShellCtx<&'static str, Msg>) {
    match msg {
        Msg::Open(id) => {
            *open = id;
            ctx.focus_in_column(PaneId::Main, "reader", "copy");
        }
        Msg::Back => ctx.focus_in_column(PaneId::Main, "list", format!("row:{open}")),
    }
}
```

Show Back only when the list is hidden. `j/k` stay in a column or reach shared controls. If only row 3 aligns with Copy, `l` can stay put on row 2. Return to Filter for hidden rows. When Back disappears, `ModalApp::replacement_focus(screen, lost_id, column)` can return `Some("copy".into())`. Test dismissal across a resize.

Implement `fn on_clear_search(&self, _: Self::Screen) -> Option<Self::Msg>` for `Space s c` and the palette. Return `Some(Msg::Clear)` for active filters, else `None`. Test both routes.

Separate refresh from “show new”. A filter can commit on pointer down. Scrolling then moves the row before release. [Click](testing.md) the last result after inserting a row above it. Interrupt [editing](editing.md) and [confirmation](confirm.md) with a closure. Check owners and clipboard.
