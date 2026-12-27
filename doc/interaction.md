# Reviewing a keyboard workflow

Start with a task someone can repeat. In a queue with two identically titled items, find the older one, inspect its details, start a rejection, cancel it, then approve the other item. Can someone tell which item will change before each keystroke?

These are design defaults for application authors. The [shell invariants](ax.md) can detect missing focus, but two perfectly valid row IDs can still point to different items.

## Use one target for browsing and acting

For a read-only preview, moving down one row with `j` should move the ring, preview and action target together. Use a stable key in the row ID. Resolve that key from `ui.focused_id()` for the preview and from `ctx.focused_id()` when handling the local action. Carry it in the button and confirmation messages. Recheck eligibility on dispatch, especially after a live refresh.

If leaving a row would discard work, make opening explicit with `RET`. Distinguish the opened item from the navigation cursor, name it in the detail pane, and block ambiguous actions while browsing another row. Moving focus to a field or footer should preserve the opened item. Sable's spatial movement alone does not dispatch a row's activation message.

A separate next command that changes only an application index leaves the ring behind. Use `j/k` in visible order, with no surprise wrap from last to first. Reserve a second pair such as `n/N` for a different operation, such as jumping between matches, where the keymap permits it.

## Make large lists easy to narrow and reorder

Give each growing list a useful default order, a way to narrow it, and keyboard access to other meaningful orders. For example, start with newest first, offer oldest first, and show `Awaiting · “build” · oldest first · 3 of 42` with a discoverable reset. Label a count of pending items as pending even when viewing all items.

- For a table, provide `ModalItem::search_haystack` and `.sortable(cmp)` on relevant columns. `:sort` takes a stable key or a unique sortable heading. A key wins a collision. In [Batch actions](examples.md#batch-actions) try `:sort name` at 320 pixels, widen and try `:sort reported by`. Both cycle `owner`. `:sort none` restores the source order.
- For a tree or custom list, derive visible rows from the source data. Combine category chips with a text query and order control. Sort siblings within their parent. Preserve intrinsic order where it carries meaning, as in a transcript. Search can find a row without narrowing the list.

In a command line, Enter preserves a literal argument like `:filter c`. Use Tab, Shift+Tab, arrows or Ctrl+n/p to choose a completion explicitly. Enter then runs that choice, even when the line already names a command such as `:theme`. Typing or deleting a character cancels the explicit choice.

`:filter` matches a contiguous phrase ignoring case and repeated whitespace. `/` visits only targets that contain the query, starting from the focused control. If none do, it looks for an abbreviation. Each word it uses must match from its first letter, so `rs` finds “Resize splits” and `res` never finds “Approve selected PRs”. A command inside More is named in the status, without moving focus. It comes before a fuzzy guess, so a query means the same at every width. `n` and `N` continue from the focused control. A match inside a message box scrolls into view, and Esc scrolls back. Keep digits together so `#189` cannot match a report numbered 185 with a 9 in the time. Type `:filter` from a toolbar and press Enter. A surviving focused row keeps focus. Otherwise the first result receives it. Mount [`ui.table_filter_reset`](../skills/sable/references/collections.md) as the way back from zero. Correct the query and try Enter again. An app setting a filter with `ctx.set_table_filter` can leave deliberate toolbar focus intact.

When the app has a search of its own, for example on a server, `n` and `N` can go through its results. `3n` sends one message with the count:

```rust
fn on_next_match(&self, screen: Screen, forward: bool, count: usize) -> Option<Msg> {
    let has_results = screen == Screen::Recipe && !self.results.is_empty();
    has_results.then_some(Msg::NextResult { forward, count })
}
```

A `/` query typed on the same screen comes first, until Clear search or `ctx.clear_search()`. That first Clear search ends only the `/` query, so `n` goes on with the app’s results. The next one clears those too. Call `ctx.clear_search()` when the app starts a search or opens another document, so the latest search wins. A query typed on another screen or in a dialog comes after the app, and repeats when the hook returns `None`. A range and a dialog never ask the page. The bottom bar and `?` name `n` while the app answers.

Keep the current key if it survives reordering. In a following preview, move to a visible successor or the preceding row at the end. If none remains, clear the preview and all row actions. Sable moves table focus the same way when a row leaves without a new `:filter`. A mounted `replacement_focus` takes precedence. In an explicit editor, a filter can hide the row while the user keeps working on its draft. Label the open record and explain how to find it again. Show “No matches” with a way to clear filters.

### Keep the same record across layouts

Show a return button when its destination is hidden. In List and detail, **Reports** appears only when the list is offscreen. With both columns visible, `h/l` move between aligned controls, `f` activates a row and `,b` returns to the open item’s row. Widen the window with **Reports** focused and check where the next key goes.

[Group each column](../skills/sable/references/list-detail.md) with `ui.focus_column`. Vertical motion stays in the column or reaches a shared control. Within a pane, `h/l` cross to a neighboring column only at aligned controls. Use an explicit action to open the reader from any row. When only one fits, choose it with `ui.active_column()` and build only the controls it displays. The last column survives focus on a shared header. Use `ctx.focus_in_column(PaneId::Main, "report", id)` to open a hidden detail. When a shared action disappears, even during a dialog, `ModalApp::replacement_focus(screen, lost_id, column)` can return a mounted control on the last active side before the screen fallback runs.

Review the [inbox](list-detail-review.md) with a live edit, a scrolled list and a worker update. Clicking the last row can commit Filter. If that callback scrolls to the first row, the press and release can land on different reports. Clear and Apply are good places to reset the scroll position. Recheck an unchanged filter too.

## Mark rows without opening them

Give focus, the open record, persistent marks and a proposed range different cues. Open one item, mark another and move the ring to a third. Hover a fourth. Enter should open the focused item. Check the resulting ID and the visible detail together.

The focus ring surrounds exactly what Enter acts on. A table with checkboxes starts on the first one, where Enter flips it and `o` opens the row. `w` and `b` step through the checkbox, the row and its cells, then on into the next row. `0` and `$` go to the first and last. `j` and `k` keep the same part, so they run down a column of checkboxes. On the row or a cell Enter opens the row. `h` and `l` leave the table.

In [Colors](examples.md#colors), extend a range across a checked row. Esc keeps exactly the previous marks. Enter or `x` marks every row of the range and leaves the open record alone. When every row is already marked, it unmarks them. The gutter shows `+` or `−` on the rows that would change before you press it. `o` goes to the range’s other end, `gv` brings back the last range and `vie` takes every row that matches the filter. `]m` and `[m` go to the next and previous marked row and stop at the last. Range movement stops at the table edges and takes a count, as in `v 3 j`. `,` opens the screen’s commands. The command sees the range as marked rows, as if Enter came first, and Esc returns to the range. A click cancels an unfinished range or hint before acting on its target. Check the keys after sorting, including two identical titles. If the filter removes the focused row, focus moves to the first match in the same table. When a filter hides marked rows, the footer separates matching marks from hidden ones. With row focus, `yy` copies matching marks in the current sort order. With only hidden marks it copies the focused row. Esc never clears marks. `X` on a row clears that table’s marks, including hidden ones. Moving to another table retires the count. `Space s c` clears the search and filters and keeps the marks. On a cell `yy` copies the cell and Esc returns to the start of its row with the marks intact. Repeat while shrinking the table. Follow a surviving column by key and fall back to the row when the column disappears.

`u` takes back the newest change first, whether it changed marks, a value or something the app can undo, and `Ctrl+r` redoes it. A new change drops what could be redone. While a dialog is open both reach only changes made in it. The shell cannot see inside the app, so an app that keeps several changes calls `ctx.record_change()` in the update that makes each one. A mark the app removes with `ctx.unmark` or `ctx.clear_selection` never comes back through `u`, so an assigned report is not marked again.

Use `ui.table_action_button` for Review so the shell knows which table to return to if the action disappears. If the focused row disappears, the row that took its place gets focus, even when a dialog covered the table at the time. A click on a toolbar button takes focus from the row. Searching or selecting text leaves that row alone. Act on `ctx.current_row(table)` and show it with `ui.current_row(table)`. Never fall back to the first row. At zero matches, prefer the filter reset. Verify the next action with a second table mounted.

Start `dd`, `cc` or `yy` and let a refresh remove the target, or change the text in it, before the second key. The shell cancels the command. Check the ring and remaining marks before deciding whether to start another command. The next command can affect a different record.

In [Batch actions](examples.md#batch-actions) mark two backpacks and the bike keys. Filter to Bags, confirm the two visible names and verify that the keys stay marked. A range survives a feed reorder only while it covers the same keys. If the proposed membership changes, Sable drops the proposal and keeps earlier marks. For an app handling `on_delete_selected`, `dd` offers matching marks in view order. It does nothing with only hidden marks. Only an entirely unmarked table offers the focused row.

## Change a value without opening it

On a field at rest or an editable cell, `cc` clears the text and starts typing and `p` pastes after the cursor. `dd` empties a field, while on a row it still deletes the row. None of them replaces what you last copied, so `yy` on one field and `dd p` on another moves the copied text over. `Ctrl+a` and `Ctrl+x` step the number at the cursor, or select the next or previous option of a choice and stop at the ends. A count multiplies the step.

`.` makes the last change again on the focused control: a flipped mark or switch, retyped text, an emptied field, a paste, a step or a deletion. It never turns one kind into another, so emptying a field and pressing `.` on a row deletes nothing. The status says why when nothing happens. Text typed with Enter or `i` is not repeated.

Every change goes through the control’s own message, so the app validates it. In [Text input](examples.md#text-input), step the minutes past the limit. In [Advanced search](examples.md#list-and-detail), step 07:59 with the cursor on each number. Sable knows nothing about times, so 07:60 is the field’s error to report.

`u` sends a field its previous value and moves the focus there. If something else changed the field since, `u` leaves the newer value alone and says so. After any button, row or command acts on the app, the same field may show another record, so `u` no longer reaches older edits to fields. Switches flip back with the key that flipped them.

## Scroll through a reading pane

When the content reflows, keep the focused control visible. Opening a disclosure can reveal its control while leaving the new result below the fold. Wrap both in `ui.region` and use `ctx.reveal_region` to show them together after layout. The [Document example](examples.md#document) does this for the decoder output. A resize repeats the reveal until a new key press, click, focus change or change in scroll position. If the summary must remain visible while someone scrolls away, put it beside the scroll area in the same `fill_stack`.

For a jump within a feed use `ctx.align_region(name, ScrollAlign::Top)`. This brings the passage to the top when there is room, even if it was already visible. An explicit `G` or End in a scroll area keeps the last line visible through a resize until the reader moves away.

When a list keeps the focus and the document beside it should open at a match, use `ctx.reveal_row(table, key, align)`. It works on the rows of a table or `list_with`, whether or not they are drawn, and in the update that brings them. The row becomes the current one of its table, so `l` or `}` goes there, and Tab too on a page with a field. After `scroll_to_top` or `scroll_to_end` in the same update, the last of them wins. To also focus the row or a control in it, add `ctx.focus_control`, before or after. After `scroll_to_top` or `scroll_to_end`, `focus_control` also decides. A later scroll or key in the table ends it, and new rows never bring it back. A live list stops following unless the row is its last. If the table has the focus already, the focus moves to the row. That also holds from the palette, a dialog that closes or stays open above it, and a change of screen. While someone types, selects or reads text there, nothing moves.

A key that waits for another one, such as `,`, a count, `d`, `z` or `f`, belongs to what had the focus when it was pressed. The command palette and the `:` line belong to it too. Until they end, no update moves the focus. A call to `focus_control`, `type_in_field`, `scroll_to_end`, `reveal_row` or `align_region` in that time takes effect after the command, unless the user has moved elsewhere by then, and a following list goes on to its new rows. If the row or control goes away, a filter hides it, or a dialog or another screen covers it, the next key does nothing and the status line says that the target changed. An open range and a search drop such a call instead, apart from `type_in_field`. Once a dialog or screen has been up for 0.7 seconds without a key, the next key belongs to it.

If the palette or the `:` line opened on a row of a table or list, or on a control inside a row, your own commands run only while that row and control are there. Sable cannot tell which commands use the row, so it holds all of them to it, `leader_keymap` and `ex_commands` included. Its own commands, such as `:filter`, zoom and a change of screen, always run. So do yours when the focus was outside a list.

A wheel gesture can move the focused control out of view. Sable moves focus to a visible control in that area when one is available. If only prose remains in view, the first Enter, `Ctrl+c` or `yy` brings the previous control back into view. Check the focus ring before repeating the action. Scrolling with jump labels open refreshes them and clears any partial hint.

In [Live reading](examples.md#live-reading), leave the tail of a [live log](../skills/sable/references/live-log.md) and read an earlier entry. Add replies and expand an entry above it. Check the words at the top, the unseen count and the text you can copy. Both **Show now** and **3 new messages** leave the reply and insertion point alone. Use `ui.keep_editing_button` for a click that updates surrounding content and `ui.scroll_end_button` to catch up. Use an ordinary button for Post so it receives the latest text.

## Use one set of keys everywhere

Pages, custom dialogs, confirmations and drawers share one dispatcher, so a key learned on a page works in a dialog. The [key guide](../skills/sable/references/keys.md) lists them. Three rules keep them predictable:

- **Moving and scrolling are separate.** Lowercase `h j k l` moves the focus. Uppercase `H J K L` scrolls the nearest area around it that can still move that way. The focus stays put while its control is in view. When the ring is on a scrollbar, lowercase keys scroll along it. A held `j` or `k` stops at the end of the text, and a second press moves on.
- **`{` and `}` follow the layout.** Each press goes to the first item of the previous or next table, card or named region, and stops at the ends. If a form skips a group, wrap that group in `ui.region`.
- **A dialog covers its page.** `Space` in a dialog opens the command menu without the commands that switch screens, move panes or belong to the page. `u` reverts only changes made in that dialog.

A window that an app opens for one thing, such as one document, needs no tab. Return false from `ModalApp::has_tab` and start the app’s keys with `LeaderKeymap::for_app(self)`. The top bar then keeps its text and buttons without a tab, the commands that change the screen are gone, and `Space 1` to `Space 9` are free for the app. In an app with more than one screen, digits always belong to the tabs.

When another process asks a running app to show something, for example over a socket, call `ctx.activate_window()` in the same update. The desktop decides what happens. On Wayland the app asks for an activation token with its own last key press or click. Without a recent one, Sway marks the window as urgent and leaves the focus where it is, and other compositors can show that the window wants attention. With one, Sway follows its `focus_on_window_activation` setting, which is `urgent` unless changed. So say in the window itself what arrived, and keep it there until someone looks. An app cannot pass on a token from the process that asked, because GPUI takes one only when the app starts.

The same goes for size. `Ctrl++`, `Ctrl+-` and `Ctrl+0` zoom every app from 50% to 200%, on a page, in a dialog and while typing. The focused control, the caret and the top line of a scrolled text stay in view. Zoom takes room, so the layout answers as it does to a smaller window.

In [Settings](examples.md#settings) at 640×360, press `}` until it stops. Every group should come into view. In [Advanced search](examples.md#list-and-detail), focus Has draft and try `x`, Enter and `Space t t`. The last one changes the theme and leaves the checkbox alone.

## Copy displayed text

In Normal mode, press `Ctrl+t` to place a caret near the current control. Hold Ctrl and tap `t` without Shift. A held key toggles the mode only once. From the toolbar this reads the main pane. Outside collections, `v` also starts text mode. A focused collection row keeps `v` and `V` for row selection. In a table, use `Ctrl+t` to read a cell, including the current column in cell mode. A caret adds no targets to navigation or search.

| While reading | Result |
| --- | --- |
| `f` and a label | Jump to the first visible character in that block. Backspace corrects a partially typed label. |
| `h j k l` or arrows | Move one grapheme horizontally or one visible line vertically. Vertical movement keeps the preferred column. |
| `w b e` | Use Vim’s next word, previous word and word end motions. Punctuation can form a word. |
| `0 $` or Home and End | Start or end of a visible line in this block. |
| `gg G`, Page Up and Page Down, `Ctrl+u` and `Ctrl+d` | Move to either end of the pane, by a page or by half a page. |
| `v` | Start an inclusive selection at the caret. Move to extend it, or press `v` again to clear it. Shift with arrows also extends. |
| `V` or `Ctrl+a` | Select this visual line or all readable blocks in this pane. |
| `y` or `Ctrl+c` | Copy the selection, or the current block if the selection is empty. A visual yank updates the clipboard and shared register, clears the highlight and places the caret at the start in reading order, even for a backward selection. A block copy leaves the caret in place. |
| Enter | Return to a caret that has scrolled out of view, preserving the selection. |
| `?` | Show or hide the key guide. |
| Esc | Cancel jump labels, help or an unfinished `g` first. Otherwise clear a selection at the moving end. From a bare caret, return to the previous control. |
| `Ctrl+t` | Return directly to the previous control from anywhere in text mode. |

Start at the first letter of “Inline styles” in the [typography example](examples.md#select-a-word-without-leaving-the-keyboard). Type `v e y` to copy “Inline”, then `w v e y` to copy “styles”. After the first copy, the caret returns to the “I”. After the second, it returns to the “s” that begins “styles”. The previous control regains focus when you leave text mode, even if Sable needs to scroll it back into view.

Scrolling with the wheel lets you look elsewhere without moving the caret. If the caret leaves the viewport, an edge mark and the status bar show the way back. Press Enter to return. In a horizontally scrolling source, vertical motions remember the column in the original line as the viewport moves.

Drag over plain text to select it directly. Double-click to select a Vim word (`viw`), triple-click a block or Shift-click to extend an existing selection. Hold a drag near the top or bottom of a scrolling area to reach more text.

In text mode, a click on text positions the caret. Clicking a gap in the reading pane dismisses one step and keeps the caret. Click an editable field to leave text mode and type immediately. The first click on another control or outside the pane just leaves text mode. This keeps a click on Post from sending a draft. The status names the button to click again and clears on the next press. In Normal mode a click on a link follows it.

Each link in `ui.link_paragraph` takes focus itself. The ring follows its words onto a second line and `f` puts a tag at each link. `w` `b` and `h` `l` step between the links of a paragraph. `j` and `k` leave it. In a [list drawn with `ui`](../skills/sable/references/documents.md) the same keys step through every link, button and field of a row, and `j` and `k` go to the next row. The paragraph around them is plain text. When a search match covers part of a link, or begins before it, build the link with `ParagraphSpan::link_spans` and give the matching words `SpanStyle::Mark`. It stays one link. Drag from inside a link to the words beside it and check that the range is selected without following the link.

The read-only cursor uses `vim-engine-rs` for horizontal and word motions, Visual selection, yanking and register state. Sable supplies the displayed line geometry, grapheme boundaries, jump labels and pointer positions. `Ctrl+c` invokes the same Visual yank as `y`. With no selection, both keys perform Sable’s block copy.

Copy uses logical reading order, even when the glyphs run right to left. Adjacent cells in the same row are separated by tabs. Separate blocks use newlines. Source views preserve the original indentation and line endings. A soft wrap returns to the text margin. Only the first row of a source line has a line number. Copy omits the gutter. For a shortened preview, provide an explicit reveal or copy action for the full value. The caret reads the displayed preview. An update elsewhere in the pane, such as a register preview, can preserve the caret. Sable cancels reading if it cannot match the same block at the same position or if the selected bytes change. This prevents a later key from copying replacement content.

## Require evidence for a new mode

Try Normal mode first. Bind `,a` to approve and `,r` to open a rejection dialog when those actions apply. Keep navigation, search, hints and pane movement available throughout inspection. A new mode changes the meaning of familiar keys and adds a recovery step.

Before introducing a mode, record the task that still fails or becomes cumbersome, the simpler designs tried, and what improved in a representative run. Include mistakes, interruptions and getting back to work. A borrowed convention or saving a prefix alone is weak evidence. If the benefit is unclear, stay in Normal.

A sustained run of single-key ratings might qualify. Specify how users enter, recognize, suspend and leave the mode, what happens to focus, and what resumes after a dialog or refresh. Returning a Capture spec automatically arms it. If the workflow requires explicit opt-in, return no spec until the user requests it through a Normal action. Keep the spec ID stable during ordinary navigation so a suspended user stays in Normal. `Esc` suspends and `SPC c` resumes an available spec.

## Show keys that work here

Use the shell's local leader menu and Capture legend. Generate any additional hints from the same available actions and successful bindings. Omit a shortcut when its action is unavailable. Keep headers free of unconditional mode-specific instructions.

A local menu opened by `,` or `Space m` keeps each displayed label with its original message. Derive the button and menu wording from one action. Use `map.bind_shared_for(SharedAction::Save, name, Msg::Save(key))`. Save, Review, Wrap and Narrow then have the same key and name on every screen. A reply can arrive between the two keys. Recheck the subject and request ID before acting. Compare `h.observe().local_commands` while the menu is open and again after reopening.

A bound key needs a fresh press, so holding a rating key rates one item. Scrolling repeats. Capture consumes unbound keys. If it needs row movement, bind both lowercase `j` and `k` and verify focus follows in both directions. If the screen cannot keep the ring aligned, use a single-item view or retain Normal browsing. Uppercase `J/K` and `C-d/u` scroll the declared content clip. The shell checks the mounted clip after layout and shows these keys only when the content overflows vertically. When investigating a missing hint, check the declared ID, the effective `capture.scroll_target` and the clip's `max_offset_px`.

If a command becomes invalid, call `ctx.expire_local_commands(reason)` after changing the model. Sable compares keys and labels with the new map. Old shortcuts disappear from the open guide. A pending key still consumes its second stroke. In a filtered palette the unavailable command keeps its position and shows the reason. Never redirect Enter to the next match. Validate the record and version in the handler even when labels match.

Open the palette again with `Space Space`. Check the first page and repeat the same search. The palette matches a command label and its shortcut or ID separately. On a single screen, search and local actions come first. Movement and resize commands need an open split. A closed pane can still be offered when `view_pane` provides it at the current size. Keep that hook free of side effects. The shell can ask about a closed pane without mounting its controls.

The shell command **Clear search & filters** (`Space s c`) clears the shell’s search and table filters. Marks stay. For screen-owned filters, return the same message as the Clear button from `ModalApp::on_clear_search(screen)`. While a typed `/` hides results that `on_next_match` offers, the command ends only the `/` query and the next use does the rest. Return `None` when there is nothing to clear so the cursor stays put. Apply a structured filter and use the palette to check the actual rows and the open report.

When a reply changes a button during a hint, keep the rest of the old tag from activating a replacement. Try waiting until its last match disappears. Backspace exposes the available tags. In `; r`, each new tag starts a new gesture. Recheck the current job in the handler even for rapid activation.

## Leave an editor with the right draft

A [Vim field](../skills/sable/references/editing.md) has a live buffer. Leaving it delivers the draft through `on_commit`. The application decides when to save. Use `let name = ui.vim_editor(id, draft)` once per render. Build the preview from `name.value()` and mount the same field with `name.single_line(ui, label, on_commit)` or `name.multiline(ui, label, on_commit)`. Keep the saved record separate. A click on Save can deliver both messages in one interaction. Read the updated draft in `update` when handling Save.

Layout changes can move a live field from an inspector into the main form. Use the same ID to keep the buffer and mode. If it leaves the view entirely, Sable finishes composition and sends its draft once to the original field. If the user typed since the last submit and did not close the field, the rest of the sentence is still on its way. Sable drops every key until Esc or a click, and the status line says “The field you were typing in is gone. Press Esc to go on.” A field that goes because of a submit, Esc or a click elsewhere holds nothing back, even when the reply comes later. When a worker opens a dialog over a field, or closes `/`, `:`, the palette or a picker while the user types, Sable drops keys until a 700 ms pause or a click. The callback can run after the new record opens. Send the field owner in the message. Check the previous draft and the new focus. A field yank preserves whitespace. If the value is empty, the clipboard and registers stay unchanged.

In a table, use `w` to reach a cell of an editable column and press `e`. Enter or `i` types at the end instead. With the default bindings, one Enter commits from either mode. Esc in `CELL·INSERT` returns to `CELL·VIM`. Keep the column key stable through reordering. Hiding that column finishes the edit on the original record. Test with a different editable column at the same index and compare **both** values.

Click an idle field, activate it with `f` and its tag, or press Enter or `i` on it to start typing. `Shift+f` and `h j k l` only move focus. In a one-line field, a second Enter keeps the text and leaves. `e` gives a Vim Normal block for a correction. For a command that asks for text, such as Add note, call `ctx.type_in_field(id)` so the next letter goes in after the last one, on the last line of a longer text. It also works when the field is already open in Vim Normal. A click inside an active editor repositions its block or insertion point.

Give each page or dialog with a form one `ui.submit_button`. `Ctrl+Enter` presses it from any field, after committing the text still being typed. If the handler rejects a value, the field reopens as it would after a click. A second submit button on the same page is a frame error. A decision such as Publish or Delete stays a plain button, so `Ctrl+Enter` never answers it. `gi` returns to the last field and its caret.

Mark a field with `required()` and pass its current problem to `error(…)`. `]r` and `[r` visit the empty required fields. `]e` and `[e` visit the fields with errors and show the message in the bottom bar. Both wrap, so `]e` from a button at the end reaches the first field.

Tab and Shift+Tab traverse a form in the order its controls were registered. They stay in the pane or dialog, skip scroll areas and wrap at the ends. A text field opens in Insert. Buttons and choices take focus and wait for an explicit action. Committing one field can redirect to an error or change the next available control. When validation reopens the field with `ctx.enter_vim_field`, the click that triggered validation cannot also submit the form. In [Advanced search](examples.md#list-and-detail), try moving from From to To to Has draft, then back. Check both times and the unchanged checkbox.

A commit can fill, normalize or remove a field and request `ctx.enter_vim_field(id)` in the same update. The request opens the value in the next view or expires if the field disappears. A validation redirect takes precedence over another field or action. Close, `ui.dismiss_button` and the backdrop abandon the form anyway. Esc leaves a reopened field if its text has not changed. A field left as it was found still commits, unless the app stored a newer value during the visit. Then the newer value stays. `i`, Tab and a hint return to the insertion point, even after Esc twice. Requesting the already active editor preserves its buffer and mode. Test the value after leaving the field. In a dialog, Esc out of Insert and Vim Normal, then use `Ctrl+c` on the idle field to check the exact value, including whitespace.

Command completion, resize mode, an unfinished Vim command and inline table editing keep their own Tab handling. To insert a literal tab in Insert, use `Ctrl+q` then Tab. The which-key menu appears after the prefix. Esc there cancels it. Keep this infrequent operation out of standing form hints.

Base instructions on `ui.editing_mode(id)`. With the default bindings, a focused field can be in any of these states.

| Field state | What the next key does |
| --- | --- |
| `None` | Enter, `i`, click and `f` activation start Insert. `e` opens Vim Normal. |
| `Some(Normal)` | `i` inserts, `A` appends. Enter or Esc leaves a one-line field. `ctx.enter_vim_field(id)` starts here. |
| `Some(NormalPending)` | The engine is waiting for more input. Esc cancels an unfinished command. Wait for Vim Normal before suggesting a new motion. |
| `Some(Insert)` | `Ctrl+v` pastes. Enter leaves a one-line field and breaks the line in a multiline one. Esc returns to Vim Normal. |
| `Some(Visual)` | A command acts on the selection. Use Esc to unwind a pending operation and the selection. |

In a test, check `mode_badge == "INSERT"` before typing. `mode_kind == "VimEdit"` also covers Vim Normal, pending commands and Visual. In [Text input](examples.md#text-input) try `e l d`. Following `0 r 1` halfway through the delete changes 90 to 1. Esc first gives the intended ten minutes. Keep a validation error with the field and remove it as soon as the value is valid.

In [Surfaces](examples.md#surfaces) press `k A`, append text and watch the preview. Commit with Enter. Repeat, clicking the group toggle directly from Insert. Check the next key too. It should act on the new control. For multiline edits, scroll up to read without moving the caret. Click a visible line, type, reopen and check the changed character.

## Choose and cancel

In [Choices](examples.md#choices), moving focus to another radio option leaves the dot and draft unchanged. Enter chooses. Keep independent toggles separate. Mount a device picker only when the chosen delivery method needs it.

Open the picker on the current key. Use arrows or Tab and Shift+Tab to browse. Paste a query with `Ctrl+v`. With no matches, Enter keeps the picker open. `Ctrl+u` or **Clear** restores the active item. Esc or **Cancel** returns to the trigger without changing the draft. When `ctx.replace_overlay` updates the list, the highlight follows its item by key. Check the saved value after cancelling the enclosing form too.

## Interrupt an action

In [Actions](examples.md#actions), Save starts one attempt. Cancel stops waiting and retains the draft. Discard drops the draft. Undo restores the previous value after success. Name these operations separately. Guard every entry point by phase. Give each request a fresh ID, even if the payload is unchanged. Accept a reply only for the pending ID.

Hold Enter while the action changes. Double-click a button that gets replaced. Sable checks the target across a multi-click sequence, including when a reply opens a new action under the pointer. Use `h.dispatch_app_msg` to put a late reply between presses. Recheck the request count as well as the displayed time.

A click on a button while a field is open saves the field first, then sends the button’s message from the updated view. `Msg::Send(self.name.clone())` therefore has the last letters. A worker’s reply between press and release leaves the message alone.

`Ctrl+h`, `j`, `k` and `l` move to the pane on that side, including the toolbar above, and do nothing at the edge of the window. Returning to a pane restores its current row. A count such as `1 0 j` applies to the next motion only.

[Settings](examples.md#settings) allows two pending saves. Use a fresh request number for every retry and store it on the owning record. A reply can update an inactive record’s summary without replacing the current field or closing its picker. A dirty draft temporarily hides Undo. Reverting the edit or discarding it restores the last save’s Undo.

Keep a hint label attached to its control across layout changes. Sable reserves vanished controls’ labels until the gesture ends. If every prefix has been used, press Esc and start a fresh session. Hold the final key of a hint into an editor and verify that its first character survives. Click a different editor while a key repeats. A fresh press in the new editor restores normal Vim repeats.

## Test the exit on the button

Open a [live dialog](../skills/sable/references/dialogs.md) with `ctx.open_modal(id, spec, first)`. Put focus on the first useful field. With plain `push_overlay` a custom dialog starts on `custom:close`. A `CustomModalSpec::live` body borrows the current app each frame. Use it for a count that should change during editing or on a worker reply. Replacing a closed overlay with `replace_overlay` opens it again. If a replacement changes the title, message or action of a confirmation, focus on the confirm button returns to Cancel. Toggling an option leaves it.

Use `ui.dismiss_button("cancel", "Cancel")` in the dialog body. Like Esc at the dialog level and the shell’s Close button, it pops the layer and sends `on_dismiss` once. Clear the staged values in that handler. The backdrop dismisses only when the press and release both land on it, so selecting text past the edge is safe. For Apply, validate first, commit the choices and call `ctx.close_overlay(id)`. Programmatic close skips `on_dismiss`. An active editor still delivers its draft, including any composition. A plain `action_button` sends its message and leaves the layer open until the app closes it.

Use `ctx.open_confirmation(id, spec)` for a decision that should start on Cancel, such as assigning several reports. `ctx.push_overlay(id, OverlaySpec::Confirm(spec))` starts on the primary action. When a dialog opens during text selection, it ends text mode and gets its own initial focus. A note in progress stays with its original subject. With a long summary, check the named subject, first line, last line and both buttons. Scroll the summary with `G` and `gg`. Keep the decision controls visible.

Use a distinct `OverlayId` for each decision on the stack. A field ID such as `note` can recur in different dialogs. Each layer keeps its own buffer. A validation redirect from the final commit expires with its dialog. To edit a field underneath, call `ctx.enter_vim_field` after `ctx.close_overlay` in the closing update. Test that Tab commits to the top form and closing it restores the previous one with its draft intact.

Try pressing the primary action, replacing the dialog and releasing in the same spot. Check the same button label across two different requests. Neither should be submitted. Repeat with a partial `f` tag. Finish the old tag after a dialog opens or closes. Check that focus stays put, then try a fresh click on each layer.

A single Enter press held across the opening of a confirmation must leave the decision pending. Try `h.repeat_key("enter")` after opening, then release and press again. If the subject changed during review, [revalidate its key](../skills/sable/references/confirm.md) before submitting. A disappearing item must never redirect an old decision to its successor.

Test Cancel and Esc independently after leaving field editing. Assert that the overlay disappeared, focus and mode returned, no decision was submitted, and the same item can be reopened. An application flag saying “closed” cannot prove the overlay disappeared. See the [interaction checks](../skills/sable/references/testing.md#interaction-checks).
