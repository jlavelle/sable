# Sable examples

Each [Cargo example](../crates/sable-demo/examples/) runs independently. Start with [Screen composition](#screen-composition) to edit and publish a passenger notice. Try [Batch actions](#batch-actions) for a decision involving several records, or [Live reading](#live-reading) to work while messages arrive. The [design guide](design.md) explains how to judge the results.

| Question | Example |
| --- | --- |
| Can I read, select and copy this? | [Typography](#typography) |
| Which item is focused, open, marked or failing? | [Colors](#colors) |
| What belongs together? | [Surfaces](#surfaces) |
| Can I inspect a rejected update and copy the correction? | [Document](#document) |
| Will the route and reminder still fit after a resize? | [Layout](#layout) |
| Did a retry change the active reminder? | [Actions](#actions) |
| Can I correct the time and keep my message? | [Text input](#text-input) |
| Where will the reminder arrive? | [Choices](#choices) |
| Which reminder changed while I edited the other trip? | [Settings](#settings) |
| Whose reply am I editing after a refresh or a search? | [List and detail](#list-and-detail) |
| What stays visible while I edit and review a notice? | [Screen composition](#screen-composition) |
| Can I still find Print after a resize? | [Adaptive commands](#adaptive-commands) |
| Which Basel train can I catch after 07:20? | [Scannable rows](#scannable-rows) |
| Can I comment on a few lines of a long text? | [Long document](#long-document) |
| Which marks will this action affect? | [Batch actions](#batch-actions) |
| Will I lose my place or my reply when the log changes? | [Live reading](#live-reading) |
| How recent is this platform number? | [Data states](#data-states) |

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

## Layout

[Layout](../crates/sable-demo/examples/layout.rs) follows IC 108 from Zürich to Basel. Find the lift to platform 8. The step-free route takes eight minutes. Press Enter to switch to the stairs and check the four-minute estimate.

1. Press `,s` to stack the times, then again to align them. Start with `--stacked` to open the other arrangement. This tab lays out a whole screen. The Layout view in Typography compares text metrics.
2. Resize from 1440×900 to 400×520 and 600×450 with **Step-free route** focused. The stations should stay together, with the route and its estimate in view. Only the middle section scrolls. `,r` switches routes and `Space t t` switches themes.
3. Press `j Enter` to review a reminder. Cancel with Esc. Press `Enter Enter` to set it for 07:08. The footer should offer **Remove reminder** and the route should stay put.

See the [layout tests](../crates/sable-demo/examples/layout/tests.rs) and [native sequence](../scripts/layout-scenario.json).

## Actions

[Actions](../crates/sable-demo/examples/actions.rs) opens after a failed attempt to move the reminder from 07:13 to 07:08. The five-minute reminder is still active.

1. Hold Enter on **Try again**. A single request starts. The only available form action while waiting is **Cancel save**. Cancelling keeps the draft. **Discard change** removes it.
2. Try again. Let the four-second reply arrive, or press `,e` for success or `,f` for failure while saving. `,s` starts a save like the button. Launch with `--manual` to wait indefinitely for one of these keys or cancellation.
3. After success, press `u` to restore 07:13 or choose **Done** to keep 07:08. **Start over** restores the failed attempt. Old replies must have no effect on a new attempt.

See the [race and pointer tests](../crates/sable-demo/examples/actions/tests.rs) and [native sequence](../scripts/actions-scenario.json).

## Text input

[Text input](../crates/sable-demo/examples/text-input.rs) starts with a saved reminder at 07:13 and an invalid draft of 90 minutes. The editor accepts 1 through 60 whole minutes.

1. Press Enter, `Ctrl+u` and type `10`. The preview should show 07:08. Press Enter to leave the field. A failed Review opens Vim Normal at the error. Start with `0` there. A click on the idle field starts Insert. If the badge reads `VIM·PENDING`, cancel the unfinished command with Esc first.
2. Press `j A` to append to the message. Enter starts a new line. `Ctrl+v` pastes in Insert. Press Esc twice to finish or click **Review reminder** directly. Try an invalid minute value first. The draft should survive and focus should return to the minutes.
3. With valid input, open Review. **Cancel** in the confirmation keeps the draft. **Cancel** on the form discards the draft. Reopen it to check the saved time and message. Try again and confirm to change the saved value.

For direct entry, click just after 90, press Backspace twice and type `10`. Tab starts typing in the message. Shift+Tab returns to the minutes at the insertion point. `f` and a field’s tag also start Insert. `j` and `k` leave navigation active.

See the [form traversal replay](../scripts/text-input-tab-scenario.json), [text input tests](../crates/sable-demo/examples/text-input/tests.rs), [native sequence](../scripts/text-input-scenario.json) and [clipboard replay](../scripts/text-input-paste-scenario.json).

## Choices

[Choices](../crates/sable-demo/examples/choices.rs) starts with a desktop reminder at 07:08 and an independent alert for platform changes.

1. Press `l`. The ring moves to Phone. The dot and preview stay on Desktop. Enter chooses Phone. Now the preview names a phone and a device picker appears.
2. Press `j Enter` to turn off platform alerts. Press `j Enter` again to choose a device. Type `zz` and press Enter. Nothing should be chosen. Use **Clear** or `Ctrl+u`, type `wo` and press Enter to choose Work phone. Reopen with Enter, move with the arrow keys and dismiss with Esc.
3. Save, reopen and select Both. Toggle alerts, then cancel the form. The saved phone and alert preference should survive. Repeat with the pointer.

See the [choice and picker tests](../crates/sable-demo/examples/choices/tests.rs) and [native sequence](../scripts/choices-scenario.json).

## Settings

[Settings](../crates/sable-demo/examples/settings.rs) puts both legs of a round trip in one window. The dot marks the open trip. The ring follows focus. Each trip shows its saved reminder and any pending or failed save. The preview below the form reflects edits immediately. A selected phone can still be a draft.

For the walkthrough run `nix develop -c cargo run -p sable-demo --example settings -- --manual`. This leaves time to inspect each change. The live tab normally completes a save after six seconds. In either mode `,e` and `,f` simulate success and failure. They act on the open trip if it is saving, otherwise on the only pending trip. Press `,` to see the target. Use these commands after leaving the editor.

1. Basel departs at 07:18. Press Enter, `Ctrl+u`, type `10` and press Enter. Compare the old time of 07:13 with the preview of 07:08. Start saving with `,s`.
2. Open Zürich with a click, or `f` and its label. Press `}` for the minutes, then Enter, `0r2` and Esc to change 15 minutes to 25. The new time is 17:17. Press `,f`. Basel should say Failed and stay at 07:13. Zürich keeps its draft and focus.
3. Open Basel, retry with `,s` and return to Zürich. Click Work phone, type `tra` and press Enter. Press `,e`. Basel now shows 07:08. Zürich still has Work phone saved and Travel phone in the preview.
4. Try **Discard** and Esc. Start a save, then choose **Cancel save**. Both paths keep your edits. Save Zürich with `,s` and `,e`. Open Basel and press `u` to restore its previous reminder. Check that Zürich kept its new time and phone.

To use the keyboard in step 3, start from Zürich’s minutes. In one column press `j j j`. In two columns press `l j`. Enter opens the phone picker. After choosing, `j` reaches platform alerts. Press `x` to toggle them. The next `j` reaches Save and `l` reaches Discard. Movement follows the layout. In two columns `k` from Save can land on Message, which extends below Alerts.

Clear the minutes. An error replaces the time in the preview. The delivery details and both buttons stay in place. The primary action reads **Fix minutes**, and `,s` moves there too. Use a whole number from 1 to 60. To test text alone, change the message and click Save while still in Insert. A change to the alert switch, time or phone is unnecessary.

To review a particular reminder, open it, focus a field and press F8 then Enter in the tab. The [feedback note](feedback.md#leave-a-note) stays with that trip even when the other one finishes saving.

The [model](../crates/sable-demo/examples/settings/model.rs) keeps each draft, pending attempt and undo history separate. The [view](../crates/sable-demo/examples/settings/view.rs) uses the same [minute validation](../crates/sable-demo/examples/support/minutes.rs) and [phone choices](../crates/sable-demo/examples/support/delivery.rs) as the smaller examples. See the [review and replays](settings-review.md) and [authoring guide](../skills/sable/references/settings.md).

## List and detail

The [lost property inbox](../crates/sable-demo/examples/list-detail.rs) opens with two reports called **Black backpack**. Enter will open Eli’s #185. The draft on screen belongs to Maya’s #184.

With both columns visible, use `h/l` between aligned controls or `f` and a row’s label to open it. Below 640 logical pixels, **Reports** brings back the hidden list. The button below the list returns to the open report. At any width, `,b` focuses the open report’s row or Filter if that row is hidden.

1. Press `,i` to receive House keys. Use `,l` to add the report and keep your place. Enter still opens Eli. Try **Show 1 new** or `,g` to focus the arrival instead. Enter opens it.
2. In a reply, press `i`, type and press Esc twice. Press `,b` and choose Maya’s backpack. Each draft stays with its owner. `,d` returns to the open report.
3. **Filter** narrows the rows as you type. Try `eli` while Maya is open. Use **Clear** or `Space s c` to clear all filters. In Normal mode `,a` opens **Advanced**. Combine **Bags**, **IC 108** and **Has draft**. Check the count, then apply. Reopen, reset and cancel. The applied choices survive.
4. With Maya open, `,r` reviews the recipient and reply. Esc cancels. Use **Events** or `,t` to schedule a closure and open the review again. After six seconds the review closes. Find the draft in **Closed** and copy it. All replies and changes are local to this run.

### How the filters combine

[Search](../crates/sable-demo/examples/list-detail/search.rs) looks for every word in the report number, time, name, title, train and description. Words may occur in different fields. The private reply is excluded. Multiple selected item types match **any** of them. No type restriction applies when all switches are off. The train, text, time and draft conditions must **all** match. From and To are optional inclusive station times on one day, in `HH:MM`. On a fresh run click **From**, type `08:26`, Tab, type `08:52`, then Tab to **Has draft**. Press Space to include it. Shift+Tab returns to **To** in Insert.

The Active and Closed counts share the applied filters. Advanced previews the current scope. **Reset** affects the proposal. **Apply filters** commits it and **Cancel** discards it. A zero count is valid. An invalid time offers **Fix time** in the same button position.

See the [review and replays](list-detail-review.md), [adaptive layout](../skills/sable/references/list-detail.md) and [live dialog](../skills/sable/references/dialogs.md).

## Screen composition

In the [passenger notice](../crates/sable-demo/examples/screen-composition.rs), IC 108 has moved from platform 4 to 8. The deadline needs correcting. Keep the subject, change, text and decision in view. At 600 logical pixels the revision sits alongside the work. Below that width, open **Details** and return to the editor.

1. From the focused message, press Enter, then `G $ h r 5` and Esc. The last sentence should end with **07:15.** Try resizing during the edit.
2. Save the draft with `,s`. Open Review with `,r`. Read the recipient and the last line, then press Enter on Cancel. Nothing went to the displays.
3. Review again and use `l Enter` to publish once. Look for **On display**. For a recovery, clear the message with `gi`, Esc, `gg dG` and Esc. **Fix message** opens the field in Vim Normal. Press `u` to undo and Esc to leave the field.

## Adaptive commands

Open the [day ticket](../crates/sable-demo/examples/adaptive-commands.rs) with Enter and return with Esc. Shrink the window until **Print** moves into **More**. Widen the window with Print focused. The same command should remain reachable, and More should disappear when every action fits.

Try `Space Space`, type `print` and press Enter. Check one print and zero PDF copies. Add a reminder with `,a`. Inspect a refund with `,r` and choose Cancel. Verify that the ticket and reminder are still active. Nothing is printed, sent or refunded. **Start over** restores a refunded ticket.

## Scannable rows

The [departure board](../crates/sable-demo/examples/scannable-rows.rs) starts on the cancelled 07:24. Use `j j Enter` to check the next Basel service. IR 36 departs at 07:31 from platform 12. Esc returns to that service. A double-click also opens a row.

Press `,u`. Bern becomes Bern Wankdorf and platform 7 becomes 11. Check the alignment against adjacent trains. From IR 36 use `k Enter` for the full name, then Esc. At 540 logical pixels **Train** appears between Destination and Platform. From Bern, use `3 w` for Platform in the compact layout or `4 w` with Train visible. Try `yy` on either side of the resize. `s` sorts a sortable column. Try `:filter 07:21` for a missing departure and **Clear filter** to recover.

## Long document

The [handbook](../crates/sable-demo/examples/long-document.rs) has 480 lines and a row for each. Press `j v j j` to pick lines 2 to 4, then `,c` to comment on them. The field opens under line 4. Type and press `Ctrl+Enter`. The comment stays under the lines and the focus returns to line 4.

Press `w Enter` to follow the link in line 4 to line 43, then `,g` to go back to the comment. Try `G`, `gg`, `/Zürich` and `n`. Only the rows near the view are drawn, so each should feel the same as `j`. Press `v`, move, press `,` and then Esc. The range is still there. Open a field, type, and scroll it out with the wheel. The text is there when you scroll back.

## Batch actions

The [Bags desk](../crates/sable-demo/examples/batch-actions.rs) uses the same reports as [List and detail](#list-and-detail). Assign both black backpacks, leaving the bike keys unassigned.

1. The ring starts on the first checkbox. Press Enter to check it, then `j Enter j j Enter` or the mouse to mark #185, #184 and #182. Click **Bags**, or press `gg { l Enter`, and run `:sort id`. Three reports are marked. Only two match.
2. Use `,r` to review the IDs. Cancel with Esc and check the marks. Reopen and confirm with `l Enter`. #185 reaches Bags. #184 fails once.
3. Choose **Retry #184** and review the one remaining backpack before confirming. Use **Show hidden** to return to the bike keys. `X` clears the mark and `u` brings it back. `u` never marks a report that was assigned.

For a competing update, start fresh, mark the same reports, choose Bags and press `,u ,r`. Leave the review open. After two seconds the feed reverses. After five seconds another desk takes #184. The old decision closes without assigning anything. Review again and check the remaining recipient.

## Live reading

The [shift log](../crates/sable-demo/examples/live-reading.rs) opens at the newest message. Someone needs directions to the lift.

1. Jump to Noah at 06:50 with `,d`. Queue three replies with `,u`. Press `i` to start a reply. Type `Meet at C` and move left once.
2. Wait five seconds or click **Show now** while typing. Jo expands an earlier entry and three messages arrive. Noah’s directions should stay in place. Click **3 new messages**. Type `sector `, including the space. The reply should read **Meet at sector C**.
3. Post and check the last entry. **Reset replies** restores the incoming history and keeps your posts. In Normal, `G` or `,l` returns to live reading. Queue another batch at the end to check automatic following.

Try the jump from above with `gg ,n`. Sable [aligns the entry](../skills/sable/references/live-log.md) to the top when space allows. Try `Ctrl+t` on the passage, click its first word and use `v e e`. Resize across 420 pixels of height while the replies arrive. `y` should copy **The west** and leave the caret at the start.

## Data states

The [platform check](../crates/sable-demo/examples/data-states.rs) separates the last schedule from the latest attempt to update it. Wait two seconds for the 07:10 schedule. The 07:24 Basel train shows platform 6. **Refresh** fails. Check the time and warning before relying on that platform. **Retry** loads the 07:14 schedule with platform 9. **Stop** cancels the pending check.

Try the following cases with **Events**. Type words to search the picker and press Enter to choose. The comma shortcuts work on the main screen.

| Case | Try | What to check |
| --- | --- | --- |
| No matching trains | `gi`, then `Locarno` | **Clear** restores the departures without a request. |
| No departures today | `,e` | The station answered with an empty schedule. Clearing the filter cannot add trains. |
| Offline start | `,o` | No schedule is available. Retry gets a schedule and keeps the destination. |
| Late reply | `,m`, wait for platform 6, then `,l` | The newer reply changes 6 to 9. Two seconds later the old reply leaves 9 in place. Keep typing during both. |

Use `--arg=--manual` for the [step-by-step tour](../scripts/data-states-scenario.json) with the native driver. The [timed replay](../scripts/data-states-worker-scenario.json) runs with the default workers.

## Further questions

Check focus within each task before adding a separate navigation example. A file browser could test trees, tabs and split resizing. A task monitor could test progress, interruption and notifications. Start with a mistake a person should be able to recover from.

## Adding an example

Use the [Sable examples project skill](../skills/sable-examples/SKILL.md) for the full cycle from the first mockup through adversarial review and a retrospective on the authoring experience.

1. Pick a user task and a failure to demonstrate. Use deterministic, public sample content. Follow the [review method](review.md) to show a mockup and isolate the design choice.
2. Add a small `ModalApp` in `crates/sable-demo/examples/<name>.rs` with app ID `sable-<name>`. Use only the Sable public API. Give important static regions stable names for review.
3. Write down the expected interaction, including a mistake and recovery. Drive real input and assert both shell and application state. Include `verify_app_laws`.
4. Write the [driver scenario](../skills/sable/references/driver.md) in `scripts/<name>-scenario.json` and register its question and three named steps in the [gallery builder](../scripts/example-gallery). Add extra replays and launch flags in [check-examples](../scripts/check-examples). Run `nix develop -c ./scripts/check-driver` to check every scenario has a replay.
5. Run `nix develop -c ./scripts/check-examples <name>`. Inspect light and dark renders at desktop and constrained widths. Keep generated captures under `screenshots/`. Record the accepted decision and remaining gaps here.
