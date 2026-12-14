---
name: sable
description: Writes screens for applications built on the sable modal GUI framework, covering ModalApp, ModalItem, UiFrame builders, overlays, and local keymaps. Use when creating or editing a sable application.
---

# sable: typed modal GUI guide

Depend only on `sable` (never `gpui`). Never create a `FocusHandle` or `on_key_down`.

- **`ModalItem`**: `item_key`, `yank_item`, `search_haystack` -> `yy`, `V`+`RET` multi-row yank, `/` search, `:filter`.
- **`TableColumn<T, Msg>`**: `cell_yank: fn(&T) -> String` (inline), `.sortable(cmp)` (view-only), `.editable(read, on_commit)` (MVU).
- **`UiFrame<'_, Msg>`**: infallible `#[must_use]` builders returning `SableElement`; mount every element or `check_invariants` flags a ghost target.
- **Overlays**: `ShellCtx::push_overlay(OverlayId, OverlaySpec)` / `close_overlay`; required `on_dismiss: Msg` (exactly-once).
- **Keys**: Universal grammar (`h/j/k/l`, `f`, `V`/`y`/`x`, `/`, `:`, `SPC w r`, `Esc`) is shell-owned; domain keys use `LocalKeymap` (`,`).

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
