---
name: sable
description: Writes screens for applications built on the sable modal GUI framework, covering ModalApp, ModalItem, UiFrame builders, overlays, capture mode, subscriptions, and local keymaps. Use when creating or editing a sable application.
---

# sable: typed modal GUI guide

Depend only on `sable` (never `gpui`). Never create a `FocusHandle` or `on_key_down`.

- **`ModalItem`**: `item_key`, `yank_item`, `search_haystack` -> `yy`, `V`+`RET`, `/`, `:filter`.
- **`TableColumn<T, Msg>`**: `cell_yank: fn(&T) -> String` (inline), `.sortable(cmp)` (view-only), `.editable(read, on_commit)` (MVU).
- **`UiFrame`**: `#[must_use]` builders (mount all); `scroll_content` owns scroll; `code_block_with_options` offsets/marks lines.
- **Overlays & effects**: `push_overlay`/`close_overlay`, `enter_vim_field`, `set_bottom_visible`, `subscriptions` (`Subscription::thread`).
- **Keys**: Shell owns universal keys; apps use `LocalKeymap` (`,`) or `capture` (`CaptureSpec`, `Esc` suspends).

```rust,no_run
use std::fmt;
use sable::prelude::*;

#[derive(Clone)]
struct Alert { id: String, msg: String }
impl ModalItem for Alert {
    type Key = String;
    fn item_key(&self) -> String { self.id.clone() }
    fn yank_item(&self) -> YankPayload { YankPayload::line(format!("{}: {}", self.id, self.msg)) }
    fn search_haystack(&self) -> String { format!("{} {}", self.id, self.msg).to_lowercase() }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Screen { Alerts }
impl fmt::Display for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("Alerts") }
}

#[derive(Clone)]
enum Msg { Ack(String), AskAck, Dismissed }
struct AlertApp { rows: Vec<Alert> }

impl ModalApp for AlertApp {
    type Screen = Screen;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Screen>> {
        vec![ScreenSpec { id: Screen::Alerts, slug: "alerts", title: "Alerts", has_sidebar: false, default_bottom_open: false }]
    }
    fn local_keymap(&self, _: Screen) -> LocalKeymap<Msg> {
        let mut km = LocalKeymap::new();
        let _ = km.bind('a', "Ack", Msg::AskAck);
        km
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Screen, Msg>) {
        if let Msg::AskAck = msg {
            ctx.push_overlay(OverlayId::new("ack"), OverlaySpec::Confirm(
                ConfirmSpec::new("Ack?", "Marks selected", "Ack", Msg::Ack("all".into()), Msg::Dismissed),
            ));
        }
    }
    fn view(&self, _: Screen, ui: &mut UiFrame<'_, Msg>) -> SableElement {
        ui.in_pane(PaneId::Main, |ui| SableElement::stack(vec![
            ui.collection("alert", &self.rows, |a| Msg::Ack(a.id.clone())),
            ui.action_button("act:ack", "Ack (,a)", None, Msg::AskAck),
        ]))
    }
}
```
