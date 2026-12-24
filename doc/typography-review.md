# Typography review

A reader should be able to identify a departure, understand the revised platform, compare prices and recover a full identifier at any supported width. The [runnable example](examples.md#typography) now has six views. Use this checklist to review the result or reproduce the earlier problems.

## Follow-up

| Original concern | Implemented behavior | How to check |
| --- | --- | --- |
| Whole-pane focus tint | Only overflowing read-only content takes focus. The scrollbar thumb and status bar indicate where scroll keys go. | Start at 820×520 on Article. Press `j` twice. The first press changes the thumb, the second scrolls. Enlarge to 1440×900. The Article tab should regain focus and the background should hold steady. |
| Shared reading position | Each view owns a scroll ID. Wrapped code measures its height on the first layout. | At 400×520, use `G l Enter G h Enter l Enter`. Both views should restore their last lines, including the Copy source button. |
| Cropped shortcuts | The status bar reserves space for mode and pane, then fits whole hints. Action feedback clears ten seconds after the latest action. | At 600×450, inspect the status bar, open `?`, scroll with `J` or `G` and open Local. Close with Esc. |
| Ambiguous identifiers | Overflow compares end and middle ellipses on two filenames with the same prefix. | Choose IC 109 with `,d`. Zoom with `Ctrl++`. Reveal and copy the value. It should still end in `IC-109_basel-bad.json`. |
| Broken source lines | Type scale keeps short tokens together. Overflow compares horizontal panning and soft wraps at the text margin. | Toggle `,w` and copy the source in text mode. In Document a blank gutter marks each continuation. |
| Weight and emphasis | Type scale can reuse the same words. Inline combines code, removal, strong emphasis, italic, a time highlight and a link. | Select across spans. Drag from “platform 4” to “platform 8” and copy it without the styling. Clicking the link opens the same directions as Enter with the ring around it. |
| Selecting read-only text | The [text cursor](interaction.md#copy-displayed-text) follows visible lines. Plain text also supports pointer selection. | Copy the word `Semibold`, a mixed-style sentence and a wrapped source block. Check the clipboard and the original control after return. |
| Writing systems | Unicode shows intact originals, marked sequences, middle ellipses, narrower wrapping and optional font diagnostics. Mixed-direction lines break in logical order before shaping. | Compare `,n`, `,f` and a zoom of 130%. Check the two forms of Café and the exact characters copied from the examples. |
| Figures, alignment and rhythm | Layout changes a time in two boards and varies width and vertical gaps independently. | Compare the right edges and decimal points before and after `,u`. Inspect leading, heading gaps, tracking and the labeled states under both themes. |
| Incomplete coverage | Tests check clipboard contents and visible bounds. The Sway driver checks real scroll offsets, link focus, display scale and app state. | Run [the checks](examples.md#reproducing-the-checks) and compare the PNGs with the reported state. |

### Observations from the follow-up

- With Lato loaded, the four requested weights and italic are visually distinct. The original system face rendered several samples identically. When a platform supplies only a numeric fallback ID, the diagnostic reports that ID.
- At 14 logical pixels, `iiii` and `WWWW` measured 33.6 px each in JetBrains Mono. With that font absent, both measured 33.7 px in DejaVu Sans Mono. These readings depend on the font files and renderer.
- The two built-in themes meet the example’s 4.5 to 1 text contrast threshold for the tested states, including the focused inline link on the blended fill. This check covers the listed pairings. A custom theme needs its own review.
- A translucent selection drawn over finished text reduced body contrast to 4.34 to 1 in dark and 4.21 to 1 in light. Repainting the selected glyphs with `fg_on_accent` on `accent` gives 7.08 to 1 and 5.98 to 1 respectively. The contrast test checks this pair.
- The display test changes output scale at a constant 600×450 logical viewport. The selected file, a zoom of 130% and the end of the code block survive the transition.
- A fluent reader should still check the Arabic and Hebrew phrasing and the order of IC 108 and 07:18. Glyph coverage and byte-for-byte copy cannot establish that. IME composition and editable caret movement belong in the planned text-input example.

## Original review

The following findings describe the earlier two-view [example](../crates/sable-demo/examples/typography.rs) immediately after the addition of the Rust snippet and monospace fallback. They are retained as a record of the failures that motivated these checks.

### What failed in a running window

- **A view inherits the wrong reading position.** At 400×520, press `G` in Article, then `l Enter`. Type scale opens at Body. The views share the scroll ID `specimen`. Give them separate positions. On a first visit show the title, then restore the reader's place on return.
- **The shell loses information without warning.** At 600×450 the [status bar](../crates/sable/src/primitives.rs) cuts off a shortcut. Reserve room for the active state, drop whole lower-priority hints and make the complete list available in help.
- **Code loses its visual structure.** At 400×520, press `G` on Type scale. The expression ending in `% 1440` wraps with `1440` at the left margin. A continuation looks like a new source line. Compare horizontal scrolling and soft wrapping. When line numbers matter, number only the first row of each source line. Preserve the exact source for copy.
- **The current checks pass through these failures.** The [scenario](../scripts/typography-scenario.json) verifies the selected view and focus. At 600×450 it never scrolls far enough to inspect Label, Caption or Code. Include both ends, a view switch after scrolling, and a return trip. Assert offsets and visible bounds, then inspect the captures.

A separate scratch screen using the public API showed two more behaviors at 440×830. Body and Code split a long filename inside the date, while `title_sub` hid the suffix behind an ellipsis. The same strings fit at 1080×800. Accented text, several non-Latin scripts and emoji appeared on this machine. Those observations leave reading order, caret movement, grapheme boundaries and other font installations unverified.

### Requested demonstrations

#### 1. Fit and overflow

Give two departures long names with identical prefixes and distinct destinations at the end. Include a URL, a long filename, a multiline paragraph and a source line. Compare natural wrapping, end and middle ellipsis, a two-line summary and horizontally scrollable code. Keep significant suffixes visible. Reveal and copy the full value without a mouse. Verify that enlargement and shrinking do not change the chosen object.

**Existing surface.** [Title and subtitle](../crates/sable/src/framework.rs) and table cells already truncate. The [reading column](../crates/sable/src/framework.rs) constrains measure. The public text builder needs a way to specify the overflow policy and a pattern for recovering the full value.

#### 2. Emphasis and inline composition

Hold family, size, color and words constant. Render “Platform 8 changed” at regular, medium, semibold and bold, then show italic, underline, strike-through and highlight in context. Show the requested family and weight alongside the size and line height. Distinguish the requested family from the actual fallback used for missing glyphs.

Use a single paragraph containing the old platform struck through, the new platform in strong emphasis, a train ID in code, a search match and a link. Make the link keyboard reachable. At a narrow width check punctuation, spaces, baseline, selection and copy across style boundaries. Copying should produce one coherent sentence.

**Framework gap.** [Typeset](../crates/sable/src/framework.rs) gives one string one style and uses two weights. [Row](../crates/sable/src/framework.rs) creates separate boxes with fixed gaps. GPUI offers styled text runs, alignment and line clamps. Wrap them behind the Sable API and let the text engine break the paragraph as a unit. A Markdown parser can come later.

#### 3. Writing systems, direction and fallback

Compare precomposed `Café` and decomposed `Cafe\u{301}`. Include Japanese without spaces, Arabic and Hebrew with times and Latin IDs, Indic and Thai marks, skin-tone and joined emoji, flags, nonbreaking spaces and a long translated destination. Test a line break, highlight and truncation next to each cluster. Confirm the underlying string survives copy intact. Ask a fluent reader to check mixed-direction order.

**Platform checks.** [Family selection](../crates/sable/src/theme.rs) uses installed names. Inspect actual glyph coverage, replacement boxes, line height and equal advances for `iiii` and `WWWW`. Run with and without the preferred font. Keep IME composition and editor-specific caret tests in the text-input example.

#### 4. Alignment, rhythm and accessibility

Use an updating departure board. Align destinations to the start, platforms centrally and times and fares to the end. Compare proportional and tabular figures, decimal alignment and mixed-size baselines. Update 11:11 to 20:08 and check for shifting columns. Compare compact UI labels with long-form body text, changing one variable at a time.

Zoom in at the same window width, then change the display scale separately. Check paragraph spacing, heading separation, line length, leading and tracking. Exercise normal, focused, selected, disabled and error states in both themes. Show essential information without relying on color alone.

**Contrast example.** For opaque theme tokens, `fg_alt` on `surface` measures 8.10:1 in dark and 5.60:1 in light. `fg_muted` on `selection` measures 2.84:1 and 3.16:1. These are candidate pairings for review. The scale's caption uses the former. Test actual composited states before deciding which pairs are safe.

### Acceptance criteria

At desktop and constrained sizes, a reviewer should be able to identify the correct departure, read the revised platform, open the link, copy the full identifier and return to the same place. Give each sample a stable feedback anchor. Include a keyboard path that reaches the last line. Capture evidence for both themes and compare the same content across roles, widths and states.

Start with the three reproducible narrow-window failures. Then add the mixed departure notice and test its overflow and Unicode behavior together. Defer decorative font options until a real task needs them.
