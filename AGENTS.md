# sable

Typed keyboard-first modal GUI framework for GPUI 0.3.0 and `vim-engine-rs`.

## Commands

- Run Cargo and the scripts through `nix develop -c <command>`, because the toolchain, native libraries, and Sway come from the flake.
- While you edit, make a batch of related changes and then run `nix develop -c ./scripts/check-quick`. It type-checks everything and runs only the suites you changed. Name suites to pick them, as in `./scripts/check-quick shared_keys settings -- section`. Keep the full checks below for commits.
- Check formatting, the GPUI wall, clippy, tests, doctests, and the compile-fail gate: `nix develop -c ./scripts/check`
- Run all eight gates, including the headless Sway visual suite: `./scripts/check-ax-gates`
- Check the light theme visually: `nix develop -c ./scripts/headless-sway ./scripts/sable-drive --light --scenario ./scripts/demo-scenario.json --out ./screenshots/sable-demo-light`
- Build and test in the Nix sandbox: `nix flake check`
- Run or consume the standalone driver package/app: `nix run .#sable-drive -- --bin <path> --app-id <id> --scenario <json> --out <dir>`
- Format Nix files: `nix fmt`

## Read before working

- Use the [authoring skill](skills/sable/SKILL.md) for public API examples and task-specific guides.
- `nix develop -c ./scripts/sable-drive --example <name> --check` validates a scenario. `scripts/check-driver` checks every shipped scenario and rejects misspelled assertions. Use `click_at`, `double_click_at`, `drag` or `wheel` for [native pointer events](scripts/live-reading-pointer-scenario.json) in `scripts/headless-sway`. The packaged driver includes `scripts/sable_pointer.py`. See the [reminder review](doc/reminder-review.md) and [Settings review](doc/settings-review.md) for reproductions. Use `--arg=--manual` for the Settings tour and run the worker scenario without it.
- Start with [design principles](doc/design.md). Show mockups or matched captures before a visual choice. [Review](doc/review.md) both visible results and actual effects.
- Structural laws, runtime invariants, and gates: [doc/ax.md](doc/ax.md)
- Theme format and switching: [doc/themes.md](doc/themes.md)

## Gotchas

- Keep `gpui` out of `crates/sable-core`, which stays headless.
- Write sizes in the framework as logical pixels. `px` and `stroke` in `crates/sable/src/scale.rs` turn them into pixels on screen, and `logical` turns a measurement or a pointer position back. `scripts/check-sizes` rejects a size that skips them. When you change layout or pointer code, run its tests again with `SABLE_TEST_ZOOM=2`.
- For a text field, check the first typed character after a click or `f`. Use Enter to type and `e` for a Vim Normal block. Try Tab and Shift+Tab through the form and `h j k l` without entering Insert. [Form tests](crates/sable/tests/form_entry.rs) check text delivery and validation redirects.
- Keep `#![allow(clippy::disallowed_methods, clippy::disallowed_types)]` at the `sable` crate root only, because the ban list exists to stop applications bypassing `ModalShell`.
- Separate panes, tiles, code blocks, diffs, inputs, and table rows with tonal surfaces (`bg`, `bg_sunken`, `bg_deep`, `surface`), and reserve 1px borders for button outlines, focus rings, floating overlays, and one pane split hairline.
- Give an action one key across the examples and the demo. Save, Review, Wrap and Narrow come from `SharedAction`, and an app binds nothing that the framework already does. `scripts/check-keys` compares every screen.
- Register every option in `ui.radio_group`, `ui.segmented`, and `ConfirmOption::Choice` as its own spatial target (`{group}:{key}`).
- Keep each skill entry within 2,000 bytes and each guide within 2,500. Link every guide from its own `SKILL.md` and include Rust examples in `skill_doctest`. Keep local links in `skills/sable/` self-contained. The project skill can also link to repository docs. Verify with `nix develop -c ./scripts/check-skill` and `nix develop -c cargo test -p sable --features testkit --doc`.
- Keep docs, comments, tests, fixtures, and commits free of personal paths, email addresses, private project references, and references to plans outside the repository.

Update this file when the layout changes.
