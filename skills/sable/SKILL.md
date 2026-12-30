---
name: sable
description: Build or review Sable GUIs: ModalApp, UiFrame, keyboard, ShellTestHarness, sable-drive.
---

# Sable

Keep focus, open item, draft and saved value apart. Use stable IDs. Reach GPUI only through `sable`.

- [Keys](references/keys.md) · [App and workers](references/api.md) · [Data states](references/data.md) · [Modes](references/modes.md) · [Commands](references/commands.md) · [App-wide keys](references/app-wide.md)
- [Layout](references/layout.md) · [Color](references/appearance.md) · [Text and code](references/text.md)
- [Rows](references/collections.md) · [Documents](references/documents.md) · [List and detail](references/list-detail.md) · [Batch actions](references/batch.md) · [Live logs](references/live-log.md)
- [Controls](references/controls.md) · [Vim inputs](references/editing.md) · [Drafts](references/settings.md)
- [Dialogs](references/dialogs.md) · [Confirm](references/confirm.md) · [Toasts](references/toasts.md)
- [Harness](references/testing.md) · [Driver](references/driver.md) · [Review and F8](references/review.md)

## First screen

```rust,no_run
use sable::prelude::*;
use SableElement as El;

#[derive(Default)]
struct Indexing { paused: bool }

impl ModalApp for Indexing {
    type Screen = &'static str;
    type Msg = ();

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec { id: "jobs", slug: "jobs", title: "Jobs",
            has_sidebar: false, default_bottom_open: false }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<()> {
        LocalKeymap::new()
    }
    fn update(&mut self, _: (), _: &mut ShellCtx<Self::Screen, ()>) {
        self.paused = !self.paused;
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<()>) -> El {
        let toggle = ui.toggle("pause", "Pause indexing", self.paused, ());
        El::padded_fill(El::row(vec![toggle]))
    }
}

fn main() {
    sable::run_app::<Indexing>(sable::BootOptions::from_args("indexing"));
}
```
