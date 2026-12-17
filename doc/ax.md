# Agent Experience (AX)

sable puts the invariants of a keyboard-first modal GUI into Rust's type system and test harness, so a coding agent writing a sable application cannot duplicate or bypass focus, overlay, yank, or key-routing logic. This page lists those laws, the runtime invariants that check them, and the gates that enforce them. Back to the [documentation index](README.md).

## Structural laws

1. Pure MVU boundary: applications implement `ModalApp` with `view(&self, screen, ui: &mut UiFrame<'_, Msg>)`, `update(&mut self, msg, ctx: &mut ShellCtx<Screen, Msg>)`, optional `subscriptions(&self)` (keyed background threads pumped onto the foreground), and optional `capture(&self, screen)` (declarative single-keystroke capture mode with a permanent legend). Table sorting permutes view indices without mutating application rows, and inline cell edits emit `Msg` via `on_commit`.
2. Compile-time yank and search contract: every collection item implements `ModalItem` (`item_key`, `yank_item`, `search_haystack`, and optional `yank_selection`). A missing implementation fails compilation with `E0277` and an inline repair template from `#[diagnostic::on_unimplemented]`.
3. Render-coupled controls: `UiFrame` builders are infallible and return `#[must_use] SableElement`. Duplicate control IDs and empty yank payloads record frame errors, and a dropped element leaves a ghost target without current-epoch bounds. `ModalShell::check_invariants` reports both.
4. Zero-GPUI application wall: application crates depend only on `sable` and import `sable::prelude::*`. A `cargo metadata` check rejects any direct dependency other than `sable` that is or depends on a `gpui*` crate, across normal, dev, and build targets. The `clippy.toml` ban list and a check for `#[allow(disallowed_*)]` attributes back it up.
5. Atomic choice targets and tonal elevation: every option in `ui.radio_group`, `ui.segmented`, and `ConfirmOption::Choice` emits its own spatial target (`{group}:{key}`), so `h`/`l` only navigates, `x`/`RET` selects, and `f` hints each option directly. Panes, tiles, code blocks, diffs, inputs, and tables separate by tonal surface elevation (`bg`, `bg_sunken`, `bg_deep`, `surface`) rather than stacked borders.
6. Bounded observation and compiled skill: `format_bounded_digest(obs, budget)` returns at most `budget` characters for every budget. `skills/sable/SKILL.md` follows the Agent Skills specification with progressive disclosure in `skills/sable/references/`, and its worked `ModalApp` example compiles under `cargo test --doc`.

## Runtime invariants

For application behavior beyond these checks, see [Reviewing a keyboard workflow](interaction.md).

`ModalShell::check_invariants`, which `sable::testkit::verify_app_laws` and the control socket call, reports each violation as a tagged message:

- `[FOCUS-MISSING]`: the focused ID names no registered control on the active layer.
- `[OVERLAY-DUP]`: two overlays on the stack share an `OverlayId`.
- `[SPLIT-BOUNDS]`: a split pane is outside its allowed size.
- `[RESIZE-OVERLAY]`: resize mode is active while an overlay is open.
- `[FOCUS-HANDLE-LOST]`: the shell's GPUI `FocusHandle` lost window focus.
- `[GHOST-TARGET]`: a registered control has no bounds from the current render epoch.
- `[FOCUS-CLIPPED]`: the focused control is scrolled outside its viewport while a visible target exists in that clip (or on any table row).
- `[SCROLL-UNBOUNDED]`: a `scroll_area` or `scroll_content` clip overflows its pane or has no rendered bounds, indicating a missing `SableElement::padded_fill` / `SableElement::fill_stack` ancestor.
- `[FRAME-DUP-ID]` and `[FRAME-EMPTY-YANK]`: frame errors recorded by `UiFrame` builders.

## Gates

`./scripts/check-ax-gates` runs all seven gates, and `./scripts/check` runs the first six:

1. `cargo fmt --check`
2. `cargo metadata` check that `sable-demo` reaches `gpui` only through `sable`
3. No `#[allow((clippy::)?disallowed*)]` attributes in `crates/sable-demo/`
4. `cargo clippy --workspace --all-targets --features sable/testkit -- -D warnings`
5. `cargo test --workspace --features sable/testkit` and `cargo test --doc`
6. `./scripts/check-compile-fail`, which checks for the `E0277` error and the `ModalItem` repair hint
7. `./scripts/headless-sway ./scripts/sable-drive --scenario ./scripts/demo-scenario.json --out ./screenshots/sable-demo`, which drives the demo (or any app passed via `--bin` and `--app-id`) in a private headless Sway session, checks the state after each scenario step, and saves a screenshot of each
