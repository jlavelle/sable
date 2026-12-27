# Reviewing an example

Start with a decision someone can make from the screen. In [Document](examples.md#document), a reader needs to find the rejected value, explain the error and copy a working correction. “Does the syntax highlighting look good?” misses two of those steps.

For worked cases, [follow a moving command, interrupt a selection or edit while a reply arrives](workflow-review.md).

## Before choosing a design

Start with the [gallery of native captures](examples.md#visual-tour) for existing tasks. Show at least a mockup for a new decision. Prefer two renders of the same data on the same build. Name the task before showing the alternatives. Hold width, theme, scroll position, text and focus fixed. Change one thing and explain what a different answer would change in Sable.

| Example | Change | Ask the reader |
| --- | --- | --- |
| [Typography](examples.md#typography) | Change weight on the same words | Can you distinguish emphasis from the rest of this sentence? |
| [Colors](examples.md#colors) | Move the failure color from the badge to the row | Which item failed? Which will Enter open? Try again when both are the same item. |
| [Surfaces](examples.md#surfaces) | Turn off group backgrounds without moving the field | Which text previews the announcement you are editing? |
| [Document](examples.md#document) | Turn syntax highlighting off | Which two characters must go? Can you still find the correction? |
| [Layout](examples.md#layout) | Stack the timetable | How long will the step-free route take? Can I still set a reminder? |
| [Actions](examples.md#actions) | Cancel an in-flight retry | At what time will I get a reminder? What survives another retry? |
| [Text input](examples.md#text-input) | Reach the same field through an invalid submission | If I follow the visible keys, what time will I get? |
| [Choices](examples.md#choices) | Move the ring to Phone | Where will a reminder go if I save now? |
| [List and detail](examples.md#list-and-detail) | Add a new report, then filter away one of two equal titles | Which report will Enter open? Whose draft can I copy? |
| [Settings](examples.md#settings) | Resolve the first save during an edit to the second trip | Which saved time changed? Where will the next character go? |
| [Screen composition](examples.md#screen-composition) | Wrap a revised notice beyond the height of its proof | Can I read the last line, cancel, and tell what is on display? |
| [Adaptive commands](examples.md#adaptive-commands) | Widen while searching in More | Will Enter focus Print or print a ticket? |
| [Scannable rows](examples.md#scannable-rows) | Remove Train while copying a platform | Can I still compare the two Basel services and copy the right number? |
| [Long document](examples.md#long-document) | Scroll the open field out of view | Which lines is my comment about, and is my text still there? |
| [Batch actions](examples.md#batch-actions) | Hide one mark and fail one assignment | Whose report will Retry send? Where is the hidden mark? |
| [Live reading](examples.md#live-reading) | Expand an earlier entry while three replies arrive | Can I finish the sentence and keep typing my draft? |
| [Data states](examples.md#data-states) | Deliver an older response last | Which platform was last checked, and should I rely on it? |

If the comparison needs a tour before the task makes sense, fix the scene first. In Surfaces, a field with an editable announcement and a preview made grouping easier to judge than two unexplained platform numbers.

## Review the same build twice

Keep the binary, fixture, launch flags and starting dimensions with the evidence. A finding on an older build needs a replay on the current one. A prediction from source needs a reproducer.

**Read the screen first.** From the image alone, identify the subject, focus, selection and next action. Follow the visible instructions. At 400×520 check line breaks and colliding labels. At 600×450 check that actions and results fit together. At 640×360 check the instruction, editor and preview during a correction. At 1440×900 check for unnecessary scrolling. Try both themes. Separate text enlargement from display scale.

**Then try to make the interaction fail.** Start fresh. Use the pictured shortcut before jumping by hint. Change the order of two events. Resize before opening and again while open. Scroll while labels are up. Hold Enter across a transition. Click a second control during an edit. Double-click through the middle of a key guide or help panel, then test an exposed control separately. Each can leave the final screen looking plausible while changing the wrong thing.

| Passing observation | What would still be wrong? | Stronger check |
| --- | --- | --- |
| Focus is valid | A wheel gesture hid the original button while the correction came into view. | Press the key. Compare clipboard bytes to the intended file. If no control is visible, the first key only reveals one. |
| The label changed to Hide | All the new output is below the fold. | Measure the first useful line and the trigger against the containing clip after reflow. |
| The count is two | A refresh replaced one of the marked rows. | Compare stable keys and order with the fixture, including after Cancel. |
| The dialog closed | A repeated key accepted the decision or a second click reached the page. | Record the submitted key and call count in a fake service. Check focus and the saved draft after reopening. |
| Save is visible and a click by ID works | A validation message moved the button. The test followed it. | Compare bounds before and after clearing the field. Click near the original top edge at the same coordinates in both states and check the result. |
| The button and editor fit | An inner element paints beyond its measured box and catches a neighboring click. | Try either side of the layout breakpoint. Click just inside and outside the ring. |
| The same command label is visible | A retry for the same subject has a different request ID. | Complete a save between the two keys. Check both records and try the command again with a fresh menu. |
| A form is open and its controls fit | Tab cycles over two of the controls or the last toggle sends the cursor to Cancel. | Visit every control with Tab and Shift+Tab. From the last field, toggle an option and move down to Apply. |
| The last row is visible | Committing Filter on pointer down scrolls it away before release. | Scroll, enter the field and click the last row. Check the opened record, focus and both drafts. |
| A search returns one result | A fuzzy match joins digits in two unrelated numbers. | Search for an absent record by number. Check the highlighted command and the actual effect of Enter. |
| Copy succeeded | An ellipsis, gutter or soft line break leaked into the data. | Read the system clipboard, then select one character to test where the caret landed. |

Use [ShellTestHarness](../skills/sable/references/testing.md) to isolate transitions and the [native driver](../skills/sable/references/driver.md) for pixels, input and clipboard. Use `h.assert_region_visible("answer")` or `"regions_in_view": ["answer"]` for the result, then check that the expected words fit inside it. `h.region_text("answer")` reads selectable text even when clipped. Test both orders of a save and a resize. Keep the lead-up that triggered the failure. A single large screenshot or a passing final state can conceal it.

Use the [Settings replays](settings-review.md) as a pattern. Hold the final hint key through activation. Check a deliberate second press as a control. Compare the same sequence with the live launcher's feedback configuration and with feedback disabled. A harness alone cannot verify compositor repeat timing or clipboard ownership.

For pixel checks, the development shell includes Pillow. After running the [gallery](examples.md#visual-tour), inspect one capture locally.

```sh
nix develop -c python3 -c 'from PIL import Image; print(Image.open("screenshots/layout-400x520-dark/01-aligned.png").size)'
```

The image should be 400×520 pixels. For a scaled capture, multiply the logical coordinates from [the report](ax.md#reading-a-driver-report) by `display_scale` before sampling a pixel.

Hold a press or the first letter of a tag across a reply. Try both a new label in the same place and a different request with the same label. Release, check the exact call list, then try a fresh gesture. Leave a partial hint idle for longer than a status message lasts. The way back must still be visible.

For a changed value, deliberately break the input once. Replace the intended 5 with 4 while keeping the same notice length. An assertion on the published text should fail even if the publication count is correct. Compare the final frame with a second idle capture after a resize or scroll.

## Close the loop

Reduce the failure to one starting state, the shortest input that still fails and an observable consequence. If a second screen needs the same correction, check the shared primitive or shell. Keep decisions such as when a draft becomes permanent in the application. Add the smallest regression test at the responsible layer, then repeat the original task.

Report what changed, what you actually checked and what still needs a reader. For example, preserving Unicode bytes establishes copy fidelity. A fluent reader can judge phrasing and reading order. For a [live note](feedback.md), resolve it after replaying the issue on the replacement build.

When a review finds a defect, keep the smallest failing case. Have a reviewer replay it on the replacement build and try a neighboring case that could disprove the fix. For example, reverse the order of the two clicks and the worker reply. Check the other users of a shared control. Record any remaining gaps alongside the evidence.

See [Typography](typography-review.md), [Colors, Surfaces and Document](core-example-review.md), [the reminder workflows](reminder-review.md), [Settings](settings-review.md), [List and detail](list-detail-review.md) and [six workflows from composition to data states](workflow-review.md) for reproductions.
