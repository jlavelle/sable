# sable

Typed keyboard-first modal GUI framework for GPUI 0.3.0 and `vim-engine-rs`.

## Commands

- Run Cargo and the scripts through `nix develop -c <command>`, because the toolchain, native libraries, and Sway come from the flake.
- Check formatting, the GPUI wall, clippy, tests, doctests, and the compile-fail gate: `nix develop -c ./scripts/check`
- Run all seven gates, including the headless Sway visual suite: `./scripts/check-ax-gates`
- Check the light theme visually: `nix develop -c ./scripts/headless-sway ./scripts/sable-drive --light --scenario ./scripts/demo-scenario.json --out ./screenshots/sable-demo-light`
- Build and test in the Nix sandbox: `nix flake check`
- Run or consume the standalone driver package/app: `nix run .#sable-drive -- --bin <path> --app-id <id> --scenario <json> --out <dir>`
- Format Nix files: `nix fmt`

## Read before working

- Structural laws, runtime invariants, and gates: [doc/ax.md](doc/ax.md)
- Theme format and switching: [doc/themes.md](doc/themes.md)

## Gotchas

- Keep `gpui` out of `crates/sable-core`, which stays headless.
- Keep `#![allow(clippy::disallowed_methods, clippy::disallowed_types)]` at the `sable` crate root only, because the ban list exists to stop applications bypassing `ModalShell`.
- Separate panes, tiles, code blocks, diffs, inputs, and table rows with tonal surfaces (`bg`, `bg_sunken`, `bg_deep`, `surface`), and reserve 1px borders for focus rings, floating overlays, and one pane split hairline.
- Register every option in `ui.radio_group`, `ui.segmented`, and `ConfirmOption::Choice` as its own spatial target (`{group}:{key}`).
- Keep `skills/sable/SKILL.md` valid against the Agent Skills spec and compiling under `cargo test --doc`, with detailed reference tables in `skills/sable/references/`.
- Keep docs, comments, tests, fixtures, and commits free of personal paths, email addresses, private project references, and references to plans outside the repository.

Update this file when the layout changes.
