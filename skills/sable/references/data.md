# Data states and late replies

Keep the last successful value with its check time. `None` means no answer yet. `Some(empty)` can be a fresh answer. If a [filter](editing.md) hides every match, show how to clear it. On a failed refresh keep the old rows, mark them unconfirmed and offer Retry. Reserve the same space for Stop and Retry.

```rust
use sable::prelude::*;

struct Jobs {
    saved: Option<(String, Vec<u64>)>,
    pending: Option<u64>,
    failed: bool,
}

#[derive(Clone)]
enum Msg { Stop(u64), Reply(u64, Result<(String, Vec<u64>), ()>) }

fn accept(app: &mut Jobs, msg: Msg, ctx: &mut ShellCtx<&'static str, Msg>) {
    match msg {
        Msg::Stop(id) if app.pending == Some(id) => {
            app.pending = None;
            ctx.expire_local_commands("Check stopped");
        }
        Msg::Reply(id, result) if app.pending == Some(id) => {
            app.pending = None;
            app.failed = result.is_err();
            if let Ok(value) = result { app.saved = Some(value); }
            ctx.expire_local_commands("Check finished");
        }
        _ => {} // Obsolete attempt
    }
}
```

Give each [subscription](api.md) a fresh request ID, including retries. Bind Stop to that ID in the button and [keymap](modes.md). Derive the worker list from pending work. Record a stopped state if the UI needs to distinguish it from a successful load. For multiple subjects [match both keys](settings.md).

Wire the visible Clear action into `ModalApp::on_clear_search`. Returning `(!self.query.is_empty()).then_some(Msg::Clear)` lets `Space s c` and the palette clear an app-owned filter too. If a typed `/` hides results of [on_next_match](documents.md), the first use ends only that. Keep the loaded data. In a picker the user is typing a query, so omit `keys_hint` for shortcuts available only outside it.

In the [harness](testing.md) start request 2, stop it, then start 3. Deliver 3, then 2. Check the value, stamp, request sequence and next typed character. Deliver a failure while Stop is held, then release. No retry should start. Repeat via the real worker and [wait_app](driver.md) with the palette still open.
