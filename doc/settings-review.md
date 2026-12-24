# Reviewing Settings

Use the [walkthrough](examples.md#settings) first. Basel leaves at 07:18, Zürich at 17:42. In the tour the new reminder times are 07:08 and 17:17. After a failed Basel save the active times must still be 07:13 and 17:27. Those predictions come from subtracting the lead times from the departures.

## Reproduce a review

Each run starts fresh. The headless launcher isolates the clipboard and the driver configures a private feedback directory. Repeat with `--light` and a different output directory.

```sh
nix develop -c cargo build -p sable-demo --example settings
nix develop -c cargo test -p sable-demo --example settings
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example settings --arg=--manual --resolution 400x520 --out screenshots/trips
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example settings --scenario scripts/settings-worker-scenario.json \
  --resolution 400x520 --out screenshots/replies
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example settings --arg=--manual --scenario scripts/settings-input-scenario.json \
  --resolution 580x360 --out screenshots/gestures
```

- In the [tour](../scripts/settings-scenario.json), compare `switch`, `late-failure` and `late-success`. Follow the name beside the badge, the dot, the ring and the preview. A draft phone is **Selected** in the picker. The saved destination stays on the trip card.
- In the [worker run](../scripts/settings-worker-scenario.json), a real six-second delay spans Insert and another spans an open command guide. Inspect `mode_badge`, `local_commands` and the saved fields in `report.json`. The message in the live editor reaches the application when the editor commits.
- The [input run](../scripts/settings-input-scenario.json) holds keys with `wtype` in a private compositor and checks specific hint assignments. If the layout moves, inspect the new hints and preserve the repeated-letter and final-letter cases. Compare `--env SABLE_FEEDBACK_DIR=` to the default run with F8 available but closed. A harness-only test missed a regression in that configuration.

## Failures worth repeating

| Interrupt the task | What went wrong | Evidence of recovery |
| --- | --- | --- |
| Focus the Zürich trip card with `F` and its hint while Basel is open. Copy the card. | A driver `y y` showed “Yanked” while another application received nothing. | Send [native copy keys](../skills/sable/references/driver.md) in the private compositor. At 400×520 check for Zürich, 17:27 and Work phone in the pasted bytes. Basel should still be open. |
| Edit just the message and click Save from Insert | A second lookup used a different field ID. The form said Active and hid Save. | Use [one editor handle](../skills/sable/references/editing.md) for preview and input. Compare the saved message bytes. Switch trips before leaving another field and check the owner of its callback. |
| Choose Both, enter 7 for Basel, clear it and type 60. | The error removed the delivery details, shortened the preview by 24 pixels and moved both buttons down 12 pixels. Discard looked like plain text. | At 900×630 and 340×560 compare preview, Save and Discard bounds after each edit. Keep delivery and alerts visible as the time changes to an error. Click the original Save position while invalid. It should return to Minutes without saving. |
| Change the height from 489 to 490 at a width of 640, then press `j` from Alerts | Save moved away from the right column. The same key landed on Discard. | Verify the route in the harness and native window. Their text widths can differ. Check the focus ring and press Enter to confirm the intended action. |
| Select Both and Personal phone with alerts enabled | The last line of the preview could contain only “on”. | Check the [preview](../crates/sable-demo/examples/settings/view.rs) at 340×560 and 580×560. Expect “Both (Personal)” and “Platform alerts on”. Inspect the image for line breaks even when the full text and bounds pass. |
| Fail a save at 10 minutes, then type 20 in Insert | The time updated to 06:58 while the old Retry still described 10. | Check `h.target_label("basel:save")` before blur. Expect Save for 20, Fix for 100 and Retry for 010. Only 010 still means 10. |
| Save both trips, start a command, finish the first request, then complete the command | The same key could now fail the other trip. | Compare the advertised key and label before and after the reply. Check the other request ID. Reopen the guide for its new target. |
| Open a discard confirmation, press `f` and resize | Cancel’s old hint could discard the draft. Holding a repeated letter could confirm by itself. | Use the original Cancel tag. Check that the draft survives. Try a fresh two-press confirmation. |
| Hold the last hint key while opening a field, or click a new field while holding `x` | Repeats could type or delete in the new editor. | Compare both drafts. As a control, press and hold `x` inside Vim Normal and verify it still deletes repeatedly. |
| Double-click as the form returns, even over previously empty space | A second press could submit Retry, toggle alerts or change delivery. | Check the request count and each setting. A fresh press should still work. |
| Click the gap beside Minutes at 580×360 | An internal minimum width extended the editor beyond its visible ring. The measured control passed. | Compare the PNG to the bounds. Click just outside and inside the right edge. Only the inside click should start editing. |
| Save, edit again and revert or discard | An unrelated draft erased Undo. | Undo is available on the clean record. Check time, destination, message and alerts on both trips. |

The [Settings tests](../crates/sable-demo/examples/settings/tests.rs) inject precise event orders. The native runs test actual layout, key repeats and clipboard contents. For an empty message, put a known value on the clipboard, copy the field and check the original value remains. For whitespace compare exact bytes. Counts and screenshots alone cannot prove either.

These are in-memory saves. No notification is sent. A real service needs its own cancellation and write guarantees. See the [authoring pattern](../skills/sable/references/settings.md) and the [smaller examples](reminder-review.md).
