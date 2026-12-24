# Learn from the session

Locate this task’s transcript files, including earlier segments and subagent sessions. Read the complete sequence from the first request through the final review alongside every critique. Include failed attempts, results, user corrections and detours that eventually worked. Read long sessions in sections.

If only a summary survives for a segment, identify the gap. Use the remaining evidence and qualify conclusions that depend on missing steps. Treat transcripts as private evidence. Only sanitized lessons and public reproductions belong in the repository.

## Trace the friction

Reconstruct the intent, first plausible attempt, surprise, workaround and outcome. Compare the author’s path with the reviewers’ attempts. Look for guessed names, repeated lookups, manual layout calculations, silent failures and misleading tests. Distinguish a missing capability from a hard-to-find one.

Trace each UX critique back to the choice that produced it. Could an author follow the recommended path without a hitch and still build a confusing screen?

## Repair the cause

- **Public API.** When ordinary use invites the same mistake in another app, improve the default, types, naming or diagnostic. Replace the workaround in the example and test the shared behavior.
- **[Authoring skill](../../sable/SKILL.md).** If a safe route already exists but authors miss it, put its exact name and a minimal worked example where they look. Link the guide from the entry and compile its Rust examples.
- **Documentation.** Teach the decision in [design](../../../doc/design.md), the task and recovery in [examples](../../../doc/examples.md), or the diagnostic in [troubleshooting](../../../doc/ax.md). Remove obsolete advice.

If several screens parse control IDs to infer the active column, check the public API first. [Group controls](../../sable/references/list-detail.md) with `ui.focus_column` and read `ui.active_column()`. The app still chooses whose draft is open. Check both after resizing.

## Verify transfer

Replay the troublesome step through the public API. Give a fresh subagent a similar task in another context with only the public API and revised guidance. Withhold the workaround. Compare first attempts, actual effects and remaining detours. If the obstacle persists, revise and retry. Tie each change to an observed obstacle and a verification result. Leave sound interfaces alone.
