---
name: sable
description: Builds and modifies keyboard-first modal GUI applications on the sable framework, covering ModalApp, ModalItem, UiFrame builders, SableElement layout (padded_fill, fill_stack, scroll_area, grow), CaptureSpec, OverlaySpec, TableSpec, LocalKeymap, Subscription, ShellTestHarness, verify_app_laws, and sable-drive. Use when creating, fixing, or testing a sable application crate or screen.
---

# sable: typed modal GUI specification

A sable application is a pure MVU state machine (`ModalApp`) hosted inside a shell-owned modal state machine (`ModalShell`) behind a strict zero-GPUI dependency wall. Standard GUI habits fail here in three predictable ways: placing auto-height containers (`SableElement::padded` / `SableElement::stack`) above a scroll region or table breaks Taffy flexbox height propagation, collapsing `max_offset_px` to `0`, clipping long content, and pushing footer controls behind split panes; treating rapid-hotkey `Capture` screens as exclusive traps users without Normal-mode scrolling or pane focus; and testing only with short fixtures hides layout overflow until real data arrives.

Use this specification as the primary contract when authoring or debugging a sable application. Load [references/api.md](references/api.md) for the complete `UiFrame`, `SableElement`, `ShellCtx`, `OverlaySpec`, `TableSpec`, and `BootOptions` catalog, and [references/testing.md](references/testing.md) for `ShellTestHarness::with_size`, `verify_app_laws`, long-content layout tests, and headless Sway `sable-drive` scenarios.

## 1. MVU boundary, compile-time contracts, and crate isolation

- **Zero-GPUI wall and single prelude:**
  - Depend only on `sable` (never `gpui`) across `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]`, and import `sable::prelude::*`.
  - Never allocate a `FocusHandle`, attach `on_key_down`, or suppress `clippy::disallowed_*`; `ModalShell` owns window focus, key routing, overlays, register `"0`, search, hints, and split geometry.
  - Keep domain logic in a pure core crate free of `sable` and keep the `ModalApp` shell adapter thin.
- **Total MVU state and side-effect boundary:**
  - Implement `ModalApp` (`Screen`, `Msg`, `screens`, `local_keymap`, `update`, `view`, optional `view_pane`, `capture`, `ex_commands`, `subscriptions`, `default_focus`, `on_delete_*`, `on_undo`, `observe`).
  - Perform shell transitions only through `ShellCtx<Screen, Msg>` in `update` (`switch_screen`, `push_overlay`, `replace_overlay`, `close_overlay`, `enter_vim_field`, `set_bottom_visible`, `yank`, `set_status`).
  - Run background I/O (file watchers, sockets, timers) through keyed `Subscription::thread(key, run, map)`; `ModalShell` reconciles threads by key and pumps emitted payloads into `update`.
- **Compile-time `ModalItem` and render-coupled controls:**
  - Implement `ModalItem` (`item_key`, `yank_item`, `search_haystack`, optional `yank_selection`) on every collection, table, or picker row type so `yy`, `V`+`RET`, `/`, and `:filter` work uniformly without per-screen plumbing.
  - Every `UiFrame` builder is infallible and returns `#[must_use] SableElement`. Mount every element you construct; dropping a built element leaves a ghost target that fails `[GHOST-TARGET]`, and duplicate control IDs or blank yank payloads record `[FRAME-DUP-ID]` / `[FRAME-EMPTY-YANK]`.

## 2. Layout algebra, bounded height propagation, and scroll ownership

- **Taffy height-propagation chain (pane -> scroll container -> content):**
  - `ModalShell` automatically scopes each `view_pane(screen, pane, ui)` call to its `PaneId` (`Sidebar`, `Main`, `Bottom`, `Inspector`) and bounds each pane container to its split height.
  - Every ancestor **above** a `ui.scroll_area`, `ui.scroll_content`, or `ui.table` MUST propagate bounded vertical height: use `SableElement::padded_fill` and `SableElement::fill_stack`.
  - Use auto-height `SableElement::padded` and `SableElement::stack` **only** inside a scroll container's body (so content can grow past the viewport and overflow) or in short non-scrolling regions. Wrapping a `scroll_area` or `table` in `padded`/`stack` breaks height propagation and trips `[SCROLL-UNBOUNDED]` in `ModalShell::check_invariants`.
- **`ui.scroll_area(id, |ui| ...)` over `ui.scroll_content`:**
  - Prefer closure-based `ui.scroll_area(id, |ui| ...)` for scrollable panes and panels.
  - When the closure registers **zero** controls (pure prose, code blocks, diffs, transcripts, rubrics), `scroll_area` automatically registers a focusable `scroll:{id}` target (`TargetKind::ScrollRegion`) with a focus ring so `h/j/k/l`, `C-h/j/k/l`, and `f` hints can focus and scroll text-only panes such as `Inspector` or `Bottom`.
  - When the closure registers controls (card lists, forms), `scroll_area` binds each child control to the clip so `j/k` steps through off-screen controls before leaving the clip and auto-reveals them, and `C-d/u` / `gg/G` keeps focus on a visible in-clip control.
  - Place primary action buttons, form fields, and pane links in a fixed header or footer slot of `fill_stack` **outside** `scroll_area` so long content never pushes interactive controls off-screen and `Ctrl-l` into an inspector lands at the top of the text rather than scrolling down to a bottom link.
- **Horizontal wrapping, atomic choices, and tonal elevation:**
  - Inside `SableElement::row`, wrap variable-width text in `SableElement::grow(SableElement::text(...))` so long lines wrap instead of clipping horizontally.
  - Use `ui.segmented` and `ui.radio_group` for discrete options; each option registers its own spatial target (`{group}:{key}`) so `h/l` navigates, `x/RET` selects, and `f` hints each option directly.
  - Rely on tonal surface separation (`card`, `panel_card`, `code_block_with_options`, `diff`, `section_header`); reserve 1px borders for focus rings, overlays, and pane hairlines.

## 3. Modal grammar, Capture mode, and Normal-mode coexistence

- **Universal Normal-mode navigation and scrolling:**
  - `ModalShell` owns `h/j/k/l` 2D spatial nav, `C-h/j/k/l` and `SPC w h/j/k/l/w` pane switching, `f/F/;` hints, `V` visual selection, `yy` yank, `dd` delete, `/` search, `:` Ex commands, `SPC` leader, `?` help, and `SPC w r` split resize.
  - In Normal mode, `C-d/u` (half-page), `C-f/b` (full-page), `J/K` (64px step), and `gg/G` (top/bottom) scroll the active pane's `scroll_area`/`scroll_content` when not on a table row. While focused on a pure-content `ScrollRegion`, `j/k` scrolls line-by-line and spills focus spatially to adjacent controls at the top or bottom edge.
  - Bind screen-specific commands under `local_keymap` (`,`) rather than fighting universal keys.
- **Declarative Capture mode without trapping Normal navigation:**
  - Return `Some(CaptureSpec::new(id))` from `ModalApp::capture(screen)` for high-throughput single-keystroke screens (rating, triage, labelling). Call `spec.scroll_target(clip_id)` so `J/K` and `C-d/u` scroll the primary content clip without leaving Capture.
  - `Esc` in Capture always suspends to `UiNormal` (shown persistently in the statusbar as `SPC c capture`), where full Normal navigation, pane switching, hints, and scrolling work. `SPC c`, `:capture`, or `SPC <N>` resumes Capture.
  - Choose `CaptureSpec::new(id)` deliberately: `ModalShell` automatically clears `capture_suspended` and re-arms Capture whenever `id` changes. Key `id` on the logical **item** (e.g. `"{dataset}:{item}:{pos}"`) rather than sub-item reveal stages, so a user who suspended Capture to inspect or navigate stays in Normal mode on that item and automatically re-arms on the next item.
- **Overlays and embedded Vim editing:**
  - Push `OverlaySpec::{Confirm, Drawer, Picker, CustomModal}` with unique `OverlayId`s via `ctx.push_overlay`; the shell guarantees layer isolation, exact focus restoration on `Esc`, and at-most-one terminal message.
  - Use `ui.vim_field` for text inputs and `ctx.enter_vim_field(id)` to jump straight into `VimEdit` from a Capture binding or action; exiting `VimEdit` returns to `rest_mode()` (`Capture` when armed, `UiNormal` when suspended).

## 4. Verification gates and non-interactive testing

- **Long-content bounded-viewport tests (mandatory for scrollable screens):**
  - Drive the app headlessly with `ShellTestHarness::with_size(app, size(px(1200.0), px(720.0)))` on fixtures whose text, rubric, and context genuinely exceed the viewport.
  - Assert `h.assert_invariants(...)` (catching `[SCROLL-UNBOUNDED]`, `[GHOST-TARGET]`, and `[FOCUS-CLIPPED]`), `content_scroll[clip].max_offset_px > 0.0`, that fixed footer controls stay inside `bounds_book.get("region:main")` (not merely inside the window height, which misses bottom splits), and that `Esc` -> Normal scrolling / `C-l` / `C-j` pane switching / `SPC c` resume work.
- **Generic law gate and headless Sway visual drive:**
  - Run `verify_app_laws::<MyApp>()` in integration tests to fuzz keys, check every screen's yank audit, and verify overlay isolation and resize unwind.
  - Drive real Wayland rendering with `sable-drive --bin <bin> --app-id <id> --scenario <json> --out <dir>` (asserting `content_scroll_gt`, `mode`, and `app` fields) and inspect the saved PNG screenshots after layout changes.

## Minimal worked example

```rust,no_run
use std::fmt;
use sable::prelude::*;

#[derive(Clone)]
struct ReviewItem { id: String, body: String, rubric: String }
impl ModalItem for ReviewItem {
    type Key = String;
    fn item_key(&self) -> String { self.id.clone() }
    fn yank_item(&self) -> YankPayload { YankPayload::line(format!("{}: {}", self.id, self.body)) }
    fn search_haystack(&self) -> String { format!("{} {}", self.id, self.body).to_lowercase() }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Screen { Review }
impl fmt::Display for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("Review") }
}

#[derive(Clone)]
enum Msg { Approve, Reject, AskReject, Dismissed }

struct ReviewApp { items: Vec<ReviewItem>, idx: usize }

impl ModalApp for ReviewApp {
    type Screen = Screen;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Screen>> {
        vec![ScreenSpec { id: Screen::Review, slug: "review", title: "Review", has_sidebar: false, default_bottom_open: false }]
    }

    fn local_keymap(&self, _: Screen) -> LocalKeymap<Msg> {
        let mut km = LocalKeymap::new();
        let _ = km.bind('r', "Reject with confirm", Msg::AskReject);
        km
    }

    fn capture(&self, _: Screen) -> Option<CaptureSpec<Msg>> {
        let item = self.items.get(self.idx)?;
        let mut spec = CaptureSpec::new(format!("review:{}:{}", item.id, self.idx));
        let _ = spec.bind(CaptureKey::Char('a'), "Approve", Msg::Approve);
        let _ = spec.bind(CaptureKey::Char('r'), "Reject", Msg::AskReject);
        spec.scroll_target("review:body");
        Some(spec)
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Screen, Msg>) {
        match msg {
            Msg::Approve => self.idx = (self.idx + 1).min(self.items.len()),
            Msg::AskReject => ctx.push_overlay(
                OverlayId::new("reject"),
                OverlaySpec::Confirm(ConfirmSpec::new("Reject item?", "Marks rejected", "Reject", Msg::Reject, Msg::Dismissed)),
            ),
            Msg::Reject => self.idx = (self.idx + 1).min(self.items.len()),
            Msg::Dismissed => {}
        }
    }

    fn view(&self, _: Screen, ui: &mut UiFrame<'_, Msg>) -> SableElement {
        let Some(item) = self.items.get(self.idx) else {
            return SableElement::padded_fill(SableElement::muted_text("Queue empty"));
        };
        SableElement::padded_fill(SableElement::fill_stack(vec![
            ui.section_header(format!("REVIEW {}", item.id), "a approve · r reject · Esc normal"),
            ui.scroll_area("review:body", |_| SableElement::stack(vec![SableElement::text(item.body.clone())])),
            SableElement::row(vec![
                ui.styled_action_button("act:approve", "Approve (a)", ButtonStyle::Primary, None, Msg::Approve),
                ui.action_button("act:reject", "Reject (r)", None, Msg::AskReject),
            ]),
        ]))
    }

    fn view_pane(&self, screen: Screen, pane: PaneId, ui: &mut UiFrame<'_, Msg>) -> Option<SableElement> {
        match pane {
            PaneId::Main => Some(self.view(screen, ui)),
            PaneId::Inspector => {
                let rubric = self.items.get(self.idx).map_or("No rubric", |i| i.rubric.as_str());
                Some(SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header("RUBRIC", "C-l focus · j/k scroll"),
                    ui.scroll_area("review:rubric", |_| SableElement::stack(vec![SableElement::text(rubric)])),
                ])))
            }
            _ => None,
        }
    }
}
```
