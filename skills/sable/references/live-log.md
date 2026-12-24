# Reading an updating feed with ui.live_log

Use a bounded, oldest-first sequence of read-only entries. All entries are laid out on update. Choose a unique area ID per history and a stable key per entry. Two identical lines can belong to different events. An array index changes when older entries arrive.

```rust
use sable::prelude::*;
use SableElement as El;

fn trace(ui: &mut UiFrame<String>, events: &[(u64, String)], draft: &str) -> El {
    let log = ui.live_log("build", events.iter().map(|(id, text)| {
        (*id, El::typeset(TextRole::Body, text.clone()))
    }));
    let state = if log.following { "Live" } else { "Paused" };
    let mut position = vec![El::typeset(TextRole::Label, state)];
    if !log.following {
        let label = match log.unseen {
            0 => "Go live".to_owned(),
            n => format!("{n} new · Go live"),
        };
        position.push(ui.scroll_end_button("latest", label, "build"));
    }
    let editor = ui.vim_editor("reply", draft);
    let reply = editor.single_line(ui, "Reply", |text| text);
    El::padded_fill(El::fill_stack(vec![
        log.body, El::min_height(29., El::row(position)), reply,
    ]))
}
```

Keep the [editor](editing.md) outside the scroll area. Clicking `scroll_end_button` preserves Insert and the caret. Use `ui.keep_editing_button("show", "Show now", Msg::Deliver)` for a similar update independent of the draft. Post uses `ui.action_button` to commit before sending. Use `ctx.scroll_to_end("build")` for a keyboard action.

Each entry supplies a named region. Jump to event 42 with `ctx.align_region("build:42", ScrollAlign::Top)`. This puts the event first when space allows. `ctx.reveal_region` moves just enough to show it. Approaching from above can leave it at the bottom, where an earlier entry growing can push it out of view.

At the end, follow new arrivals. Reading earlier entries pauses following. When history changes, Sable keeps the first visible entry and its inset if the key survives. Only new entries at the tail increase `unseen`. A [text selection](text.md) also pauses following in its own area.

Test a partial first line. Prepend history, expand an earlier event, then append two entries. Compare `h.observe().regions["build:42"].bounds.y`, unseen count, [copied bytes](testing.md) and the next typed character. Repeat with duplicate text under different keys and a window tall enough to fit everything.
