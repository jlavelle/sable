# ModalApp, UiFrame and ShellCtx

Start with the [working screen](../SKILL.md#first-screen). Use `sable::run_app_with(app, opts)` for initialized state. `sable::run_app::<App>(opts)` requires `Default`. `sable::BootOptions::from_args("app-id")` reads `--light`, `--dark`, `--theme=…`, `--theme-dir=…`, `--screen=…`, `--no-focus`, `--ux-toggles` and `--control-sock=…`. Match the app ID to the driver. F1–F3 switch experimental bindings only with `--ux-toggles`.

- `screens` gives stable screen IDs and slugs. `fn default_focus(&self, _: Self::Screen) -> Option<&'static str>` is the fallback for missing focus. Override `view_pane` for splits and return `Some(self.view(screen, ui))` for Main. `ui.viewport_width()` and `ui.viewport_height()` measure the window.
- `view` builds controls and messages. `update` changes app state and queues effects with `ctx`. Use `ui.focused_id()` in `view` and `ctx.focused_id()` at dispatch.
- In idle Normal mode, `ctx.focus_control(id)` focuses a control present or mounted by this update. A hidden [command](commands.md) focuses More. Other absent IDs expire. `ctx.enter_vim_field(id)` also enters the editor. Use [open_modal](dialogs.md) for staged forms or [focus_in_column](list-detail.md) for a hidden column. [reveal_row](documents.md) shows a row.
- `ctx.switch_screen` and `ctx.set_bottom_visible` change navigation. `ctx.yank`, `ctx.open_url` and `ctx.read_clipboard_image` request shell operations. `ctx.activate_window()` asks for the front. A compositor may only mark it urgent. `ctx.set_status` gives transient feedback. Put failures and recovery by their subject.
- `fn observe(&self) -> serde_json::Value` exposes safe fields under `app` in the driver. Try `serde_json::json!({"pending": self.pending.is_some()})`.
- Use `fn subscriptions(&self) -> Vec<Subscription<Self::Msg>>` for worker I/O. The shell reconciles workers by key. Reuse it for the same source and change it to restart. Stop on `is_closed()` or failed `emit`. Match [record and attempt](settings.md) again on reply.

```rust
use sable::prelude::*;

#[derive(Clone)]
enum Msg { Loaded(u64, u64, String) }

fn load(id: u64, attempt: u64, read: fn(u64) -> String) -> Subscription<Msg> {
    Subscription::thread(format!("job-{id}-{attempt}"), move |out| {
        let _ = out.emit(read(id));
    }, move |body| Msg::Loaded(id, attempt, body))
}
```

See [app-wide keys and titles](app-wide.md), [late replies](data.md), [tables](collections.md) and [tests](testing.md).
