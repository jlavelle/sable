# sable API reference

Import `sable::prelude::*` in application crates. Keep `gpui` absent from application `Cargo.toml` files.

## Layout and display (`SableElement`)

| Builder | Height propagation | Purpose |
| --- | --- | --- |
| `padded_fill(child)` | Full-height flex column (`size_full().min_h_0().flex().flex_col()`) | Outer padding wrapper for any pane containing `scroll_area`, `scroll_content`, or `table` |
| `fill_stack(children)` | Full-height flex column (`size_full().min_h_0()`) | Pane root column holding fixed headers/footers around a `scroll_area` or `table` |
| `padded(child)` | Auto-height | Short non-scrolling panels or content *inside* a scroll body |
| `stack(children)` | Auto-height vertical column | Content stack *inside* a `scroll_area` body, card body, or fixed footer |
| `row(children)` | Auto-height horizontal row | Button bars, badges, inline controls |
| `grow(child)` | `flex_1().min_w_0()` | Wraps text or content inside `row` so long lines wrap instead of clipping |
| `spread(left, right)` | Auto-height space-between row | Title + metadata headers |
| `grid(cols, children)` | Responsive fixed-column grid | 2D spatial card grids |
| `card(title, body, footer)` | Auto-height tonal tile | Surface-elevated content cards |
| `panel_card(header, body, footer)` | Full-height flex-fill card | Wraps a `table` or `scroll_area` with header/footer chrome |
| `text(s)` / `muted_text(s)` | `min_w_0()` wrapping text | Body and secondary text |
| `code(s)` / `code_block_with_options(id, s, opts)` | Monospace inline / numbered block | `CodeBlockOptions::new().title(...).first_line(n).mark_lines(a..=b)` |
| `diff(patch)` | Styled unified diff lines | Line-colored `+`/`-`/`@@` diff view |
| `badge(s, tone)` / `status(s, tone)` / `pill(s)` / `kv_row(k, v)` / `title_sub(t, s)` | Compact display primitives | Metadata, status dots, key-value rows |

## Interactive and scrollable builders (`UiFrame<'_, Msg>`)

- **Scrolling:** `ui.scroll_area(id, |ui| ...)` (closure-based; see `SKILL.md` §2 for clip/focus semantics) and `ui.scroll_content(id, child)` (pre-built child).
- **Controls (all return `#[must_use] SableElement`):**
  - `ui.button(id, label, yank, msg)` / `ui.styled_button(id, label, style, yank, msg)`
  - `ui.action_button(id, label, yank_opt, msg)` / `ui.styled_action_button(id, label, style, yank_opt, msg)`
  - `ui.toggle(id, label, checked, msg)`
  - `ui.segmented(group_id, label, selected_key, &[(key, label)], on_pick)` — emits atomic targets `{group_id}:{key}`
  - `ui.radio_group(group_id, label, selected_key, &[(key, label)], on_pick)` — emits atomic targets `{group_id}:{key}`
  - `ui.filter_chips(group_id, active_key, &[(key, label)], on_pick)`
  - `ui.picker_trigger(id, label, display, yank, msg)`
  - `ui.vim_field(id, label, value, multiline, on_commit)`
  - `ui.tree_branch(id, label, expanded, on_toggle)` / `ui.tree_leaf(...)` / `ui.tree_leaf_counted(...)`
  - `ui.collection(prefix, rows, on_activate)` — registers `ModalItem` rows
  - `ui.table(&spec, rows, on_row_activate)` — sticky-header flex-fill table with view-only `.sortable(cmp)`, `.editable(read, on_commit)`, `:filter`, `c` cell mode, `V` visual selection, and view-order `yy`
- **Headers & read-only queries:** `ui.section_header(title, hint)`, `ui.focused_id()`, `ui.selected_count(table_id)`, `ui.unnamed_register()`.

For the active table, use `:filter <query>` and `:sort <column-key>`. Reset with `:filter clear` and `:sort none`. For collections and trees, keep query and order in app state. Derive one visible sequence for rendering, navigation and actions. Chips select a category only. Expose text filtering and order controls separately where useful.

## Shell effects (`ShellCtx<Screen, Msg>`) and overlays

- `ctx.switch_screen(screen)`, `ctx.set_bottom_visible(bool)`, `ctx.enter_vim_field(control_id)`, `ctx.yank(payload)`, `ctx.open_url(url)`, `ctx.read_clipboard_image(on_result)`, `ctx.is_window_active()`, `ctx.set_status(msg)`, `ctx.clear_selection(table_id)`, `ctx.set_table_filter(table_id, query)`.
- Read `ctx.focused_id()` at dispatch. Moving focus does not activate a row. Carry the target key into a dialog before focus moves.
- Launch a pre-configured app value without requiring `Default` via `sable::run_app_with(app, opts)`.
- `ctx.push_overlay(OverlayId::new("..."), spec)`, `ctx.replace_overlay(id, spec)`, `ctx.close_overlay(id)`:
  - `OverlaySpec::Confirm(ConfirmSpec::new(title, body, accept_label, on_confirm, on_dismiss))` (supports `.with_option(ConfirmOption::Toggle | Choice)`)
  - `OverlaySpec::Drawer(DrawerSpec)` (tabbed detail panel with yankable fields and optional primary action)
  - `OverlaySpec::Picker(PickerSpec::from_items(...))` (fuzzy searchable selector over `ModalItem`s)
  - `OverlaySpec::CustomModal(CustomModalSpec)` (custom `UiFrame` modal body scoped to `PaneId::Overlay`)

A custom Cancel button dispatches an ordinary message. In its handler call `ctx.close_overlay(id)` and clean up pending state. This close sends no dismissal callback. Dialog-level `Esc` pops first and invokes `on_dismiss` for cleanup. A built-in Confirm handles Cancel for you.

## Capture mode and CLI boot options

- `CaptureSpec::new(id)`:
  - `.bind(CaptureKey::Char(c) | Enter | Backspace, label, msg)` — rejects reserved `J`, `K`, control chars, and duplicates (`CaptureError::{Reserved, Duplicate}`).
  - `.scroll_target(clip_id)` routes `J/K` and `C-d/u` to that clip. The shell advertises and routes these keys only while the clip is mounted and vertically overflows. After layout, `capture.scroll_target` reports the effective ID or `None`.
  - Unbound keys are consumed. Local actions belong to Normal mode. Check each `bind` result before advertising a shortcut.
  - See `SKILL.md` §3 for `Esc`/`SPC c`/`:capture` lifecycle and `spec.id()` re-arm semantics.
- `BootOptions::from_args("app-id")`: parses `--dark`, `--light`, `--theme=<name>`, `--theme-dir=<path>`, `--no-focus`, `--ux-toggles`, `--control-sock=<path>`, `--screen=<slug>`. Prototype F1/F2/F3 UX axis toggles are hidden and inert unless `--ux-toggles` (or `ModalShell::set_show_ux_toggles(true)`) is set.
