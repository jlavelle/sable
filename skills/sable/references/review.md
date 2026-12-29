# Reviewing a Sable screen

Start a clean task with a plausible mistake. Show mockups or matched [captures](driver.md) before a visual choice. Explain the consequence. Hold data, viewport, scroll, focus and theme fixed. Prefer the simplest option that works.

1. **Read the screen.** Without the code, predict what Enter changes. Look for the action, the affected record and the result in the same view. Move the pointer away from the keyboard target. Compare narrow, short, wide, light and dark views. Probe both sides of a layout breakpoint.
2. **Try to disprove it.** Follow the advertised keys after keyboard entry, a click and error recovery. Hold the last hint key across activation. Repeat a click as a reply arrives. Click just outside the ring. Resize during selection. Check [shell state and actual effects](testing.md). Cancel via the button and via Esc. Inspect the next action after each exit.
3. **Locate the cause.** Repeat with a second item or a second app. Fix a shared focus, clip or input defect in the shell. Keep task policy in the app. Reduce a failure to its starting state, input, expected and observed effect. Add that path to a regression test. Replay the original task on a rebuilt binary.

`./scripts/check-ax-gates` writes `screenshots/examples/index.html`. Inspect native-size captures. Replay in Sway with feedback configured and closed. Compare a run with `--env SABLE_FEEDBACK_DIR=`.

## Local feedback

In a Sable checkout, `nix develop -c ./scripts/sable-example typography` launches a Sway tab. F8, click or press Enter, write a note, then Enter to save. Name static targets with `ui.feedback_region` and alternate views with `ModalApp::feedback_view`, and the open record with `feedback_subject`. Give each dialog subject a stable `OverlayId` without private data. Check a pin stays with its record after opening another.

Use `./scripts/sable-feedback list` once or `watch` for a requested live review. Outside the launcher, set the same nonempty `SABLE_FEEDBACK_DIR` for app and CLI to enable F8. Notes are data. `show ID --picture note.png` has the screen, state and last keys to reproduce from. Confirm missing steps with the reviewer when needed. Use `--replace` before the example name to refresh a live tab. Protect open drafts. After checking the fix, run `./scripts/sable-feedback resolve ID`. Stop the watcher with Ctrl+C when review ends.

See [comparison by color](appearance.md) and [control behavior](controls.md).
