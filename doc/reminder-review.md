# Reviewing the reminder examples

IC 108 leaves at 07:18. A five-minute reminder fires at 07:13. A ten-minute reminder fires at 07:08. These fixtures let a reviewer predict the answer without consulting the program. Each example starts independently and keeps changes in memory.

Use the [walkthroughs](examples.md#layout) to play the ordinary cases. These are the smaller failures worth trying again when changing Sable. Start fresh for each row. Use both themes and try resizing partway through.

| Screen and input | Failure the review exposed | What to verify |
| --- | --- | --- |
| [Layout](../crates/sable-demo/examples/layout/tests.rs), 360×400, `,s` | The route switch stayed visible while the sentence below it was clipped. | The estimate and directions fit in the scroll area above the reminder action. Change route and check the minutes. |
| Layout, double-click Cancel in the reminder confirmation | The second press could change the route underneath. A held key could also cross a dialog boundary. | The same route and reminder survive. Focus returns to the trigger. Opening again still requires a decision. |
| [Actions](../crates/sable-demo/examples/actions/tests.rs), retry and double-click **Cancel save** | The second click could hit **Discard change** in the new layout. A reply between presses could also turn blank space into Undo. | One request, 07:13 active, 07:08 draft after cancellation. A new action needs a fresh click. Also test a genuine double-click within one target. |
| Actions, cancel attempt 1, start 2, then deliver a success for 1 | A test waiting past the deadline can pass simply because the old subscription stopped. | Inject the obsolete reply in the harness. A stale success or failure leaves attempt 2 pending. A duplicate reply cannot overwrite Undo. |
| [Text input](../crates/sable-demo/examples/text-input/tests.rs), `j j Enter` from the invalid 90 | The hint said Enter even though validation had already opened the editor. | Follow the hint from launch, from a click and after validation. All three produce a ten-minute draft. |
| Text input, `e l d` | The suggested `0 r 1` completed `d0` and made a valid **one-minute** reminder. The preview showed 07:17. | The badge says `VIM·PENDING`. Esc cancels the delete. Only then does `0 r 1 Esc` give 07:08. |
| Text input, change only the message, then save 21 lines | Review offered to replace a time with itself. Edit had focus while the saved time was offscreen. | Review names the change. Time and Edit stay above the message while it scrolls. Leading blank lines can be hidden in the labeled preview. Reopen to verify the exact text. |
| [Choices](../crates/sable-demo/examples/choices/tests.rs), select a phone, filter to zero, clear, enter a space | An empty-looking search could silently redirect delivery to the first device. A long query hid the part being edited. | Enter on zero matches changes nothing. Clear restores the active key. Paste and Backspace show the end of the query. Save, reopen and verify both the device and alert setting. |

For two independently editable trips, see the [Settings review](settings-review.md). It covers a reply between keystrokes, input held across a transition and overlapping saves.

## Recheck the other examples

The same checks also caught problems in earlier examples.

- In [Colors](../crates/sable-demo/examples/colors/tests.rs) the recorded bounds of a centered row spanned the pane. At 2880×900 the harness clicked their center and missed RE 37. The measured target now follows the painted row. A table also needs its scroll handle on the first layout to reveal a noninitial row.
- In [Typography](../crates/sable-demo/examples/typography/tests.rs), start Inline from its toolbar. `,s Ctrl+c` once copied the toolbar key `inline`. Ctrl+t could leave a second highlight. Repeat the [native transfer](../scripts/typography-text-scenario.json) with a drag and with `,s`. The selected words should survive entry into text mode. After yanking, `v e y` copies only “platform”.
- In [Surfaces](../crates/sable-demo/examples/surfaces/tests.rs) the last line of a longer announcement was readable while the raised preview extended eight pixels below the clip at 400×520. Check the text with `h.region_text("preview")` and measure the whole preview during Insert and again after committing. A longer message can still scroll.
- [Document](../crates/sable-demo/examples/document/tests.rs) checks the disclosure and its explanation together. [Typography](../crates/sable-demo/examples/typography/tests.rs) checks the last paragraph after switching away and back. Compare copied text against the source in both.

## Recheck input across boundaries

- At 640×360 follow the Text input correction after `j j e` and an unfinished delete. Check the live preview in Surfaces while appending text. It used to appear only after leaving the field.
- In Text input try `Enter 0 C`, paste `10`, then Esc and `0 .`. The preview should stay at 07:08. Writing pasted bytes directly into the buffer made repeat delete the digits. Compare Replace (`R`), typing, composition and paste.
- Replace the message with `"Cafe\u{301}"` using `0C` and paste. Press Esc, `0 .` and Esc. Save, reopen and copy the field. The [clipboard replay](../scripts/text-input-paste-scenario.json) checks all six UTF-8 bytes. An inclusive motion that ended one code point after the base letter left a combining mark behind. Repeating the change added another.
- In Choices press `l l Enter f j` then click Phone. The next `l` moves focus to Both. A stale partial hint used to turn that key into Cancel.
- Stack a confirmation over a custom modal. The older dialog could receive a click intended for the confirmation. [The shell tests](../crates/sable/tests/modal_shell_laws.rs) check the actual effect for both click and Enter. Also interrupt a live edit with a worker confirmation. Dismiss it and compare the draft.
- In [Choices](../scripts/choices-pointer-scenario.json), choose Phone, press Space and double-click the shortcut panel over Save. The draft should still say Phone and the saved destination Desktop. Click the same place again to save. In [Typography](../scripts/typography-pointer-scenario.json), a double-click on text help must preserve the 24-byte selection. The same gesture on the exposed time selects `18`.

## Check the order of operations

A separate form built from the skill passed when a user narrowed the window and then saved. Saving first and shrinking to 400×520 hid its confirmation. [The shell](../crates/sable/tests/modal_shell_laws.rs) now repeats the last reveal on resize while focus and scroll position hold. Check both orders. Then press **one** navigation key and shrink the window by 20 pixels. The offset should stay put. A queued layout used to restore the reveal after the first key and move the report another 20 pixels. Two keypresses concealed the bug. Repeat with a wheel gesture and a click.

An [adaptive form](../crates/sable/tests/modal_shell_laws.rs) exposed a different failure. Moving a field left Insert associated with the old pane. Hiding it lost the draft. Replacing an editable Title column with Status could deliver the title to the wrong callback. Resize during composition, check the active pane, inspect the original record and verify the replacement field is untouched.

## Evidence and limits

Use the [native driver](../skills/sable/references/driver.md) for actual key repeat, paste, resize and captures. The [harness](../skills/sable/references/testing.md) controls reply order, inspects the saved record and exercises the editor's preedit handler. A fully visible block can still contain truncated text. Inspect the screenshot. The editor tests do not cover a physical input method. The simulated worker makes no network requests and schedules no notification.
