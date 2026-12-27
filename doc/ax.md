# Agent Experience (AX)

Sable owns focus, overlays, copying and key routing. The application chooses the subject, the action and what counts as success. The [authoring skill](../skills/sable/SKILL.md) starts with a complete screen. Use the [review method](review.md) to check what a person can see and what the application actually did.

## Diagnose a failure

Start from the last good input. In a test, print `format_bounded_digest(&h.observe(), 1200)`. Read the first failing tag and inspect the corresponding IDs, clip or application field. In a [native run](../skills/sable/references/driver.md), open that step's screenshot beside its `report.json` entry. Keep large traces on disk.

| Symptom | Inspect and repair |
| --- | --- |
| A test needs `gpui::size` | Set logical dimensions with [`ShellTestHarness::with_viewport(app, 400., 520.)`](../skills/sable/references/testing.md). |
| `E0277` mentions `ModalItem` | Implement [identity, yank and search](../skills/sable/references/collections.md) on the row type. Use a key that survives sorting. |
| `[GHOST-TARGET]` or `[FRAME-DUP-ID]` | Mount each returned control exactly once. Build controls only for the active branch. Use stable, distinct IDs even when labels repeat. |
| The preview ignores a message-only edit | An idle field and a misspelled ID both give `None` from `editing_value`. Bind the [editor and preview](../skills/sable/references/editing.md) once with `ui.vim_editor`. Click Save from Insert. |
| A shortcut acts on the wrong record | Inspect `local_commands` while the guide is open. Bind the [record and attempt](../skills/sable/references/settings.md) in the message and validate both before accepting a reply. |
| A shortcut opens the right record but Enter reopens the previous one | In Normal mode request `ctx.focus_control(id)` for the incoming editor or its selector in the same update. A still-mounted selector keeps focus unless directed elsewhere. `default_focus` applies when the old control disappears. |
| A filtered row seems to linger | `h.has_target(id)` checks the active layer, including offscreen rows. Use `h.assert_target_visible(id)` for fit. For a choice card, check its title with `target_label`, then the copied data with `y y`. |
| A table loses its keyboard route at zero matches | Mount [`ui.table_filter_reset`](../skills/sable/references/collections.md) with the table ID. Filter from a toolbar, correct the query and press Enter. Check the actual record opened. |
| A retry resends completed work | Read [`ctx.table_selection`](../skills/sable/references/batch.md) before review. Capture the ordered matching IDs, revalidate on confirmation and `unmark` each success. Assert every call, including retries. |
| Reading jumps when a reply arrives | Use [`ui.live_log`](../skills/sable/references/live-log.md) with a stable key per entry, or `ui.live_list_with` for rows that take focus. Edit an earlier message and check the visible passage and clipboard after reflow. A raw scroll offset can stay fixed while the text moves. |
| The driver finished but a click had no effect | Assert the new value and the unchanged record separately. Compare `target_bounds` to the painted edges. Try a coordinate just outside the control. |
| Stop sometimes runs the next job | In the [harness](../skills/sable/references/testing.md) send `h.press_at(x, y)`, inject the reply, then `h.release_at(x, y)`. Also finish a partial hint. Validate the request ID even if the new action has the same label. |
| `[FRAME-OPTION-KEY]` | Give every option a nonblank key, including Any. Use `("any", "Any")` and map `"any"` to `None` in the handler. Inspect `group:any` in the driver. |
| `[FRAME-EMPTY-YANK]` or `[YANK-AUDIT]` | A data control needs a real payload. A row of [`list_with`](../skills/sable/references/documents.md) can be an empty line with `YankPayload::line("")`. Use [action_button](../skills/sable/references/controls.md) with `None` for a command. For literal text, `ui.copy_button` preserves whitespace on click, Enter, Ctrl+c and `yy`. |
| The modal starts on Close or its preview goes stale | Use [open_modal and CustomModalSpec::live](../skills/sable/references/dialogs.md). Give the first field’s ID and read the current model in the body. Test a worker reply during the preview. |
| A resize shows the wrong record | Group controls with [focus_column](../skills/sable/references/list-detail.md). Mount the active column and use `focus_in_column` to switch. Test with focus on a shared toolbar too. |
| Enter acts on the wrong item after a new arrival | Assert the focused ID, open key and next Enter effect independently. Try [adding an item while scrolled](list-detail-review.md) and withdrawing a command between keys. |
| `[SCROLL-UNBOUNDED]` | Trace the [bounded height](../skills/sable/references/layout.md) from the pane through `padded_fill` and `fill_stack` to the scrolling child. |
| `[FOCUS-CLIPPED]` | Build controls inside `scroll_area`. Compare current bounds to the containing clip after the layout settles. Recheck on first render, wheel and resize. |
| `[FOCUS-OFFSCREEN]` | Limit content that grows, such as a preview, with `TextFit::Clamp`, or put the pane in `scroll_area`. |
| Checks pass but the task fails | Name the expected record or bytes independently. Inspect `h.read_app`, a fake service or the system clipboard. A focus ID cannot establish that the right data changed. |
| The answer is below the fold | Wrap the first useful result in `ui.region("answer", child)` inside `scroll_area`. Reveal it after the change. Verify `h.assert_region_visible("answer")` and `h.assert_target_visible(id)` together. |
| A live preview is hard to test | Compare `h.region_text("preview")` with the expected text while the editor still owns the value. Check visibility separately. The harness reads selectable text even beyond the clip. |
| Typing loses a character | Check `mode_badge` for `INSERT`. `VimEdit` also covers normal commands. Use [editing_mode](../skills/sable/references/editing.md) for hints. |
| Cancel appears to work | Reopen the saved record. Deliver an old reply with `h.dispatch_app_msg` and assert it cannot change the saved value, draft or request count. |
| A driver check seems to do nothing | Run `nix develop -c ./scripts/sable-drive --check --example text-input`. Unknown keys fail before launch. Put application assertions under `expect.app`. |

## Updating local commands and tests

`[KEYMAP-RESERVED]` names the action that owns the key. Bind Save, Review, Wrap or Narrow with [`bind_shared`](../skills/sable/references/modes.md), and pick a free letter for anything else. A `LocalBinding` literal needs `shared: None`.

`LocalKeymap::bind` accepts literals and owned labels. A `LocalBinding` now owns its `String` label. In a struct literal use `label: "Save".into()`. When borrowing a binding pass `binding.label.as_str()` to a function that expects `&str`. A hand-built `ShellObservation` needs `local_commands: None` for the closed guide. Use the [harness](../skills/sable/references/testing.md) for a real snapshot.

If a worker revokes an action, call `ctx.expire_local_commands(reason)` after the model change. This retires missing or renamed entries in an already open guide and palette. It preserves the earlier message for a matching key and label, so it cannot establish that a revision still matches. [Recheck the underlying data](interaction.md#show-keys-that-work-here) in the handler.

## Structural laws

1. **Model, view and update.** [`ModalApp`](../skills/sable/references/api.md) renders through `UiFrame`. Messages go to `update` with a `ShellCtx`. Optional subscriptions deliver worker messages. A screen can declare [Capture bindings](../skills/sable/references/modes.md). Sorting a table changes its view order. Cell edits deliver a message through `on_commit`.
2. **Yank and search.** Each collection item implements `ModalItem` with `item_key`, `yank_item`, `search_haystack` and optional `yank_selection`. A missing implementation produces `E0277` with a repair template.
3. **Mounted controls.** Interactive builders register controls and return a `#[must_use] SableElement`. Dropping a registered control leaves no bounds for it in the current frame.
4. **GPUI dependencies.** Application crates import `sable::prelude::*` and reach GPUI only through `sable`. The [metadata check](../scripts/check-zero-gpui) enforces this for `sable-demo` across normal, dev and build dependencies. Clippy bans bypasses and the gates check for lint suppressions.
5. **Choice targets.** Every option in `ui.radio_group`, `ui.segmented` and `ConfirmOption::Choice` has its own `{group}:{key}` target. Move with `h/l`, select with `x` or Enter and hint each option directly. [Surface and focus cues](design.md#show-what-belongs-together) need visual review.
6. **Bounded observation and compiled examples.** `format_bounded_digest(obs, budget)` returns at most `budget` characters. [`check-skill`](../scripts/check-skill) checks local links, page sizes and Rust example coverage. The [authoring skill](../skills/sable/SKILL.md) travels on its own. The [examples project skill](../skills/sable-examples/SKILL.md) can link across the repository. Keep each entry within 2,000 UTF-8 bytes and each guide within 2,500. Run `nix develop -c cargo test -p sable --features testkit --doc` for the Rust examples, including the [queue confirmation test](../skills/sable/references/confirm.md).

## Runtime invariants

`sable::testkit::verify_app_laws`, `verify_local_commands` and the control socket use `ModalShell::check_invariants`. `verify_local_commands` opens every `,` command at one window size and tabs through the result, which finds dialogs that `verify_app_laws` never opens. `verify_zoomed` zooms to 200% at 800×1040 and 1280×720, moves to every control and checks that each comes into full view. The tags describe structural failures.

| Tag | Meaning |
| --- | --- |
| `[FOCUS-MISSING]` | The active layer has no control with the focused ID. |
| `[EDIT-MISSING]` | Vim mode is active but the focused target has no matching edit callback. Check field IDs and editable column keys during reflow. |
| `[OVERLAY-DUP]` | Two overlays share an `OverlayId`. |
| `[FRAME-MODAL-APP]` | A live body expects a different app with the same message type. Use a method of the current app, e.g. `Self::options`. |
| `[FRAME-MODAL-DISMISS]` | `ui.dismiss_button` belongs in a custom dialog. On a screen, use an action with a message. |
| `[FRAME-MODAL-BAR]` | Mount a [command bar](../skills/sable/references/commands.md) in a screen pane. Use ordinary action buttons in a dialog. |
| `[FRAME-LOG-KEY]` | Each entry in a live log needs a unique, nonblank key. Reuse it for edits. |
| `[SPLIT-BOUNDS]` | A pane is outside its allowed size. |
| `[RESIZE-OVERLAY]` | Resize mode is active while an overlay is open. |
| `[FOCUS-HANDLE-LOST]` | The shell's GPUI `FocusHandle` lost window focus. |
| `[GHOST-TARGET]` | A registered control has no bounds from the current render epoch. |
| `[FOCUS-CLIPPED]` | The focused control is outside its viewport while another target is visible in that clip, or a focused table row is clipped. |
| `[FOCUS-OFFSCREEN]` | The focused control is outside the window on a page without a scroll area, or outside the visible part of its dialog. |
| `[SCROLL-UNBOUNDED]` | A content clip overflows its pane or has no rendered bounds. |
| `[FRAME-DUP-ID]` | The frame repeats a control ID. |
| `[FRAME-DUP-TABLE]` | A dialog repeats the ID of a table on the screen under it. Give the table in the dialog its own ID. |
| `[FRAME-EMPTY-YANK]` | A data control registered a blank payload. A Vim field carries its literal value, including whitespace. An empty field leaves the clipboard untouched. |

In [text mode](interaction.md#copy-displayed-text), the caret takes the place of the parked control. When the wheel carries it outside the clip, an edge mark points back and Enter reveals it. A visual yank reveals the start of the selection. Leaving text mode reveals the previous control.

## Gates

`./scripts/check-ax-gates` runs all eight gates. Use `nix develop -c ./scripts/check` for the first seven, with the tests at 100% only.

Use `nix develop -c ./scripts/check-examples live-reading` to run [one example and its extra cases](examples.md#visual-tour). The [runner](../scripts/check-examples) builds the requested examples and starts one private compositor per replay. Omit the names for the full set. Replays run serially by default. `SABLE_VISUAL_JOBS=3 ./scripts/check-ax-gates` runs up to three at once. The driver check rejects missing scenarios, unregistered ones and duplicate output paths.

1. `cargo fmt --check`
2. `cargo metadata` check that `sable-demo` reaches `gpui` only through `sable`
3. No `#[allow((clippy::)?disallowed*)]` attributes in `crates/sable-demo/`
4. [`./scripts/check-sizes`](../scripts/check-sizes), which fails when the framework draws or measures a size without its [scale](../crates/sable/src/scale.rs), and `cargo clippy --workspace --all-targets --features sable/testkit -- -D warnings`
5. [`./scripts/check-tests`](../scripts/check-tests), which runs the framework tests beside those of the demo and its examples. `SABLE_TEST_ZOOM=2` runs them again in windows twice as large, where every logical size must come out the same. The [feedback CLI](feedback.md), [driver checks](../scripts/check-driver) and skill checks follow, then `cargo test --doc`
6. [`./scripts/check-keys`](../scripts/check-keys), which fails when one action has two keys across the examples and the demo, or when a `,` key only repeats a framework key. The message names both. Without an argument it runs the example tests itself. [`./scripts/check-wording`](../scripts/check-wording) reads the same record and fails when an example calls itself a demo or explains a key.
7. `./scripts/check-compile-fail`, which checks for the `E0277` error and the `ModalItem` repair hint
8. `./scripts/headless-sway ./scripts/sable-drive --scenario ./scripts/demo-scenario.json --out ./screenshots/sable-demo`, which drives the demo (or any app passed via `--bin` and `--app-id`) in a private headless Sway session, checks the state after each scenario step, and saves a screenshot of each

Gate 8 runs [all seventeen examples](examples.md) in light and dark at 1440×900, 600×450, 400×520 and 640×360. Each main sequence has a matching `scripts/<name>-scenario.json`. The [gallery builder](../scripts/example-gallery) checks each report against the step list, verifies PNG dimensions and indexes the painted theme at each step. Inspect the [visual tour](examples.md#visual-tour) after a run.

- [Reading focus](../scripts/typography-focus-scenario.json) resizes a focused article until it fits. [Text selection](../scripts/typography-text-scenario.json) resizes a selection, copies backwards and checks the next character to verify caret placement. [Display scale](../scripts/typography-scale-scenario.json) holds 600×450 logical pixels while changing the output from 1× to 2×, at 100% and at a zoom of 130%.
- [Document](../scripts/document-scenario.json) compares the clipboard with both JSON files, a line, the report and a backwards selection after horizontal scrolling. [Reflow](../scripts/document-reflow-scenario.json) resizes an open explanation from wide enough to hide its scrollbar to narrow enough to wrap again.
- [Choices](../scripts/choices-pointer-scenario.json) and [Typography](../scripts/typography-pointer-scenario.json) double-click through a key panel, dismiss it and exercise the same spot again. Check the saved destination and the clipboard bytes.
- [Text input](../scripts/text-input-paste-scenario.json) pastes through the compositor clipboard. [Actions](../scripts/actions-scenario.json) waits for a timed reply. The [harness](../skills/sable/references/testing.md) also injects duplicate and out-of-order replies.
- At 320×360, [Settings entry](../scripts/settings-entry-scenario.json) checks the whole field before typing. [Text input](../scripts/text-input-tab-scenario.json) holds Tab and verifies the exact draft. [Live reading](../scripts/live-reading-editing-scenario.json) interrupts Insert with a click. See the [workflow replays](workflow-review.md).
- The [caret replay](../scripts/live-reading-caret-scenario.json) captures `Ba`, then `Bal` with the caret moved left. The [pixel check](../scripts/check-caret) compares the same field at the same insertion point. A hidden letter still passes the check for a single post containing `Bal`.
- [Settings](settings-review.md) uses `--arg=--manual` for the tour and the [input scenario](../scripts/settings-input-scenario.json) at 580×360. The [worker scenario](../scripts/settings-worker-scenario.json) lets the real subscriptions finish during Insert and between command keys.
- [List and detail](list-detail-review.md) checks two reports with the same title. The [search scenario](../scripts/list-detail-search-scenario.json) tests a 320×360 dialog, inclusive times and a scrolled click. The [worker scenario](../scripts/list-detail-worker-scenario.json) checks an interrupted confirmation, the exact clipboard bytes and an expired shortcut.

Six more tasks also run at 320×360 in both themes. The extra scenarios cover transitions that a gallery frame can miss.

- [Screen composition](../scripts/screen-composition-scenario.json) checks the full published text. Its [long notice](../scripts/screen-composition-proof-scenario.json) must scroll to the end with both actions in view. [Adaptive commands](../scripts/adaptive-commands-appear-scenario.json) resizes while a command moves out of More during search.
- [Scannable rows](../scripts/scannable-rows-resize-scenario.json) checks the platform copied on either side of a disappearing column. [Batch actions](../scripts/batch-actions-worker-scenario.json) reorders the queue, retires a stale assignment and verifies the recipients of the next one.
- The [feedback replay](../scripts/batch-actions-pin-scenario.json) starts a note before a reorder. A [pixel check](../scripts/check-pin) locates the marker on the same report afterwards. A correct saved ID alone can miss a marker drawn over the wrong report.
- [Live reading](../scripts/live-reading-selection-scenario.json) holds a selection through a reply and reflow, starting at 400×520. [Data states](../scripts/data-states-scenario.json) uses `--arg=--manual` for deterministic delivery. Its [worker run](../scripts/data-states-worker-scenario.json) delivers replies out of order during typing.
- [Drag into the margin](../scripts/live-reading-pointer-scenario.json) on a short wrapped line. Picking the closest glyph in two dimensions once copied words from the longer line above. Check the actual clipboard for `sector C.` and repeat with a drag across the wrap.

## Reading a driver report

Use [`--example`](../skills/sable/references/driver.md) for a single run. `--check` reads the scenario without starting the application or executing `run` steps. It checks field names and shapes. Runtime assertions still need a launch. Keep scenarios trusted, since `run` executes commands.

`report.json` starts as `[]`. The driver replaces it atomically after each step. Reopen the path to see progress. A timeout leaves the completed prefix. Verify the exit status and expected step count before treating a run as complete. Each step records `mode_badge` and four standard maps. `app`, `regions`, `target_bounds` and `table_rows` are empty when no values were requested. A nested path such as `draft.phone` appears as one key under `app`. A missing path stays absent. A real null value is recorded as `null`.

Use `--report-app phase` and `--report-region decoder` to track a value or a block across every step. Repeat either flag for more names. A closed decoder appears as `"decoder": null` if its block is unmounted. Reporting a region allows it to be clipped. Assert `regions_in_view` where the result should fit. `--report-targets` also includes visible control IDs. Keep private text out of these fields and review captures locally.

`local_commands` records the open local guide’s key-to-label map. Check part of the map with `"local_commands":{"w":"Retry job","s":null}`. This requires the advertised Retry command and no binding for `s`. Use `"local_commands":null` to require a closed guide. `active_hints` checks control IDs against lowercase tags. The report includes these labels on request or with `--report-targets` during hint mode. A request parses the full key sequence before sending any keys and budgets one frame per token. On timeout inspect state before retrying an action.

The headless driver waits for the fullscreen layout before sending keys. During a resize, it waits up to four seconds for the requested geometry before checking the step. A driver step can assert `viewport` as a width and height pair in logical pixels, `display_scale` as the physical pixel ratio and `zoom_percent` as the user’s zoom. Positions in `target_bounds` and `click_at` are divided by the zoom. The `content_scroll_at_top` and `content_scroll_at_end` expectations take arrays of mounted scroll IDs. They check settled offsets against the requested edge within one logical pixel. A missing clip fails the assertion. Use `content_scroll_gt` to require that a view actually moved. The report records both the offset and maximum for each active area. Use `status_msg` to check the displayed action result.

For panned source, `horizontal_scroll_at_start`, `horizontal_scroll_at_end` and `horizontal_scroll_gt` check the native offsets. `horizontal_scroll_absent` checks that wrapping or a change of view removed the track. For a table, use `selection_counts` to check persistent marks and `visual_range` to check the proposed range in view order.

`"table_rows": {"jobs": 4}` checks the entire filtered table, including offscreen rows. `targets_include` checks visible ID prefixes. `focus_in_viewport: true` checks the focused control against the window. Use `regions_in_view: ["answer"]` for an entire named result inside a scroll area. `ShellObservation::regions` reports bounds, the effective clip and `fully_visible`. The check allows half a logical pixel for rounding and fails on empty or unmeasured regions. Covered base regions drop out when a modal opens. A clipped document can be expected. Give a short answer, summary or first useful line its own name.

Use `targets_in_view` to check exact control IDs against scroll clips. `--report-targets` includes the logical bounds and effective clip. The [driver](../skills/sable/references/driver.md) accepts one pointer gesture per step inside `scripts/headless-sway`. Use `"click_at":"save"` or `"double_click_at":[170,296]`. A named click requires the entire control to fit. A keyboard guide can still intercept the press. Check what changed after the gesture.

For a native selection test, [scroll and drag](../scripts/live-reading-pointer-scenario.json) with `"wheel":{"at":[163,198],"steps":-8}` then `"drag":[[12,149],[211,148],[58,174]]` in separate steps. Negative steps scroll up. Coordinates are logical pixels. Check the selected bytes against a known passage. `TextSelection` alone also passes when the drag hit the wrong message.

Keep the evidence in `--out`. When `TMPDIR` is relative or longer than 54 bytes, `headless-sway` uses a private temporary directory under `/tmp` so the Sway and driver socket names fit. The wrapper removes this directory on exit.

For a clipboard check, send a real Wayland key in `run`. The control socket can exercise application state without writing to the compositor clipboard. In a new Sway session, `wtype -s 120 -M ctrl -k c -m ctrl -s 140` gave the virtual keyboard time to connect. A delay before starting `wtype` could still lose the first key. Verify the mode transition and compare `wl-paste --no-newline` to the exact expected bytes. See the [text selection replay](../scripts/typography-pointer-scenario.json).

Geometry checks do not inspect text inside a block. Compare the PNGs for wrapping, legibility and the effect of selecting or focusing a control. See the [reminder review](reminder-review.md).
