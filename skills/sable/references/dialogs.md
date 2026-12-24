# Live dialogs with CustomModalSpec::live

Toggles and worker messages update the preview.

```rust
use sable::prelude::*;
use SableElement as El;

struct Feed { count: usize, limit: bool, draft: Option<bool> }
#[derive(Clone)]
enum Msg { Open, Limit, Apply, Cancel, Arrived }

impl Feed {
    fn options(&self, ui: &mut UiFrame<Msg>) -> El {
        let limit = self.draft.unwrap_or(self.limit);
        let n = if limit { self.count.min(10) } else { self.count };
        El::spaced_stack(8., vec![
            ui.toggle("recent", "Latest ten", limit, Msg::Limit),
            ui.region("matches", El::text(format!("{n} updates"))),
            El::row(vec![
                ui.action_button("apply", "Apply", None, Msg::Apply),
                ui.dismiss_button("cancel", "Cancel"),
            ]),
        ])
    }
}

impl ModalApp for Feed {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec { id: "feed", slug: "feed", title: "Feed",
            has_sidebar: false, default_bottom_open: false }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> { LocalKeymap::new() }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        ui.action_button("filter", "Filter", None, Msg::Open)
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        let id = OverlayId::new("options");
        match msg {
            Msg::Open => {
                self.draft = Some(self.limit);
                ctx.open_modal(id, CustomModalSpec::live(
                    "Show updates", Msg::Cancel, Self::options), "recent");
            }
            Msg::Arrived => self.count += 1,
            Msg::Limit => self.draft = self.draft.map(|v| !v),
            Msg::Apply => {
                if let Some(v) = self.draft.take() {
                    self.limit = v;
                    ctx.close_overlay(id);
                }
            }
            Msg::Cancel => self.draft = None,
        }
    }
}
```

A tall body scrolls with focus. To keep buttons in view, put a [scroll area](layout.md) or `limited_height` table above them in `fill_stack`. Give it its own ID.

`open_modal` focuses the given control. Esc, `dismiss_button` and `h.click_target("custom:close")` pop before `on_dismiss`. `ctx.close_overlay(id)` skips `on_dismiss`. An active [editor](editing.md) commits first. Dismissal beats a validation redirect. Other buttons wait for the correction.
