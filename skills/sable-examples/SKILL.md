---
name: sable-examples
description: Build or refine runnable examples in the Sable repository. Run adversarial review to a fixpoint, then use the session transcript and critiques to improve the public API, authoring skill and documentation.
---

# Iterate on a Sable example

Make a good interaction easy to reproduce in the next app. Respect narrower requests such as a design comparison or review only.

## Write the example

Pick one [design question](../../doc/design.md), a plausible mistake and a recovery. What should someone predict before pressing Enter? Show matched mockups or captures before asking for a visual choice. Vary one decision at a time.

Follow [Adding an example](../../doc/examples.md#adding-an-example) and the [authoring skill](../sable/SKILL.md). Use only public APIs and deterministic data. [Replay affected examples](../../doc/examples.md#visual-tour) with real input. Check what appears, what changed and where the next input goes. Keep the build, starting state, captures and steps together.

## Reach a fixpoint

Launch independent subagent reviewers for [adversarial review](references/review.md). Reproduce findings, fix the cause, add regression coverage and rebuild. Repeat with fresh reviewers on the new build.

A fixpoint requires a fresh round covering the whole task with no new actionable findings. Every prior finding needs a verified fix or evidence for dismissal. Keep iterating while issues remain. If blocked, name the unresolved findings and missing checks.

## Improve Sable for the next author

[Analyze the full session and critiques](references/retrospective.md). Implement improvements to the API, authoring skill and docs where the evidence warrants them. Verify the changes on a second task. If behavior changes, repeat review and examine the new evidence.

Run the [project checks](../../doc/ax.md#gates). Show how to try the example, what reviewers broke, what changed for the next author, checks run and remaining gaps.
