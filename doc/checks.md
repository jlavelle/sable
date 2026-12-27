# Checks

Run the smallest check that can fail for the change you just made. Back to the [documentation index](README.md).

| When | Run |
| --- | --- |
| After a batch of edits | `nix develop -c ./scripts/check-quick`, or with the names of the suites to run |
| After a change that a picture would show | `nix develop -c ./scripts/check-examples <name>` for the affected examples |
| Before a commit | `nix develop -c ./scripts/check` |
| Once on the last commit of a batch, and before a push | `./scripts/check-ax-gates` |

- `check-ax-gates` includes everything in `check`. A commit that passed it needs neither again.
- A change to docs alone needs only `scripts/check-skill` and `cargo test --doc`.
- Collect the findings of a review and fix them together, then run the full check once.
- A reviewer runs the suites for the behavior in question, not the full check. The author's run covers the rest.
- Stop when a check fails, and rerun only the failed suite or replay until it passes. `check-tests` and `check-examples` name it.
- Run one full check at a time on a machine. Two at once make replays miss their time limits.

## The time cap

`check` has a cap of 4 minutes and `check-ax-gates` one of 8, with the dependencies already built. Both print the time of each stage and warn when they pass the cap. They don't fail, because another build on the same machine can slow them down.

If your change takes a check over its cap, bring it back under in the same batch:

1. Find the stage and the slowest suites in the output.
2. Look for waiting. A test should advance the harness clock, and a replay should use `wait_app` instead of a pause.
3. Merge replays that show the same behavior. Test behavior in the harness, and keep a replay for what only a real compositor shows, such as the pointer, the clipboard, a resize or the pixels.
4. Split a suite that runs much longer than the others, because the suites run side by side.
5. Lower the number of cases in a property test last. Run more cases once by hand when you change the code it covers.

`SABLE_TEST_JOBS` and `SABLE_VISUAL_JOBS` set how many suites and replays run at once. Lower them if memory is short.

`Cargo.toml` optimizes the dependencies in the dev profile. Sable's own crates stay unoptimized, because optimizing them makes a rebuild after an edit take longer than the tests save.
