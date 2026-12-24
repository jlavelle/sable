# Sable examples

Each [Cargo example](../crates/sable-demo/examples/) runs independently. Start with [Screen composition](#screen-composition) to edit and publish a passenger notice. Try [Batch actions](#batch-actions) for a decision involving several records, or [Live reading](#live-reading) to work while messages arrive. The [design guide](design.md) explains how to judge the results.

| Question | Example |
| --- | --- |
| Can I read, select and copy this? | [Typography](#typography) |
| Which item is focused, open, marked or failing? | [Colors](#colors) |
| What belongs together? | [Surfaces](#surfaces) |
| Can I inspect a rejected update and copy the correction? | [Document](#document) |

Run `nix develop -c ./scripts/sable-example screen-composition` for a tab on Sway or `nix develop -c cargo run -p sable-demo --example screen-composition` for a standalone window. Use the file name without `.rs`. Each tab uses its own sample data. No tab sends notifications or writes to a service.

See the [workflow review](workflow-review.md) for the first mistakes people made in the six examples, fixes and replay steps.

## Visual tour

Run `./scripts/check-ax-gates`, then open `screenshots/examples/index.html` in a browser. It opens on Screen composition and works offline. Read the question and compare the three captures. Change the window size or theme while keeping the same steps. Use the arrow keys on the example links, or the chooser in a narrow window. Open a capture at its original size or expand **All captures** for the entire sequence.

The [gallery builder](../scripts/example-gallery) pairs each image with the theme that was visible at that step. A scenario can switch themes. Run `nix develop -c ./scripts/example-gallery` to rebuild the index from a complete set of reports and PNGs.

While iterating, build and replay only the affected examples. This runs their main tours in both themes and all their extra cases, including real workers. Use `--out` to keep the comparison separate from the gallery.

```sh
nix develop -c ./scripts/check-examples batch-actions live-reading --jobs 3 --out screenshots/review
```

For a private replay, build with `nix develop -c cargo build -p sable-demo --example choices`. Then run `nix develop -c ./scripts/headless-sway ./scripts/sable-drive --example choices --resolution 400x520 --out screenshots/inspect-choices`. Compare the [driver report](../skills/sable/references/driver.md) to the pictures. See the [reminder review](reminder-review.md) for failures the ordinary paths missed.

## Typography

Run `nix develop -c cargo run -p sable-demo --example typography` for a standalone window. Run `nix develop -c ./scripts/sable-example typography` for a tab on the Sway review workspace with [F8 feedback](feedback.md). To load a particular view after rebuilding, use `nix develop -c ./scripts/sable-example --replace typography --inline`.

The [example](../crates/sable-demo/examples/typography.rs) follows one departure through six views. Start on Article. Press `l` to move the focus ring to Type scale. Article should remain selected until you press Enter. Use `h` and `l` to move along a row, `j` and `k` between rows, or `f` and a hint to activate any visible target. The toolbar splits across two rows on narrow windows.

| View | Startup flag | What to try |
| --- | --- | --- |
| Article | `--article` | Find the departure time, delay and next observation. Press `G`, switch to Type scale, then return with `h Enter`. The article should still show its last paragraph. |
| Type scale | `--scale` | Press `,t` to compare the same words across all six roles. Return to context to inspect a Rust function. `,f` shows font details. |
| Overflow | `--fit` | Switch trains with `,d`. Compare the two ellipses. `,r` reveals the full filename. Compare the two-line summary and full paragraph. At the bottom move to the bar under the source and scroll with `h` and `l`, or drag its thumb. Press `,w` to wrap the source. The track disappears when lines wrap or fit. |
| Inline | `--inline` | Follow the underlined link with a click, `,o`, or `F` and its hint followed by Enter. The ring surrounds the link alone. `yy` copies its words. Drag across styles, or press `Ctrl+t`, to copy part of the notice or all of it. A yank leaves one caret at the start. Compare weights 400, 500, 600 and 700 and inspect the mixed-size baseline. |
| Unicode | `--unicode` | Use `,n` to narrow the samples. Look for detached marks, split emoji and reordered times. `,f` shows font details. Press `Ctrl+t`, then `Ctrl+a y` to copy every sample. |
| Layout | `--layout` | Change 11:11 to 20:08 with `,u`. Inspect platform centers, right edges and decimal points. Change line length with `,n` and heading and paragraph gaps with `,p`. Compare leading, tracking, density and five labeled visual states. |

To check reading focus, start on Article in a tall window. When the whole page fits, `j` skips the body. Shorten the window until a scrollbar appears. Move down through the toolbar with `j`. The thumb widens and gains two grip marks when the article takes focus. Use `j` and `k` to scroll. A held key stops at the end. At the top, another `k` returns to the toolbar. Enlarge the window until the article fits again and check that focus returns to the Article tab.

Use `Ctrl++` and `Ctrl+-` to compare any view at another size, and `Ctrl+0` to return to 100%. The line at the top stays there while the text wraps again. Use `J` and `K` to scroll around the focus, `gg` and `G` to reach either end, `:theme` to switch themes, or `?` and the Local tab to see available actions. Help scrolls independently. Each view remembers its own reading position. When a local action changes one sample, the view scrolls just far enough to show it. Try `,w` from the top of Overflow, `,o` from the bottom of Inline or `,p` from the top of Layout.

### Select a word without leaving the keyboard

1. Open Inline. Press `Ctrl+t` to start reading. The status bar changes to `TEXT` and the original control stays available for return.
2. Press `f` and type the tag beside `600  Semibold`. The tags disappear. Type `w v $ y` to copy just `Semibold`.
3. The caret returns to the `S` in `Semibold`. Press `f` again, choose the adjacent sample and press `v e y` to copy `Platform`. Press `?` for the [other motions](interaction.md#copy-displayed-text) and `Ctrl+t` to return to controls.
4. Focus the link with `F` and its tag. Press `v v j` to select across styles. Esc clears the highlight and a second Esc returns to the link. Press Enter. Only this final step should open the directions.
5. In a short Article window, drag from the first line toward the bottom edge. Release partway down and check that scrolling stops. Press `Ctrl+c`. The caret should return to the start of the selection, scrolling it into view if needed. Check the copied text for unexpected line breaks.

### Reading the specimens

These are starting values for review, in logical pixels. The scale reads from `TextRole::metrics()` so the labels track the rendered values. The example builds on `TypeStyle` and `SableElement::reading_column`. The column occupies up to 680 logical pixels including its padding.

| Role | Size / line height | Review question |
| --- | --- | --- |
| Title | 26 / 34 | Is the subject clear without crowding the first paragraph? |
| Heading | 18 / 26 | Can you find the next section while scanning? |
| Body | 15 / 23 | Can you follow consecutive lines at wide and narrow widths? |
| Label | 13 / 19 | Can a short identifier be distinguished from surrounding prose? |
| Caption | 12 / 18 | Is the delay legible on the raised surface in both themes? |
| Code | 14 / 21 | Does the Rust sample preserve indentation and give digits, spaces and braces equal width? |

The Nix shell supplies Lato for this example. The two boards request proportional (`pnum`) and tabular (`tnum`) figures. A system face can substitute a nearby weight or omit a feature. To see the system fallback in the same build, run `nix develop -c env SABLE_EXAMPLE_LATO= cargo run -p sable-demo --example typography -- --inline`. See [fonts](themes.md#fonts) for family selection and the limits of the diagnostics.

### Reproducing the checks

Run `nix develop -c cargo test -p sable-demo --example typography` for the keyboard, layout and clipboard tests. Run `./scripts/check-ax-gates` for both themes, the desktop and constrained windows, and a separate 1× to 2× display-scale check. The [selection sequence](../scripts/typography-text-scenario.json) uses `wtype` and `wl-paste` inside private Sway to check what another application can paste. The isolated compositor supplies a native input event for Wayland clipboard ownership. For a single capture sequence use the following commands.

```sh
nix develop -c cargo build -p sable-demo --example typography
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --bin ./target/debug/examples/typography --app-id sable-typography \
  --scenario ./scripts/typography-scenario.json --resolution 400x520 \
  --out ./screenshots/typography-400x520-dark
```

Inspect the PNGs along with `report.json`. A correct offset cannot establish that letters join correctly, a weight changes or a link has enough contrast. The [review](typography-review.md) records the original failures, checks and remaining human judgments.

## Colors

**Find the failed update while keeping another train open.** Run `nix develop -c ./scripts/sable-example colors` in Sway or `nix develop -c cargo run -p sable-demo --example colors`. The [example](../crates/sable-demo/examples/colors.rs) starts on Updates. Use `--roles` and `--contrast` for the other views. Switch themes in place with `,t`.

1. Start with IR 16 open and IC 109 focused. Press `k x j` to mark RE 37 and return to IC 109. Find the failure without moving. A check identifies RE 37, the ring shows where Enter will act and **Open** ties IR 16 to the detail below.
2. Press `j Enter x`. IC 108 is now failed, focused, open and selected. **A · Status** keeps the strongest color in the status badge. Compare with **B · Selection** and **C · Failure** using `,p`. Press `,s` to compare dots and badges. Look for the same four cues without relying on hue.
3. Use `v k` to extend a range. A plus marks a proposed addition and a check marks a row already selected. Esc cancels just the range. `gv` brings it back. Press Enter to mark every row, then `yy` to copy them. `gv Enter` unmarks the same rows after showing a minus on each, and `u` restores them. The open item stays put.
4. Try `:filter 109`. If the current row disappears, focus moves to the first match. Compare the number of marks here with the hidden count. On a focused row, `yy` copies matching marks, falling back to that row when all marks are hidden. `X` clears all marks and `u` restores them. When a filter matches nothing, Esc undoes the filter, keeps them and returns to the row you left. **Clear filter** restores the list with its marks intact.
5. Try `:filter zzz` and recover with **Clear filter** or `:filter clear`. At 400×520 the table hides Time and Destination. Both values stay available in the open detail. Use `w` to focus a cell. Now `yy` copies just that cell and Esc returns to the row. Focus a cell again and resize the window. If its column disappears, focus returns to the row.

**Roles** lists the 29 tokens from the active theme and copies their original hex values. **Contrast** measures ink over the chosen background. Add the focus tint with `,f`. At the bottom compare a translucent danger tint with the actual badge. The former can be hard to read on a marked row. The badge uses a fixed backing so its contrast is independent of row state. The 4.5 threshold checks ordinary text. Also inspect the shapes, weights and surrounding controls.

Run `nix develop -c cargo test -p sable-demo --example colors`. The [driver scenario](../scripts/colors-scenario.json) exercises the combined states, filter recovery and controls at both ends of the scrolling views.

## Surfaces

**A surface is a background shared by related content.** Run `nix develop -c ./scripts/sable-example surfaces` or `nix develop -c cargo run -p sable-demo --example surfaces`. [Anatomy](../crates/sable-demo/examples/surfaces/anatomy.rs) labels the layers of a working announcement editor. Use `Space t t` to switch themes.

| Role | Where it appears | What it groups |
| --- | --- | --- |
| `Pane` · `bg` | Main pane | The work area shared by the other layers |
| `Sunken` · `bg_sunken` | Station context | Supporting information adjacent to the task |
| `Card` · `surface` | Announcement | A field and its result |
| `Deep` · `bg_deep` | Text field | Editable content inside the card |
| `Raised` · `surface_raised` | Preview | A distinct result within the same task |

Press `,f` to remove the context, card and preview fills. The field keeps its own background. The text and controls should stay in place. This tests which relationships still come through from spacing alone. Press `k A` from **Open dialog** to append to the announcement. Watch the preview change during Insert. Press Enter to commit the field. Clicking another control also commits it.

Use **Open dialog** to see a floating layer. Check its edge, shadow and the scrim over the rest of the window. Only the dialog should receive input. Esc restores the opening control. Use F8 to pin a note on dialog content, dismiss the dialog and open it again. Its pins belong to that dialog.

[Grouping](../crates/sable-demo/examples/surfaces.rs) holds the data and spacing constant. Press `,p` to cycle Plain, Tiles and Inset. Tiles gives two sources equal weight. Inset gives them different visual prominence. The backgrounds carry no selection or focus state. Inspect the names and values with `,i`. Launch directly with `--plain`, `--tiles`, `--inset` or `--layers`.

**Review change** or `,r` opens the update. Hold Enter once and check that the dialog waits. Tab or Shift-Tab reaches Cancel. Cancelling preserves the reading position. Sending updates both displays and reveals the result at the top. **Start over** restores the failed update. No network request is made.

Run `nix develop -c cargo test -p sable-demo --example surfaces` for the layout, editing, pointer and focus tests. The [driver scenario](../scripts/surfaces-scenario.json) includes a real held key and a long announcement.

## Document

**Find why the board still says platform 4 and copy an update that passes the platform check.** Run `nix develop -c ./scripts/sable-example document` on Sway or `nix develop -c cargo run -p sable-demo --example document` in a standalone window. The [report](../crates/sable-demo/examples/document.rs) combines the reading column, status badges and tonal groups in one task.

1. Compare the word **Failed** with the platform number in the first paragraph. Press `j` to reach **Copy original**. Enter copies the entire [input](../crates/sable-demo/examples/document/update.json).
2. Follow the gutter mark to line 4. The board needs a number. The JSON supplies the string `"8"`. Press `j Enter` to show the actual decoder output, including line and column. Press Enter again to collapse it.
3. Press `j` to reach **Copy corrected JSON**. The patch shows exactly which quotes changed. Enter or `,y` copies the complete corrected file, including the final newline. **Platform 8 valid** reports a successful local decode of that field. The example does not validate other fields or send an update.
4. Narrow the window. The announcement wraps to the same text margin with a blank gutter. Toggle `,w` to keep each source line on one row. Press `j` until the ring is on the bar under the source. `l` scrolls, `$` shows the end and `0` the start. The thumb and a horizontal wheel work too. A vertical wheel still moves the report. Turn wrapping back on.
5. Use `,s` to compare syntax on and off and `Space t t` to switch themes. The quotes, line number, explanation and patch signs should tell the same story without the color. Use `Ctrl+t` and `f` to pick the JSON block. Press `y` to copy it, then `j j j V y` to copy the fourth line. Soft breaks, the gutter and highlighting stay out of the clipboard.

The startup flags `--pan`, `--plain` and `--output` can be combined. `SourceOptions` defaults to wrapping, with plain text and no gutter. The report opts into JSON highlighting and logical line numbers for the input, and diff highlighting for the patch. Highlighting is lexical. The error and the corrected value come from `serde_json`.

Run `nix develop -c cargo test -p sable-demo --example document` for the keyboard, pointer, reflow and clipboard tests. The [native scenario](../scripts/document-scenario.json) also [compares the actual clipboard bytes](../scripts/check-document-copy) in private Sway. See the [review record](core-example-review.md) for the checks across Colors, Surfaces and Document.

## Further questions

Check focus within each task before adding a separate navigation example. A file browser could test trees, tabs and split resizing. A task monitor could test progress, interruption and notifications. Start with a mistake a person should be able to recover from.

## Adding an example

Use the [Sable examples project skill](../skills/sable-examples/SKILL.md) for the full cycle from the first mockup through adversarial review and a retrospective on the authoring experience.

1. Pick a user task and a failure to demonstrate. Use deterministic, public sample content. Follow the [review method](review.md) to show a mockup and isolate the design choice.
2. Add a small `ModalApp` in `crates/sable-demo/examples/<name>.rs` with app ID `sable-<name>`. Use only the Sable public API. Give important static regions stable names for review.
3. Write down the expected interaction, including a mistake and recovery. Drive real input and assert both shell and application state. Include `verify_app_laws`.
4. Write the [driver scenario](../skills/sable/references/driver.md) in `scripts/<name>-scenario.json` and register its question and three named steps in the [gallery builder](../scripts/example-gallery). Add extra replays and launch flags in [check-examples](../scripts/check-examples). Run `nix develop -c ./scripts/check-driver` to check every scenario has a replay.
5. Run `nix develop -c ./scripts/check-examples <name>`. Inspect light and dark renders at desktop and constrained widths. Keep generated captures under `screenshots/`. Record the accepted decision and remaining gaps here.
