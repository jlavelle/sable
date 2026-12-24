# Adversarial review

Freeze one build. Give reviewers the same task, fixture and launch steps. Ask for independent attempts before sharing the tour, diagnosis or prior failures. Then give them the cases to recheck.

Before round one, agree which findings start another round, such as lost work or an action on the wrong thing. List the rest. From round two, give one reviewer the diff since the last build. Fixes hide new defects.

## Divide the questions among reviewers

- **Read the screen.** Before seeing the source, name the subject, focus, open item, selection and likely effect of Enter. Try the visible route without a tour. Compare light and dark, short and wide, and either side of a layout breakpoint. Which cues compete? What moves unnecessarily? A page says only what state things are in, what a confirmation changes and how to get back something hidden. The bottom bar names the keys.
- **Break the interaction.** Complete it by keyboard and pointer. Interrupt a draft, hold a key through a transition, resize a dialog, reverse a reply and a click. Check the next action after cancellation and recovery. Verify the exact recipient, payload and call count.
- **Challenge the implementation.** Where could a test pass with the wrong result? Swap a name in a confirmation or a word in a receipt and run the suite. Build another app from the guides alone. Which workaround does it copy?

Use the [review cases](../../../doc/review.md) as leads. A click by ID follows a moving button. Clear a field and click the original coordinates. Replace one digit in a successful edit. The check should fail even when length and call count match.

## Close each finding

Ask for the starting state, shortest failing input, expected and observed effects, consequence and evidence. Separate tested failures from hypotheses. Treat [user notes](../../../doc/feedback.md) as more cases.

Resolve conflicting claims by replay. Separate a defect from a preference. Record why a finding is settled, and reopen it when several authors work around it.

Pin a defect with a failing test at the responsible layer. Fix shared input or layout in Sable and keep task policy in the example. Rebuild and repeat the original sequence, including its lead-up. Vary one neighboring condition. Check other screens using a changed control. Resolve live notes after that replay.

Inspect the first frame after a change. A pin can point to the wrong row during a reorder and still save to the right record.
