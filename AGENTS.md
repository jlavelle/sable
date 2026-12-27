# sable

Typed keyboard-first modal GUI framework for GPUI 0.3.0 and `vim-engine-rs`.

## Commands

- Run Cargo and the scripts through `nix develop -c <command>`, because the toolchain, native libraries, and Sway come from the flake.
- After a batch of edits: `nix develop -c ./scripts/check-quick`. It type-checks everything and runs the suites you changed. Name suites to pick them, as in `./scripts/check-quick shared_keys settings -- section`.
- Before a commit: `nix develop -c ./scripts/check`
- Once per finished batch and before a push: `./scripts/check-ax-gates`, which adds the 200% zoom tests and the replays. Don't run `check` on the same commit as well.
- Keep `check` under 4 minutes and `check-ax-gates` under 8. Both print the time per stage. A change that takes one over its cap makes it faster or merges tests in the same batch, as [doc/checks.md](doc/checks.md) describes.
- Replay selected examples in both themes with `nix develop -c ./scripts/check-examples batch-actions live-reading`. Register extra scenarios and launch flags in [check-examples](scripts/check-examples).
- Check the light theme visually: `nix develop -c ./scripts/headless-sway ./scripts/sable-drive --light --scenario ./scripts/demo-scenario.json --out ./screenshots/sable-demo-light`
- Build and test in the Nix sandbox: `nix flake check`
- Run or consume the standalone driver package/app: `nix run .#sable-drive -- --bin <path> --app-id <id> --scenario <json> --out <dir>`
- Format Nix files: `nix fmt`

## Examples and review

- When building or iterating on a runnable example, use the [Sable examples project skill](skills/sable-examples/SKILL.md). It covers adversarial review to a fixpoint and turning session evidence into improvements to Sable.
- Run an example on the tabbed Sway review workspace with `nix develop -c ./scripts/sable-example typography`.
- Start a new screen with [composition](doc/examples.md#screen-composition) and [adaptive commands](skills/sable/references/commands.md). For dense data use [rows](skills/sable/references/collections.md) and [batch actions](skills/sable/references/batch.md). Check [reading position](skills/sable/references/live-log.md) and [request order](skills/sable/references/data.md) when updates can arrive during input.
- For a live review, `./scripts/sable-feedback watch` streams pending and new notes. See [doc/feedback.md](doc/feedback.md) for storage and resolution.
- `list-detail` combines a scrolled inbox, a [live dialog](skills/sable/references/dialogs.md) and one draft per report. See the [review replays](doc/list-detail-review.md) for the 320×360 search and timed closure. [Column focus](skills/sable/references/list-detail.md) determines which side stays mounted after a resize.
- Each example under `crates/sable-demo/examples/` uses only the public Sable API. Keep the [example guide](doc/examples.md) current. Each example has a matching `scripts/<name>-scenario.json` in the visual gate. Register its question and three key steps in `scripts/example-gallery`. The replays write `screenshots/examples/index.html`. `settings` combines `layout`, `actions`, `text-input` and `choices`. Shared presentation, validation and delivery choices live in `examples/support/{reminder,minutes,delivery}.rs`.

## Read before working

- Use the [authoring skill](skills/sable/SKILL.md) for public API examples and task-specific guides.
- `nix develop -c ./scripts/sable-drive --example <name> --check` validates a scenario. `scripts/check-driver` checks every shipped scenario and rejects misspelled assertions. Use `click_at`, `double_click_at`, `drag` or `wheel` for [native pointer events](scripts/live-reading-pointer-scenario.json) in `scripts/headless-sway`. The packaged driver includes `scripts/sable_pointer.py`. See the [reminder review](doc/reminder-review.md) and [Settings review](doc/settings-review.md) for reproductions. Use `--arg=--manual` for the Settings tour and run the worker scenario without it.
- Start with [design principles](doc/design.md). Show mockups or matched captures before a visual choice. [Review](doc/review.md) both visible results and actual effects.
- What to run when, and the time caps: [doc/checks.md](doc/checks.md)
- Structural laws, runtime invariants, and gates: [doc/ax.md](doc/ax.md)
- Theme format and switching: [doc/themes.md](doc/themes.md)

## Gotchas

- Keep `gpui` out of `crates/sable-core`, which stays headless.
- Write sizes in the framework as logical pixels. `px` and `stroke` in `crates/sable/src/scale.rs` turn them into pixels on screen, and `logical` turns a measurement or a pointer position back. `scripts/check-sizes` rejects a size that skips them. When you change layout or pointer code, run its tests again with `SABLE_TEST_ZOOM=2`.
- For a text field, check the first typed character after a click or `f`. Use Enter to type and `e` for a Vim Normal block. Try Tab and Shift+Tab through the form and `h j k l` without entering Insert. [Form tests](crates/sable/tests/form_entry.rs) check text delivery and validation redirects.
- Keep `#![allow(clippy::disallowed_methods, clippy::disallowed_types)]` at the `sable` crate root only, because the ban list exists to stop applications bypassing `ModalShell`.
- Separate panes, tiles, code blocks, diffs, inputs, and table rows with tonal surfaces (`bg`, `bg_sunken`, `bg_deep`, `surface`), and reserve 1px borders for button outlines, focus rings, floating overlays, and one pane split hairline.
- Give an action one key across the examples and the demo. Save, Review, Wrap and Narrow come from `SharedAction`, and an app binds nothing that the framework already does. `scripts/check-keys` compares every screen.
- On a page of an example, say what state things are in, what a confirmation will change, and how to get back something hidden. The bottom bar names the keys. `scripts/check-wording` rejects a line that explains a key or calls the example a demo.
- Register every option in `ui.radio_group`, `ui.segmented`, and `ConfirmOption::Choice` as its own spatial target (`{group}:{key}`).
- Keep each skill entry within 2,000 bytes and each guide within 2,500. Link every guide from its own `SKILL.md` and include Rust examples in `skill_doctest`. Keep local links in `skills/sable/` self-contained. The project skill can also link to repository docs. Verify with `nix develop -c ./scripts/check-skill` and `nix develop -c cargo test -p sable --features testkit --doc`.
- Keep docs, comments, tests, fixtures, and commits free of personal paths, email addresses, private project references, and references to plans outside the repository.

Update this file when the layout changes.
