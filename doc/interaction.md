# Reviewing a keyboard workflow

Start with a task someone can repeat. In a queue with two identically titled items, find the older one, inspect its details, start a rejection, cancel it, then approve the other item. Can someone tell which item will change before each keystroke?

These are design defaults for application authors. The [shell invariants](ax.md) can detect missing focus, but two perfectly valid row IDs can still point to different items.

## Use one target for browsing and acting

For a read-only preview, moving down one row with `j` should move the ring, preview and action target together. Use a stable key in the row ID. Resolve that key from `ui.focused_id()` for the preview and from `ctx.focused_id()` when handling the local action. Carry it in the button and confirmation messages. Recheck eligibility on dispatch, especially after a live refresh.

If leaving a row would discard work, make opening explicit with `RET`. Distinguish the opened item from the navigation cursor, name it in the detail pane, and block ambiguous actions while browsing another row. Moving focus to a field or footer should preserve the opened item. Sable's spatial movement alone does not dispatch a row's activation message.

A separate next command that changes only an application index leaves the ring behind. Use `j/k` in visible order, with no surprise wrap from last to first. Reserve a second pair such as `n/N` for a different operation, such as jumping between matches, where the keymap permits it.

## Make large lists easy to narrow and reorder

Give each growing list a useful default order, a way to narrow it, and keyboard access to other meaningful orders. For example, start with newest first, offer oldest first, and show `Awaiting · “build” · oldest first · 3 of 42` with a discoverable reset. Label a count of pending items as pending even when viewing all items.

- For a table, provide `ModalItem::search_haystack` and `.sortable(cmp)` on relevant columns. With the table active, try `:filter build`, `:sort age` (using a real column key), `:filter clear` and `:sort none`.
- For a tree or custom list, derive visible rows from the source data. Combine category chips with a text query and order control. Sort siblings within their parent. Preserve intrinsic order where it carries meaning, as in a transcript. Search can find a row without narrowing the list.

Keep the current key if it survives reordering. If it disappears, clear stale actions and detail, then use a visible successor or the preceding row at the end. Show “No matches” with a way to clear filters when the source still has rows. On zero results, no row action may fire.

## Require evidence for a new mode

Try Normal mode first. Bind `,a` to approve and `,r` to open a rejection dialog when those actions apply. Keep navigation, search, hints and pane movement available throughout inspection. A new mode changes the meaning of familiar keys and adds a recovery step.

Before introducing a mode, record the task that still fails or becomes cumbersome, the simpler designs tried, and what improved in a representative run. Include mistakes, interruptions and getting back to work. A borrowed convention or saving a prefix alone is weak evidence. If the benefit is unclear, stay in Normal.

A sustained run of single-key ratings might qualify. Specify how users enter, recognize, suspend and leave the mode, what happens to focus, and what resumes after a dialog or refresh. Returning a Capture spec automatically arms it. If the workflow requires explicit opt-in, return no spec until the user requests it through a Normal action. Keep the spec ID stable during ordinary navigation so a suspended user stays in Normal. `Esc` suspends and `SPC c` resumes an available spec.

## Show keys that work here

Use the shell's local leader menu and Capture legend. Generate any additional hints from the same available actions and successful bindings. Omit a shortcut when its action is unavailable. Keep headers free of unconditional mode-specific instructions.

Capture consumes unbound keys. If it needs row movement, bind both lowercase `j` and `k` and verify focus follows in both directions. If the screen cannot keep the ring aligned, use a single-item view or retain Normal browsing. Uppercase `J/K` and `C-d/u` scroll the declared content clip. The shell checks the mounted clip after layout and shows these keys only when the content overflows vertically. When investigating a missing hint, check the declared ID, the effective `capture.scroll_target` and the clip's `max_offset_px`.

## Test the exit on the button

In a custom dialog, pressing `RET` on a Cancel button dispatches its application message. Wiring it only to a cleanup callback can leave an inert dialog on screen. Have the button request `ctx.close_overlay(id)` and run the dialog's cleanup. Programmatic close is silent. By contrast, dismissing with `Esc` at the dialog level already pops the overlay and sends `on_dismiss`. Share cleanup between these paths and close only once. Prefer a built-in Confirm when no custom fields are needed.

Test both paths independently after leaving field editing. Assert that the overlay disappeared, focus and mode returned, no decision was submitted, and the same item can be reopened. An application flag saying “closed” cannot prove the overlay disappeared. See the [interaction checks](../skills/sable/references/testing.md#interaction-checks).
