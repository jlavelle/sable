# sable testing and verification reference

## 1. Headless GPUI tests (`sable::testkit`)

Enable `sable = { ..., features = ["testkit"] }` in `[dev-dependencies]` (never depend on `gpui` directly).

- **Bounded window harness:**
  - `ShellTestHarness::new(app)` opens a `1440x900` headless window.
  - `ShellTestHarness::with_size(app, ...)` tests tight viewports where long text, rubrics, and bottom splits actually overflow.
  - Drive input with `h.dispatch_key_tokens("escape ctrl-l ctrl-d")` (or `h.keystrokes(...)`) and `h.simulate_input("text")`.
  - Observe state with `h.observe()` (`screen_id`, `mode_kind`, `active_pane`, `focused_id`, `visible_targets`, `content_scroll`, `table_scroll_status`, `capture`, `capture_suspended`, `invariants_ok`, `invariant_errors`, `app`).
  - Activate specific controls externally via `h.keystrokes("f")` + `h.hint_keys_for("target:id")`.
- **Invariants checked by `h.assert_invariants(label)`:**
  - `[FOCUS-MISSING]`, `[OVERLAY-DUP]`, `[SPLIT-BOUNDS]`, `[RESIZE-OVERLAY]`, `[FOCUS-HANDLE-LOST]`, `[GHOST-TARGET]`, `[FOCUS-CLIPPED]`, `[SCROLL-UNBOUNDED]`, `[FRAME-DUP-ID]`, `[FRAME-EMPTY-YANK]`.
- **Long-content test checklist:**
  1. Seed fixtures that genuinely exceed the pane height (e.g. 60–120 lines in Main, Inspector, and Bottom).
  2. Assert `h.assert_invariants(...)` passes (verifying zero `[SCROLL-UNBOUNDED]` violations).
  3. Assert `obs.content_scroll[clip].max_offset_px > 50.0` for every tall pane.
  4. Verify fixed footer controls sit inside `region:main` (not merely inside the window height, because a 260px Bottom split hides controls pushed below `region:main.bottom()`).
  5. Exercise `Esc` -> Normal mode, `C-l` / `C-j` reaching text-only Inspector/Bottom `ScrollRegion`s, scrolling them, and verifying Capture re-arm behavior on `spec.id()` transitions.
- **Generic app-law fuzzer:**
  - Call `sable::testkit::verify_app_laws::<MyApp>()` in a `#[test]` to audit every screen, yank contracts, Help/Palette focus restoration, Resize mode unwind, and 300 seeded random keystrokes.

## 2. End-to-end headless Sway drive (`sable-drive`)

Run the compiled binary inside a private headless Sway session with `sable-drive` (exposed by the sable flake as `packages.<system>.sable-drive`):

```sh
headless-sway -- sable-drive \
  --bin ./target/debug/my-app \
  --app-id my-app \
  --scenario ./scripts/drive-scenario.json \
  --out ./screenshots/drive
```

Each scenario step supports `name`, optional `run` (shell command), optional `wait_app` (dotted JSON assertions polled until satisfied), optional `keys` (space-separated tokens parsed by `sable::driver::parse_key_sequence`), and `expect` (`screen`, `mode`, `focused_id`, `overlays`, `targets_include`, `targets_exclude`, `content_scroll_gt`, `bottom_split_visible`, `app` dotted checks). Inspect the saved PNG screenshots after any layout or chrome change.
