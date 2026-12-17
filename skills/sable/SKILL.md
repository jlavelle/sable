---
name: sable
description: Builds and modifies keyboard-first modal GUI applications on the sable framework, covering ModalApp, ModalItem, UiFrame builders, SableElement layout (padded_fill, fill_stack, scroll_area, grow), CaptureSpec, OverlaySpec, TableSpec, LocalKeymap, Subscription, ShellTestHarness, verify_app_laws, and sable-drive. Use when designing, reviewing, fixing, or testing a sable application crate or screen.
---

# sable: typed modal GUI specification

A sable application is a pure MVU state machine (`ModalApp`) hosted inside a shell-owned modal state machine (`ModalShell`) behind a strict zero-GPUI dependency wall. Start with the task in Normal mode. Before borrowing another screen's shortcuts or adding a mode, walk through finding an item, inspecting it, acting on it and correcting a mistake. Apply §3 to the design and §4 to the result.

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
  - Implement `ModalItem` (`item_key`, `yank_item`, `search_haystack`, optional `yank_selection`) on every collection, table, or picker row type to supply identity, yank payloads and search text. Only tables get shell `:filter`.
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
- **One visible action target**
  - For browsing, let `j/k` move focus in visible order. Derive a lightweight preview from `ui.focused_id()` and resolve the same stable row key in `update` via `ctx.focused_id()`. For a form or expensive open, make `RET` explicit. Label the opened item and guard actions when another row has focus. Carry the key through confirmation and revalidate it before applying.
  - Avoid a parallel next-only cursor. Reserve paired jumps for a distinct destination such as the next and previous match. Test identity with duplicate titles.
- **Finding items**
  - For growing lists, expose keyboard filtering and meaningful sort orders, show the active query, order and result count, and provide reset and empty states. Use sortable table columns and `:filter` or derive a filtered, sorted view for custom rows (see [API](references/api.md)). Keep selection by key across reorder and clear stale detail when hidden.
- **A high bar for modes**
  - Default to Normal with local actions such as `,a` and `,r`. Before adding any mode, demonstrate a recurring task that existing navigation, local actions and standard controls handle poorly. Compare real task runs including inspection and recovery. Record the benefit, entry, visible cues, exit and restoration. Without evidence, keep Normal. A precedent or a shorter binding alone is insufficient.
  - Returning `Some(CaptureSpec)` arms Capture automatically. It consumes unbound keys, including Normal navigation. If justified for repeated input, keep the Normal path, explicitly bind both `j` and `k` for row movement if needed, and verify the focus ring follows. Prefer a single-item surface if focus cannot follow.
  - `Esc` suspends Capture. `SPC c`, `:capture` or reselecting the screen resumes it. Changing the spec ID resets suspension, so keep it stable across browsing and refresh unless automatic re-entry is intentional.
  - Derive hints from the active bindings and available actions. Handle binding errors. Prefer shell legends to fixed shortcut text. Declare `spec.scroll_target(clip_id)` for the content pane. The shell checks live overflow. Test short and tall content with the same ID.
- **Overlays and embedded Vim editing:**
  - Push `OverlaySpec::{Confirm, Drawer, Picker, CustomModal}` with unique `OverlayId`s via `ctx.push_overlay`; the shell guarantees layer isolation, exact focus restoration on `Esc`, and at-most-one terminal message. Custom Cancel buttons must request closure and clean up explicitly (see [API](references/api.md)).
  - Use `ui.vim_field` for text inputs and `ctx.enter_vim_field(id)` to jump straight into `VimEdit` from a Capture binding or action; exiting `VimEdit` returns to `rest_mode()` (`Capture` when armed, `UiNormal` when suspended).

## 4. Verification gates and non-interactive testing

Start with a regression test for the reported sequence. Reproduce it before the fix if possible. For a new screen, script a real task including one mistake and recovery. Use the [interaction checks](references/testing.md#interaction-checks) for the controls present.

- Drive the actual keys from a known mode and pane. A hint jump bypasses movement. Dispatching a message bypasses the binding. Neither proves that the advertised route works.
- Assert shell **and** domain state at each transition. Verify the affected key and call count with a fake backend. Check that unrelated records and drafts are unchanged. Test a focused Cancel with Enter separately from Esc.
- Inspect a narrow screenshot with real-length labels. Read every hint and try it in the state shown. Record which sequences passed and any untested routes.

- **Long-content bounded-viewport tests (mandatory for scrollable screens):**
  - Drive the app headlessly with `ShellTestHarness::with_size(app, size(px(1200.0), px(720.0)))` on fixtures whose text, rubric, and context genuinely exceed the viewport.
  - Assert `h.assert_invariants(...)` (catching `[SCROLL-UNBOUNDED]`, `[GHOST-TARGET]`, and `[FOCUS-CLIPPED]`), `content_scroll[clip].max_offset_px > 0.0`, that fixed footer controls stay inside `bounds_book.get("region:main")` (not merely inside the window height, which misses bottom splits), and that Normal scrolling and pane switching work. For Capture, also test suspension and resume.
- **Generic law gate and headless Sway visual drive:**
  - Run `verify_app_laws::<MyApp>()` in integration tests to fuzz keys, check every screen's yank audit, and verify overlay isolation and resize unwind.
  - Drive real Wayland rendering with `sable-drive --bin <bin> --app-id <id> --scenario <json> --out <dir>` (asserting `content_scroll_gt`, `mode`, and `app` fields) and inspect the saved PNG screenshots after layout changes.

## Minimal worked example

This single-item review screen uses Normal actions. In the framework checkout, run `nix develop -c cargo test -p sable --doc --features testkit` to execute the keyboard test below. In an application, copy the test body into a `#[test]` with the testkit dev dependency.

```rust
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
enum Msg { Approve(String), Reject(String), AskReject(String), Dismissed }

struct ReviewApp { items: std::collections::VecDeque<ReviewItem> }

impl ModalApp for ReviewApp {
    type Screen = Screen;
    type Msg = Msg;

    fn screens(&self) -> Vec<ScreenSpec<Screen>> {
        vec![ScreenSpec { id: Screen::Review, slug: "review", title: "Review", has_sidebar: false, default_bottom_open: false }]
    }

    fn local_keymap(&self, _: Screen) -> LocalKeymap<Msg> {
        let mut km = LocalKeymap::new();
        if let Some(item) = self.items.front() {
            km.bind('a', "Approve", Msg::Approve(item.id.clone())).expect("unique local key");
            km.bind('r', "Reject with confirm", Msg::AskReject(item.id.clone())).expect("unique local key");
        }
        km
    }

    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Screen, Msg>) {
        let Some(item) = self.items.front() else { return };
        match msg {
            Msg::Approve(id) | Msg::Reject(id) if id == item.id => {
                self.items.pop_front();
            }
            Msg::AskReject(id) if id == item.id => ctx.push_overlay(
                OverlayId::new("reject"),
                OverlaySpec::Confirm(ConfirmSpec::new(format!("Reject {id}?"), "Marks rejected", "Reject", Msg::Reject(id), Msg::Dismissed)),
            ),
            Msg::Dismissed => {}
            _ => ctx.set_status("Item changed"),
        }
    }

    fn view(&self, _: Screen, ui: &mut UiFrame<'_, Msg>) -> SableElement {
        let Some(item) = self.items.front() else {
            return SableElement::padded_fill(SableElement::muted_text("Queue empty"));
        };
        SableElement::padded_fill(SableElement::fill_stack(vec![
            ui.section_header(format!("REVIEW {}", item.id), ",a approve · ,r reject"),
            ui.scroll_area("review:body", |_| SableElement::stack(vec![SableElement::text(item.body.clone())])),
            SableElement::row(vec![
                ui.styled_action_button("act:approve", "Approve", ButtonStyle::Primary, None, Msg::Approve(item.id.clone())),
                ui.action_button("act:reject", "Reject", None, Msg::AskReject(item.id.clone())),
            ]),
        ]))
    }

    fn view_pane(&self, screen: Screen, pane: PaneId, ui: &mut UiFrame<'_, Msg>) -> Option<SableElement> {
        match pane {
            PaneId::Main => Some(self.view(screen, ui)),
            PaneId::Inspector => {
                let rubric = self.items.front().map_or("No rubric", |i| i.rubric.as_str());
                Some(SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header("RUBRIC", ""),
                    ui.scroll_area("review:rubric", |_| SableElement::stack(vec![SableElement::text(rubric)])),
                ])))
            }
            _ => None,
        }
    }
}

fn main() {
    #[cfg(feature = "testkit")]
    {
        use sable::testkit::ShellTestHarness;
        let items = ["A", "B"].map(|id| ReviewItem {
            id: id.into(), body: "Same title".into(), rubric: "Read first".into(),
        }).into();
        let mut h = ShellTestHarness::new(ReviewApp { items });
        let before = h.observe();
        assert_eq!(before.mode_kind, "UiNormal");
        for exit in ["enter", "escape"] {
            h.dispatch_key_tokens(", r");
            assert_eq!(h.observe().overlay_stack.len(), 1);
            h.dispatch_key_tokens("h");
            assert_eq!(h.observe().focused_id, "confirm:cancel");
            h.dispatch_key_tokens(exit);
            let after = h.observe();
            assert!(after.overlay_stack.is_empty());
            assert_eq!(after.focused_id, before.focused_id);
            assert_eq!(after.mode_kind, before.mode_kind);
            assert_eq!(h.read_shell(|s, _| s.app().items.len()), 2);
            assert_eq!(h.read_shell(|s, _| s.app().items[0].item_key()), "A");
            h.assert_invariants("cancel");
        }
        h.dispatch_key_tokens(", a");
        assert_eq!(h.read_shell(|s, _| s.app().items.len()), 1);
        assert_eq!(h.read_shell(|s, _| s.app().items[0].item_key()), "B");
    }
}
```
