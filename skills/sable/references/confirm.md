# ConfirmSpec and stale decisions

`ctx.open_confirmation` starts on Cancel. Capture the key and any version when opening. Recheck both on submit. Run with [testkit](testing.md).

```rust
use sable::prelude::*;
use std::collections::VecDeque;

struct Queue(VecDeque<u8>);
#[derive(Clone)]
enum Msg { Ask(u8), Remove(u8), Cancel }

impl ModalApp for Queue {
    type Screen = &'static str;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec { id: "jobs", slug: "jobs", title: "Jobs",
            has_sidebar: false, default_bottom_open: false }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement {
        match self.0.front() {
            Some(&id) => ui.action_button("review", format!("Remove job {id}"), None, Msg::Ask(id)),
            None => SableElement::text("Queue empty"),
        }
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Ask(id) if self.0.front() == Some(&id) => ctx.open_confirmation(
                OverlayId::new(format!("remove:{id}")),
                ConfirmSpec::new(format!("Remove job {id}?"),
                    "Deletes the queued job.", "Remove", Msg::Remove(id), Msg::Cancel)),
            Msg::Remove(id) if self.0.front() == Some(&id) => { self.0.pop_front(); }
            Msg::Cancel => {}
            _ => ctx.set_status("Queue changed"),
        }
    }
}

use sable::testkit::ShellTestHarness;
let mut h = ShellTestHarness::with_viewport(Queue([2, 3].into()), 400., 520.);
h.dispatch_app_msg(Msg::Remove(1));
assert_eq!(h.read_app(|q| q.0[0]), 2);
h.dispatch_key_tokens("enter");
h.repeat_key("enter");
assert_eq!(h.observe().focused_id, "confirm:cancel");
h.dispatch_key_tokens("enter");
assert!(h.observe().overlay_stack.is_empty());
assert_eq!(h.observe().focused_id, "review");
assert_eq!(h.read_app(|q| q.0[0]), 2);
h.dispatch_key_tokens("enter l enter");
assert_eq!(h.read_app(|q| q.0[0]), 3);
```

`push_overlay` with `OverlaySpec::Confirm` starts on Accept. Add `.with_option(ConfirmOption::Toggle { id, label, checked, on_toggle })` or `Choice { id, label, selected, choices }`. `choices` pairs each label with a message. `selected` is a label. On each change call `ctx.replace_overlay` with the same ID. A changed recipient refocuses Cancel, also in a stack. See [custom Cancel](controls.md).
