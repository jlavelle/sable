# Colors, Surfaces and Document review

The same departure appears in all three [examples](examples.md). The operator needs to spot a rejected change, distinguish a draft from what passengers can see and find out what failed. Use the [review method](review.md) to check what the screen communicates and what the next input actually does. These cases record earlier failures and how to retest them.

## Colors

**What does each cue mean when the states overlap?** Mark one train, leave a second open and focus a third. Now make IC 108 failed, focused, selected and open at the same time. Press `,p` to compare the treatments.

- A large failure fill competed with selection. The default keeps the strongest color on the labeled status badge. A check, the word **Open** and a ring identify the other states. Compare again with the dots in `,s`.
- A translucent badge picked up the row color underneath. Give the badge its own backing. Compare contrast over the focused and selected row in both themes. The contrast calculation must use the actual layers in paint order.
- A temporary range can cross rows already marked. Show proposed additions separately. Cancel preserves the marks and Enter keeps their union. Filter to zero matches, clear the filter and confirm the visible detail still names its subject.
- Start on IC 109. Press `v k k k y` and verify three trains reach the clipboard. An extra `k` once moved focus to a button and reduced the copy to IC 109. Separately, try `k x j`, `:filter 109` and `v Enter`. The footer must show one matching mark and one hidden. `yy` copies IC 109. Esc clears both.
- Narrowing the table can remove a column. Track the cell by its column key. When that column disappears, return to its row.

See the [tests](../crates/sable-demo/examples/colors/tests.rs) and [native sequence](../scripts/colors-scenario.json).

## Surfaces

**Which label, input and result belong together?** Start on Anatomy. Remove the fills with `,f` and look for the field, its preview and the surrounding context. The positions should stay fixed. Grouping offers a second exercise with two versions of a departure.

- Comparing two unexplained numbers obscured the purpose of the backgrounds. Anatomy names each role next to a working example. The field keeps its own fill when the surrounding layers are turned off.
- Type a long announcement, click inside its visible tail, make an edit and click another control. Horizontal movement should keep the caret visible and clicks must land at the displayed character. Leaving the field commits the draft before switching views.
- Open the confirmation with Enter held down. The repeat must leave the choice pending. Try Cancel by key and pointer. Check the opening control and scroll position on return. Sending the change reveals the updated result.
- A pin placed over the dialog belongs to that dialog. Close it, inspect the page and open the same dialog again.

See the [tests](../crates/sable-demo/examples/surfaces/tests.rs) and [native sequence](../scripts/surfaces-scenario.json).

## Document

**Can the reader identify the type error and obtain the complete correction?** Follow the explanation to line 4. Hide syntax highlighting. The original quotes, decoder output, patch signs and explicit result still explain the change.

- Soft breaks used to add indentation and a continuation glyph. Wrap embedded code to the left text margin. Keep the gutter empty on subsequent rows. Original whitespace, line endings and punctuation survive a copy.
- Turning wrapping off changed the height of the code block above the disclosure. Measure the horizontal track with the code. Reveal the explanation and output together. In a short window, panning brings the long line and scrollbar into view.
- Expand the decoder at 400×520, grow to 1440×900 and shrink to 356×400. The scrollbar returns on a later pass and narrows the wrapped lines. Check the explanation and output again after it settles. The [reflow sequence](../scripts/document-reflow-scenario.json) exposed clipping that the first layout missed.
- After a wheel gesture, Enter could act on a hidden copy button. Test scrolling with and without a visible successor. When only prose is in view, the first press reveals the control. Repeat to activate. Repeat this test with `Ctrl+c` and `yy`, then scroll while hint labels are visible.
- A text selection can remain off screen while the reader checks another section. Verify the edge cue, open F8 feedback in the visible section, cancel it and use Enter to return to the selection.
- In the unwrapped announcement, move to the end, up to the shorter line and back. Select backwards to the beginning and yank. Compare the clipboard to the entire original line. This catches a preferred column that shifted with the horizontal viewport.

See the [tests](../crates/sable-demo/examples/document/tests.rs) and [native sequence](../scripts/document-scenario.json). The example checks the platform type locally. It does not establish that the rest of the record is valid.

## Reproduce

Run `./scripts/check-ax-gates`. Inspect `screenshots/<example>-<resolution>-<appearance>/` alongside each `report.json`. Check the words and marks at 400×520, the reading order at 600×450, the field and live preview at 640×360 and the extra space at 1440×900. Repeat with the other theme. The [gates](ax.md) exercise keyboard, pointer and clipboard behavior. Judge the hierarchy and legibility from the actual renders.
