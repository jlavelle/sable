# Designing Sable applications

Aim for a quiet, information-dense desktop UI. A person opening a screen should be able to name the current object, see what can change it and predict the result of pressing Enter. A person returning to it should be able to resume work from the keyboard without reconstructing their place.

Use the [examples](examples.md) to judge these choices in a running window. The [shell laws](ax.md) check structural correctness. A screen can satisfy every law and still direct an action at the wrong record.

## Make the content easy to scan

- Give the screen one clear subject. Use a title for that subject, headings for groups, body text for reading, labels to identify controls and captions for supporting context. Reserve monospace for material where character identity or alignment matters.
- Earn density through alignment and grouping. Align comparable values and preserve column positions as data changes. Let related text sit closer together than separate sections. Try the existing 2, 4, 8, 12, 16 and 24 logical pixel spacing steps before adding another size.
- Use a bounded line length for prose. Let tables use the available width. Wrap a sentence before shortening it. If truncating a row is necessary, make the full value available from the keyboard. Keep disambiguating information visible when two names share a prefix.
- Wrap embedded source by default. Start continuations at the text margin, leave their number gutter empty and preserve the original indentation on each logical line. Offer horizontal scrolling when column alignment matters. Keep copied bytes independent of the presentation. In the [Document example](examples.md#document), the error remains identifiable with syntax highlighting off.
- Use the [theme's semantic colors](themes.md). Separate panes, rows and fields with tone. Reserve hairlines for focus, floating overlays and a pane split. Avoid putting every paragraph in its own box.
- Check text on its actual background, including a focused control inside a selected row. Pair status color with a word or symbol. Keep essential instructions legible in both themes. A quiet caption can use smaller type without also losing contrast.

## Show what belongs together

Start with spacing and alignment. Add a background when people need to see which label, control and result belong together. Try switching the background off without changing the layout. If that makes the task harder to follow, keep the group. Give comparable items equal weight unless the difference in prominence has a clear purpose. A raised preview can be read-only. Use a separate focus cue for the control that accepts input.

Use the strongest status color in a small, readable badge. Keep a check for marked rows and name the open item in both the list and detail. A temporary range can cross a checked row without erasing its mark. Inspect these combinations in [Colors](examples.md#colors) and compare the background roles in [Surfaces](examples.md#surfaces).

## Decide what can move

Start with the sentence a person needs to finish, the row they need to compare or the decision they need to make. Give that work the most room. In [Screen composition](examples.md#screen-composition), keep the editable notice, its recipient and the next action together. When the route details crowd the notice, put them one action away. Widen again while editing. The same words, caret and draft should still belong to the same train.

Let labels determine which [commands](examples.md#adaptive-commands) fit. Put the most frequent actions first and reserve room for a changing label like Add reminder or Remove reminder. Show **More** only when something would otherwise disappear. Check Print before and after a resize with the menu open and again while searching. Enter should still act on the highlighted command.

In [Scannable rows](examples.md#scannable-rows), cover the header and compare two departures. Can someone still spot a cancellation and scan down the platform numbers? Drop a secondary column before shortening the values that distinguish candidates. Keep the full row available. Verify that copying a platform still yields a platform when the neighboring column disappears.

## Make actions predictable

**Distinguish browsing, selection and activation.** A focus cue identifies where the next key goes. Use a ring on a button or field. A persistent mark identifies a choice or selection. Hover is transient. Moving over an option should leave its value alone until the user commits. Use the same action and eligibility checks for the pointer and keyboard.

**Let the first typed character count.** Clicking an idle field or activating it by tag means the person can type. Spatial navigation can pass through the same field. Register [form controls](interaction.md#leave-an-editor-with-the-right-draft) in the order someone fills them out. Tab should move from From to To, then let the reader decide whether to check Has draft. A shortcut used only occasionally belongs in a key menu.

**Keep controls still as values change.** Let an error take the place of the value it describes. Preserve the surrounding context and reserve enough room for both states. Align actions with the top of a changing summary. Give secondary buttons a visible surface at rest. At a fixed window size, clear a field, correct it and undo the edit. Check that the pointer still lands on the intended action. See [Settings](settings-review.md#failures-worth-repeating).

**Keep reading surfaces steady.** A read-only area earns a keyboard stop when there is more to read. Show focus on the scrollbar with a wider thumb and grip marks. A line that runs off the side gets the same stop on its sideways bar. An area with controls scrolls as focus moves through them, so its bar is no stop. Keep the text, background and line breaks steady. If a resize makes the full text visible, drop the stop and return focus to a visible control. Verify that the same text can still receive a feedback note.

**Keep the target visible.** In a read-only list with a live preview, moving the cursor should update the preview and action target together. When editing could lose work, explicitly open the item and keep its name visible. Moving to a footer is never a reason to silently choose the first row. Show the affected count for bulk actions. Disable actions with no eligible target.

**Let people copy what they can read.** A label, paragraph or code sample can support selection without adding a stop to ordinary navigation. Start a caret near the focused control. Show jump labels on request. Keep the moving end visible as lines wrap and preserve graphemes, spaces and source line breaks on copy. Use the theme's `accent` and `fg_on_accent` pair for selected text so that both ink and background have predictable contrast. A visual yank returns the caret to the start of the selected text. Esc clears the selection at the moving end and backs out one step at a time. `Ctrl+t` returns directly to the previous control. Check the [selection workflow](interaction.md#copy-displayed-text) with the keyboard and pointer.

**Separate filtering from navigation.** A quick query can narrow results immediately. Stage a multi-field search until Apply, preview the count and make cancellation lossless. Explain which choices combine and how to clear them. Keep the search and recovery controls reachable even at zero matches. Try an overlapping range and an invalid bound in [Advanced search](examples.md#how-the-filters-combine).

**Keep the keyboard model small.** Start with Normal mode, spatial movement, hints and the local leader. Show only shortcuts that work in the current state. Make a common action discoverable without already knowing its key. Preserve a way out of every editor, menu and dialog. Follow the [keyboard workflow guide](interaction.md) for mode changes, focus restoration and selection after refresh.

**Name the owner of a change.** In [Settings](examples.md#settings) a saved destination, a draft phone and a highlighted search result can all differ. Keep the saved destination on the record, show the current draft at Save and mark the chosen phone inside the picker. Put a failure beside the record that failed, even while another one has focus.

**Preserve a reading position through refresh.** In [List and detail](examples.md#list-and-detail), a new report arrives above two backpacks with the same title. Adding it keeps the cursor on its original report. Showing it moves the cursor. Opening it changes the editor. Make these distinct choices explicit. If a report closes, withdraw Send and keep its draft reachable.

**Protect work in progress.** Acknowledge an action immediately. During a slow save, show progress and prevent duplicate submission. Preserve the draft on failure and provide a retry. For a reversible change, make undo easy to find. For a consequential confirmation, name the target and consequence. Test both Escape and the visible Cancel control.

## Show what changed while someone was working

| During the task | Keep visible | Try to break it |
| --- | --- | --- |
| [Assign several reports](examples.md#batch-actions) | How many marks match, which are hidden, and the names in this submission | Sort, lose one recipient, then retry. Check exactly who received each request. |
| [Read a busy log](examples.md#live-reading) | The passage in view, a count of new entries and the reply in progress | Expand an earlier message. Catch up and finish typing in the middle of a sentence. |
| [Refresh a schedule](examples.md#data-states) | The last successful check and whether the display can still be trusted | Let a previous request finish last. Check the timestamp, platform and next available action. |

An empty result needs a specific explanation. A filter with no matches offers Clear. A valid timetable with no departures says so. A failed connection with no timetable offers Retry. Keep an older result readable after a failed refresh, with its time and a visible warning. Withdraw a stale success or failure message when the next command starts.

## Review a design

Use the [example review method](review.md). Show mockups or captures before asking for a visual decision. Name the task, keep the scene fixed and vary one treatment. Give the reader a question they can answer by looking or acting.

Then introduce one interruption. Try a long name, a narrow window, an empty result, an error or an update while the user is reading. Check these questions at each transition.

1. What is most important on this screen? Is it still obvious at a glance?
2. What has focus, what is selected and what will the next action change?
3. Can someone complete the task by keyboard alone? Does clicking give the same result?
4. Can they tell what happened, recover from a mistake and return to the same object?
5. Can another application obtain this behavior through the public Sable API?

When a shared default fails, reduce the failure to a small example and fix it at the narrowest reusable layer. Keep domain policy in the application. Check the original workflow again after changing a primitive.
