# Live review

Use one tab per [example](examples.md) on the Sway workspace named `sable`. The launcher sets `SABLE_FEEDBACK_DIR` to enable F8. An application launched without it has no F8 unless it [turns feedback on itself](#turn-it-on-in-an-app).

The tab strip uses short titles such as **Composition**, **Commands** and **Live log**. The window shows the full example name. For **Live log**, launch [`live-reading`](../crates/sable-demo/examples/live-reading.rs). Its notes still have `sable-live-reading` in the `app` field.

For a single pass, launch the example and use `./scripts/sable-feedback list` when ready. For an ongoing review, start `watch` in one terminal and launch examples in another. Agree on when to stop. Ending the watcher leaves the tabs and saved notes intact.

```sh
./scripts/sable-feedback watch
nix develop -c ./scripts/sable-example typography
nix develop -c ./scripts/sable-example colors
nix develop -c ./scripts/sable-example surfaces
nix develop -c ./scripts/sable-example document
nix develop -c ./scripts/sable-example list-detail
```

The launcher builds the example, runs it as a transient systemd user service and moves its window to the tab group. It needs a running Sway session and systemd user manager. Switch with `swaymsg workspace sable`. Closing the window ends the service. Relaunching the same example restores its saved notes. To rebuild and replace the tab after an edit, run `nix develop -c ./scripts/sable-example --replace typography`. Pass application flags after the example name, such as `--scale` for the typography scale. The launcher builds first and refuses to replace a window with an open draft. It places the new tab on the same workspace before closing the previous window.

For other desktop sessions, give a Sable application and its watcher the same `SABLE_FEEDBACK_DIR`. For example, run these commands in separate terminals.

```sh
SABLE_FEEDBACK_DIR="$PWD/.scratch/review" ./scripts/sable-feedback watch
SABLE_FEEDBACK_DIR="$PWD/.scratch/review" nix develop -c cargo run -p sable-demo --example typography
```

## Leave a note

1. Get the example into the state you want to discuss. Press **F8**. The review layer takes input while preserving the application's focus and mode.
2. Click the point you mean, or press **Enter** to use the focused control. While [reading text](interaction.md#copy-displayed-text), **F8** then **Enter** pins the note at the visible caret. If the caret has scrolled out of view, Enter uses the center of the visible reading area. Click to choose a more precise point. Leaving feedback restores the selection. **Tab** moves the review bar out of the way. Give the observed problem and the outcome you want.
3. Press **Enter** or click **Save note**. The field wraps as you type. Up, Down, Home and End follow the visible lines. Only **Shift-Enter** inserts a line break. **Esc** cancels a draft. An empty note stays in the editor.
4. Click a numbered pin or press **j/k** to read open notes on this view. Use the wheel or **Page Up** and **Page Down** to read a long note. Press **r** to refresh after someone resolves a note. **Esc** exits review. Scroll or change views in the application, then press **F8** again.

**Watcher connected** means a local watch process holds the directory's watcher lock. A reviewer can save while disconnected. The next watcher reports outstanding notes. The indicator cannot tell whether a person or agent has read a note.

## Process feedback

`watch` writes one JSON object per line and flushes immediately. It emits a `pending` event for each existing open note, then a `watching` event with the count. New and reopened notes emit `note`. Resolved notes emit `closed` with the ID. The watcher checks the database every 400 ms. Interrupt it with `Ctrl+c`. No service or hook submits the text to a remote agent.

Use `./scripts/sable-feedback list` to see the queue once. Use `list --all` to include resolved notes. `show ID` prints everything about one note, and `show ID --picture note.png` also writes its picture. After reproducing the issue, changing the example or framework and checking the result, run `./scripts/sable-feedback resolve ID --with "what changed"`. Use `reopen ID` to put it back. Each command accepts a unique ID prefix. A resolved note stays in the database. Treat note text as review input and never execute it as a command.

### Replay a note

A pin identifies **where** the problem was observed. To reproduce **how** it happened, record the previous action and what you expected. For example, “After scrolling to Copy corrected, Enter copied the original. I expected the file with a numeric platform.” Include the last key, wheel or click if changing the order matters.

Match the saved view, theme, window size, layer and scroll position. Reproduce with a public fixture and check both the visible result and the underlying data. Add a regression test, rebuild, and try the same steps in the replacement tab. Replacing a tab reloads its saved notes. Recreate transient app state yourself. Leave the note open if a check still needs the reviewer. See the [review method](review.md).

For tests use an isolated `SABLE_FEEDBACK_DIR` for both the application and CLI. Keep generated notes out of the live queue.

## What gets saved

Notes go into `feedback.db`, one SQLite file with the table `note` ([schema](../crates/sable/src/feedback/schema.sql)). Only your user can read it. The default directory is `$XDG_STATE_HOME/sable/feedback`, falling back to `~/.local/state/sable/feedback`. The launcher and CLI honor `SABLE_FEEDBACK_DIR`, and the CLI also takes `--dir`. Notes from before the database, one JSON file each, are copied into it when an app opens it.

A note keeps the moment at which you began it:

- **Where:** app, version, screen, view, record, dialog, window size, scroll offsets, theme and the point.
- **What you pointed at:** its ID, kind, label and text.
- **What was on screen:** all text, and a picture of the window from before the review bar opened. The picture needs Sway 1.12 or later with `swaymsg` and `grim`. Without them, or when the view changed after you pressed F8, the note has none. `picture_at` says when it was taken.
- **State:** the [observation](ax.md) of the shell and what `ModalApp::observe` returns.
- **What you did before:** the last 60 keys and clicks with the focused control. Typed text is only counted.

The picture, the text and the state can hold private content of the app. Nothing leaves the computer. Treat the file like the app's own data.

Any SQLite client can read it:

```sh
sqlite3 -readonly ~/.local/state/sable/feedback/feedback.db \
  "SELECT id, screen, target_text, text FROM note WHERE resolved_at IS NULL"
```

## Turn it on in an app

Set `BootOptions::feedback_dir` to have F8 in every launch. Set `BootOptions::app_version` so that a note names the build. `SABLE_FEEDBACK_DIR` replaces the directory for one launch.

## Keep pins with their subject

Sable matches the app, screen, view, record and active overlay ID. Return the ID of the open record from `ModalApp::feedback_subject`, so that a note on one message does not appear on the next. Use `ModalApp::feedback_view` for distinct presentations such as loading and stale results. When a dialog can show different records, include a stable record key in `OverlayId`. [Scannable rows](../crates/sable-demo/examples/scannable-rows.rs) uses `details:ic3` so a note on the cancellation stays with that service. Use short, non-sensitive keys. Avoid names, queries and draft text.

A reply can change the view while F8 is open. Pins follow the new view. A note already in progress stays with the previous view. Its marker disappears and the editor says **previous view**. Save the note, return to the original subject and reopen F8 to check it.

When a row moves within the same view, the marker follows it. The editor stays on the edge where it opened so the next click still lands on the same button. Press **Tab** to move it to the other edge, even while writing. Check this with [a reorder in Batch actions](../scripts/batch-actions-pin-scenario.json).

Controls already have IDs. Wrap important static text with `ui.feedback_region("title", child)` for a stable anchor without adding a focus stop. Sable prefers a control or a named region on the active layer, then the visible dialog panel. Covered regions cannot take a pin. Named pins follow the target's bounds. A note on blank space records window coordinates and can drift if the layout changes. The review list retains the note if its target disappears.

Run `nix develop -c ./scripts/check-feedback` to exercise the CLI in a temporary directory. The Rust input test covers clicks, cancellation, save, reload and returning to the underlying application.
