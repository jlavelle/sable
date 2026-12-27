# Reviewing six Sable workflows

Open a [fresh example](examples.md) for each replay. All actions use local sample data. Try the visible route first. Before pressing Enter, name the target and what you expect to change. After acting, check the result and predict the **next** Enter.

## Reproduce a failure

The [gallery](examples.md#visual-tour) covers the main paths. For a shorter test, open More and start searching for Print. The following replay widens the window during the search.

```sh
nix develop -c cargo build -p sable-demo --example adaptive-commands
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example adaptive-commands --resolution 320x360 \
  --scenario scripts/adaptive-commands-search-scenario.json \
  --report-targets --report-app prints --report-app copies \
  --out screenshots/print-search
```

Compare the screenshots with `report.json`. More should disappear when Print fits. Enter accepts the search. The print count must still be zero. A fresh activation prints once and leaves the PDF count at zero. Repeat with `--light` in a different directory.

## What the first attempts missed

### Composition and commands

- **Read to the end before publishing.** At 320×360 a long proof could put the decision outside the window. Keep the decisions in place and [scroll just the proof](../scripts/screen-composition-proof-scenario.json). Press End, focus Publish and widen the window, then narrow it again. Check the last word, Cancel and Publish together. Reopen at the beginning.
- **Change just one digit.** Replace the 6 in `07:16.` and preserve the period. Comparing length and publication count allowed a damaged first word to pass. The [notice tour](../scripts/screen-composition-scenario.json) checks the full value. Change the replacement to 4 in a copy of the tour. The check should fail even though both texts have 95 characters. Use `$` for end of line in the driver.
- **Try the same pointer location twice.** A longer reminder label moved its neighbor. [Reserve both labels](../skills/sable/references/commands.md). Check a point just inside the old edge of the neighboring button. An ID-based click follows a moving button.
- **Follow the command while the menu changes.** Narrow to hide a focused command, widen just enough to expose it, then press Esc during a search. Reorder items while the menu is open. [Menu tests](../crates/sable/tests/command_bar.rs) cover restoring focus, a disappearing trigger and a press that spans a change of target.
- **Search again while the action is unavailable.** In [Live reading](../crates/sable-demo/examples/live-reading/tests.rs), press `Space Space`, type `queue` and press Enter. Repeat before the replies arrive. The picker once matched part of `win-equalize` and the rest of its label, so Enter reset the splits. It should stay open with no matches. Press `Ctrl+u` and search for `show`. Verify that Enter delivers the three replies. In an app with multiple panes, check that a closed split can still be reopened from the palette.
- **Search for a command inside More.** At 320×360 type `/print`. Search once said “No match” and left the ring on Save PDF, which had matched the first letter. It should name Print in More and return the ring to where the search began. Enter prints nothing.
- **Compare a query at two widths.** A command called Weigh all moves into More when narrow. `/all` then chose Apollo, whose letters contain “a”, “l” and “l”. It should name the command. Also remove the last exact match from a worker and compare the highlighted rows with where `n` goes.

### Scannable rows and batch actions

- **Bring the instructions with the rows.** At 1918×1155 the last departure and its footer were 734 pixels apart. Limit the table height for a six-row schedule. Check all six fit and the gap stays under a row height. Filter to one match, then clear. Keeping the same capacity prevents the footer from jumping during an update.
- **Interrupt a decision.** Start a selection with `Ctrl+t v l`. Open a confirmation from an update with Cancel as the first action. Check focus before the first paint and after. Previously, an early Enter could confirm. Hold a click on Accept through a replacement. Check no request went out. Then stack two confirmations and click again. Both layers once ignored fresh clicks on a shared button ID. [Shell tests](../crates/sable/tests/modal_shell_laws.rs) check the recipient and the restored focus.
- **Finish an expired tag.** In Batch actions at 320×360, press `x j x , u , r f`. After the reorder, type the first `j` of the Assign tag. Let the claim close the review. Type the final `j`, then Enter. The old letter once moved focus to Eli. Check that [Maya opens and nothing was assigned](../crates/sable-demo/examples/batch-actions/tests.rs).
- **Check the next Enter during a range.** Press `v j` on a row. The key now accepts the range. An instruction to open details would promise a different result. Check the open record before and after Enter, then press Enter again. Try Colors, Scannable rows and Batch actions. Use `ui.row_commands_available` after mounting a table to decide when to show its normal commands.
- **Watch the marker during a reorder.** In Batch actions use `,u` and immediately start a note with F8 then Enter. [Compare the pin](../scripts/batch-actions-pin-scenario.json) with the report ID as the queue changes. The original saved note was correct while the marker stayed behind on a different report. Check that the editor stays put and Tab still moves it.
- **Remove a row between two keys.** Start `dd`, remove the target and finish the command. An earlier build deleted the replacement, sometimes from a different table. [Table tests](../crates/sable/tests/table_updates.rs) check cancellation on loss of a row or matching mark and acceptance after a reorder. After a fresh `dd` check the actual recipient, the mark count and the status. An obsolete instruction to repeat could prompt deletion of the next row. Try `yy` with a known clipboard value as well.
- **Pin a note on the cancellation.** In [review mode](feedback.md#keep-pins-with-their-subject), save a note on the 07:24 details. Open the 07:31. A shared dialog ID once showed the cancellation note here too. Check for zero notes, then reopen the 07:24 and read the original. Repeat while a worker replaces a view with a note in progress.
- **Move between two tables.** Mark two rows and move to the second table. The first count should disappear. Mark a row in the second table, filter it out and press Esc on the filter reset. Check the first two marks still exist. A global clear here once changed the next archive request.
- **Double-click every column.** At 900×630 a double-click on “Luzern” opened the departure, but one on its time, platform or status selected a word. Try each cell of a row that opens on a double-click.
- **Copy the same column twice.** Update Bern, enter the Platform cell and open details. Cross 539 and 540 logical pixels before returning. Train appears or disappears. The [clipboard replay](../scripts/scannable-rows-resize-scenario.json) expects `11` on both sides. Sorting Train should explain that it cannot be sorted. Counting only sortable columns once sorted Platform instead.
- **Try a query with a plausible false match.** Use `:filter bern` after updating the board. A fuzzy match also returned Basel. In Batch, `:filter #189` once found a report by combining digits across fields. A table filter now matches a contiguous phrase. Shell search can still find fuzzy words.
- **Search for a name you can read.** From the 07:24 train type `/Bern` and press Enter twice. Fuzzy letters once opened the 07:18 to Basel, and `/Rosa` turned on the Bags filter. Check the opened record. `n` can then reach Update Bern, which also contains the word.
- **Leave a mistyped filter.** Mark two backpacks and the bike keys, choose Bags and enter `:filter zzz`. Esc once discarded all three marks without a word. It should restore the rows with three marks. Press Esc again and count three marks still.
- **Hide every row from the app.** Mark a row, then let an app filter or a refresh return nothing. Esc once cleared the hidden marks because it only recognized `:filter`. Restore the rows and count the marks.
- **Read the decision aloud.** Replace a name and desk in the confirmation and run the tests. They passed until they compared `h.region_text("confirm:summary")` with the people and the omitted mark. Checking only the report IDs misses what the user agreed to.
- **Press Esc once too often.** Mark three reports, cancel a review and press Esc twice more. It once emptied the batch without a word. Marks take work to rebuild, so only `X` clears them, the status says how many, and `u` brings them back.
- **Lose the row under the ring.** Focus the fourth row and let a worker remove it. Focus once jumped to the first row, where the next `x` marked something far away. It should move to the row that took its place.
- **Remove that row under a dialog.** Focus the fourth row, open the palette, let a worker remove the row and press Esc. Focus once went to the first row because the shell looked for the lost row in a list that no longer held it.
- **Click a toolbar button.** Focus the tenth pull request in the [demo app](../crates/sable-demo/src/lib.rs) and click Archive. It once archived the first, because the button had taken focus and the app fell back to the top of the list. `ctx.current_row` names the row, and the header shows it before the click. Then type `/bloom` from the button, press Esc and Enter. The first version remembered the search preview and acted on that. Press `Ctrl+t` too. The inspector should keep the same patch.
- **Aim at Undo while marks change.** Buttons labelled “Approve (1)” grew with every mark, and a click where Undo had been archived a pull request. With the mark filtered out, “(1)” acted on an unmarked row. Keep labels still and count what is showing beside them.
- **Hide every mark, then use the button and its key.** Mark two pull requests in the demo app, enter `:filter jwks`, press `dd` and click Archive. The key refused while the button archived the unmarked row under the ring. A command and its button need one rule. Refuse when every mark is hidden, and say where the marks are.
- **Move a row twice.** Rows keyed by position left focus behind, so the second `Alt+j` moved a neighbor and `dd` deleted it. Key a row by what it is.
- **Read the whole screen once.** A reviewer changed 34 names, times and counts in these examples, and 18 changes passed every test. Assertions had covered the fields each bug touched. One comparison of `h.screen_text()` per screen and dialog covers the rest.
- **Search on from a different row.** After `/bern`, click a row without the word and press `n`. It once returned to the first match. It should find the next one below.
- **Change the recipient under the ring.** Focus Send in a confirmation, then let a worker change who receives it. The ring should be on Cancel. Repeat with another dialog on top of the first. Only the top one was corrected at first, so two presses of Enter sent to people nobody had reviewed. Then toggle an option and check it stays. At 320 pixels, `l` should reach a confirm button that has wrapped onto its own line. `l Enter` once cancelled there.
- **Click a switch, then press Enter.** Put focus on Send in a confirmation, click its switch and press Enter to flip it back. The request once went out, because the click left focus on Send. A click must focus whatever it changes.
- **Check the recipients, including omissions.** Mark #185, #184 and #182, filter to Bags, sort by ID and cancel a review. No call should have happened. Confirm, then retry. Expect `[184, 185]` followed by `[184]`. The bike keys remain marked. [Reverse the feed](../scripts/batch-actions-range-scenario.json) during a range and [claim a report](../scripts/batch-actions-worker-scenario.json) during a decision. An obsolete decision cannot take a replacement recipient.
- **Remove the last match under a dialog.** Use `j x , r l Enter` to fail #184, `:filter failed` and Enter, then `, r l Enter`. Enter should now clear the filter. Repeat by clicking Retry. A saved row ID alone let the next `dd` reach another table. [Table tests](../crates/sable/tests/table_updates.rs) keep two tables mounted and record the archive calls. Register [table actions and the reset](../skills/sable/references/batch.md) with their table.

### Live reading and data states

- **Jump from both directions.** At 400×520 compare `,d` with `gg ,d`. When Noah was revealed at the bottom of the log, Jo’s edit above him pushed the passage out of view. Use [`align_region`](../skills/sable/references/live-log.md) to make the target the first visible message. [Scroll and drag](../scripts/live-reading-pointer-scenario.json) and compare the clipboard. A valid selection can be on the wrong message.
- **Keep two positions.** Read Noah’s directions, type `Meet at C` and move left. Compare waiting for the replies with [clicking Show now](../scripts/live-reading-editing-scenario.json). Catch up, type `sector ` and click Post. Both paths should send `Meet at sector C` once. Originally the manual path committed early and the remaining letters went to commands.
- **Follow identity through reflow.** Select the first two words of Noah’s message. Cross 419 and 420 pixels of height while an older message expands. [Copy the selection](../scripts/live-reading-selection-scenario.json) and check `The west`. Then click Reply once and type `Meet at sector C`. Previously, the click just left text mode and only `t sector C` reached the draft. [Log tests](../crates/sable/tests/live_log.rs) also prepend identical text, track a partially visible first line and keep a second log following.
- **Click an action with text selected.** Select part of a message and click Queue. The first click only leaves text mode. Without an explanation, a reviewer typed a reply while waiting for messages that were never requested. The status should name the button to click again. Select the Reply label too and wait for the replies. The selection should survive.
- **Click the action again.** The request to click again must disappear once it has been answered, even when the button only filters a table. At 320 pixels the button name must fit. The empty register readout once took its place.
- **Select one of two identical paragraphs.** Add a third above them and extend the selection. It once moved to the wrong copy and included different text. It should follow its neighbors or end.
- **Search a long message.** Put a word below the visible part of the reply box and search for it. The match count was right, but the box stayed at the top. It should scroll to the word, and Esc should scroll back.
- **Select everything in a live log.** Press `Ctrl+t` and `Ctrl+a` while the log follows new entries. Selecting pauses the log, which changes its “Live” label, and the selection once ended with “Text changed”. Copy the page and compare it with the screen.
- **Interrupt a gesture.** Hold Stop while a new check replaces the old one. Release over the same label. The new request must survive. Try finishing an old hint, choosing an expired command from the palette and starting a fresh Retry. The action must check the request it was offered. The new result must replace the old receipt. In the [worker replay](../scripts/data-states-worker-scenario.json) compare platform, check time, ignored request and the destination typed during delivery.

### Forms across screens

Hold `x` in Insert while a worker opens another field in Vim Normal. Inject `h.repeat_key("x")` after the reply and inspect the second value after commit. A repeated letter once deleted the first character of the new field. A fresh `x` should still delete it. Also close a dialog while holding `j` and check that focus stays on its opener.

Click an empty field and type `Basel`. Repeat with `f` and its tag. Both must keep the B. With spatial movement, the next `j` must still move focus. Enter starts block editing. On the right half of a digit an insertion caret belongs after the digit and a block belongs on it.

In Reply, [type `Bal` and move left](../scripts/live-reading-caret-scenario.json). In both themes the last letter should still be legible. An opaque insertion caret could hide it even when Post sent all three characters exactly once.

At 320×360, [enter the partially visible message](../scripts/settings-entry-scenario.json). Inspect the caret before typing. When both focus and Insert scrolled the editor into view, the first line scrolled out again. Checking only the focused ID or waiting for a keystroke hid the error. In Text input, correct 90 to 10 and check the entire preview and both buttons at their original positions.

Try to submit while validation reopens an invalid field. Count both commits and sends. The expected result is one commit and zero sends. Repeat with a double-click and by clicking the next field. Validate during the field commit, then separately in the button action. A second press once ended the correction before the first keystroke. After a double-click on **Review reminder** in Text input, `0 r 1 Esc` should still produce 07:08.

Let the first field fill in the second during commit. Compare clicking, tabbing and calling `ctx.enter_vim_field` from that same update. Check the second value after leaving it. Focus and mode were correct even when a stale editor wrote the old draft back. Repeat with the second field removed, a correction to the first field and a worker closing a dialog during composition.

Give Author and Reviewer a field called `name` on different layers. Close Reviewer from a worker while its draft is invalid. A redirect from the final commit once put Author into Vim Normal. The next `x` deleted a letter from the author’s name. Check the restored control and both values after that key. Verify a valid draft and a second dialog with the same field ID too.

In [Advanced search](../scripts/list-detail-search-scenario.json), correct the first time and Tab through both bounds. Check the box only after a separate activation. Repeat backwards. [Form tests](../crates/sable/tests/form_entry.rs) remove a field during a commit, redirect to an invalid field, finish a preedit and check exact callback order. The [native replay](../scripts/text-input-tab-scenario.json) also holds Tab and compares the clipboard bytes after completing and cancelling a literal prefix.

Type an invalid value in a dialog and click Close, Cancel or the backdrop. Then try it with Esc. A field that redirects from its own commit once made the form impossible to abandon. Close also ignored the first click of any edit, because leaving Vim changed its label to “Close (Esc)” between press and release. [Form tests](../crates/sable/tests/form_entry.rs) cover both sides of the 380-pixel label change.

Type a sentence in a dialog while a worker closes it. The rest once ran as commands on the page behind, where Enter pressed Send. Check that nothing happens until a pause, and that a click works at once. Repeat with an `F8` note open in front, which should keep every letter. The first guard ate the note instead.

Open a note with its shortcut and type straight away. In the demo app’s Rapid Review, the field opened in Vim Normal, so “keys are” left it and rated three pull requests. Then click Approve while the note is open. Closing its pane once swallowed the click.

Leave a required field empty, press Save, correct the field and click Save once. The error line disappears as the draft is saved, so the button moves up before the release. The click once did nothing. Reserve the error line, and check that one click sends one request.

Put two fields and an equals sign in a row at 1440 pixels. Both were once ten pixels wide, with the right values in every test. The harness now reports a field narrower than 32 pixels.

Visit a field without typing while a worker stores a new value in it. Leaving once wrote the old value back. Then type one letter during the update and check that the typed value wins.

Press inside a dialog, drag past its edge and release. An overshot selection once discarded every staged choice in Advanced search. A click that starts and ends on the backdrop should still close it.

Compare the letterforms in a dialog title with the page behind it. Dialogs, key panels and hints once fell back to the system font because only the page named the bundled one. Unit tests use a stand-in font, so check a native capture.

Replace a value after coming back to it. Type 10, leave the field, click after the 0, press `Ctrl+u` and type 5. The field once held 15, a valid time nobody chose, because Insert had begun one character before the caret. Try `Ctrl+w`, a hint and Tab as well, and leave by Esc twice. The first fix covered only clicks, and `i Ctrl+u 5` still gave 50. [The editor test](../crates/sable/src/vim_input.rs) compares the whole value.

Make two fields reopen each other from their commit callbacks. Esc once alternated between them forever. It should leave a correction that has not been edited. Cancel that form and open the next record with the same field IDs. Its first mistake still needs a correction.

Type enough to scroll the message box at 320×360. A thumb beside the text looked like a second caret. It belongs on the edge of the box, on a track.

Type a sentence while a worker opens a confirmation, and press Right and Enter as part of it. An arrow once released the hold on lost typing, so Right reached Send and Enter pressed it. Try Home, Delete, Tab and `Ctrl+w` too. Each should do nothing until a 700 ms pause.

Save a note of two lines, then use Add note and type. The words once landed in the middle, at the end of the first line. Repeat with the field already open in Vim Normal, where the letters ran as commands and deleted text.

Press `d` on a row, scroll it out of view with the wheel and press `d` again. A deployment variable was once deleted out of sight. The first press after the scroll should bring the row back and delete nothing. Check that focus stays on that row, because the next press acts on it. Do the same with `y` and compare the clipboard.

Correct a field whose error line disappears, then click a copy button, a switch and a table row below it. Only ordinary buttons kept that click once the line had gone.

Filter a list to nothing while its inspector has focus. Tabs that are registered but not drawn still take focus, with no ring anywhere. The harness reports `[GHOST-TARGET]` when a test reaches that state. `verify_app_laws` found it in one run of 55 until its random walk stopped depending on map order.

Open a dialog with a text field in the light theme and leave the field idle. A white field on a white dialog once looked like blank space under its label.

Type one letter into an empty field, press Esc, delete it with `x`, press Esc and then `i`. The app once crashed there. In a field with text, `i z Esc u Esc` and `i` put the next letter after the first character instead of before it. Try `u`, `x` and `dd`, and come back with `i`, Tab and a click.

Scroll a list a little, then choose a filter with the pointer. At 320×360 the first result was once cut off above the view while the footer said nothing was above it. Rows that arrive or leave should keep the row at the top in place. A filter set by name starts at its first result.

Focus a toolbar button and press a key that belongs to a row, such as `o` or `dd`. Silence looks like a broken key. The status should ask for a row. In an app where nothing can be deleted, `dd` should say so instead of sending people to a row.

Mark two rows, press `3` and Esc. Only the number should go. Press Esc again and the marks should stay.

Copy something long while a preview of the clipboard is on screen. A preview without a line limit once pushed the focused button out of the window. The harness reports that as `[FOCUS-OFFSCREEN]`.

Open a dialog whose field shows an error, correct the field and click the empty strip below the last button. Leaving the field removes the error line, the dialog gets shorter and the pointer ends up outside it. That click once closed the dialog and lost the form. A click closes a dialog only when it starts and ends outside.

Move down a list and press each of `Ctrl+h`, `j`, `k` and `l`. With no pane on that side, the current row should stay. Otherwise the opposite key should come back to the same row. Repeat from a text field in a form above a table. The shell once moved sideways when nothing lay above or below, and once came back to a table row that nobody had visited.

In a list of 30 rows, press `g g`, then `9 j`, and count. Try `Ctrl+d`, `1 0 j` and `3 0 k` too. Counted moves in a scrolled list once ended several rows off, and the next `dd` removed the wrong record. Six rows are too few to notice.

Scroll a table with the wheel until the top row is partly hidden, then let a worker insert a row above it. Every visible row should keep its place, wherever focus is. Rows once moved by up to one height, and a double-click opened the wrong record. Let a row above the view grow by two lines as well.

Type in a field and click a button that sends its value, without leaving the field first. Check what arrived, not what the field shows. The first click once sent the value from before the edit.

Put the highlight of a picker on the second item, let a worker insert one above it and press Enter. The same item should be chosen. Then let the worker remove the highlighted item. Enter should choose nothing until you move. Replace a dialog the same way, changing the name in its title or the label of the focused button. Enter should not run the new decision.

Open a dialog that scrolls in a tall window. If most of the window is empty while the text scrolls in a small box, use `fits_content` with a `fitted_scroll_area`, or raise `scroll_height_px`. Give another dialog more controls than fit and walk to the last one with `j` and with Tab. The focus ring should never leave the view.
