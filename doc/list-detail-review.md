# Reviewing List and detail

Open the [inbox](examples.md#list-and-detail) and name two people before touching the keyboard. Enter opens Eli’s report. A reply already on screen belongs to Maya. The two backpacks deliberately share a title. Each run starts from synthetic data. **Send** records a delivery in memory. No message leaves the app.

## Replaying the three scenarios

```sh
nix develop -c cargo build -p sable-demo --example list-detail
nix develop -c cargo test -p sable-demo --example list-detail
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example list-detail --resolution 640x360 --out screenshots/inbox
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example list-detail --resolution 320x360 --report-targets \
  --scenario scripts/list-detail-search-scenario.json --out screenshots/inbox-search
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example list-detail --resolution 400x520 \
  --scenario scripts/list-detail-worker-scenario.json --out screenshots/inbox-worker
```

Repeat with `--light`. The launcher isolates feedback and the clipboard. The [driver report](ax.md#reading-a-driver-report) grows after each completed step. Check the final length and exit status. The worker run has two six-second waits. For a frozen executable, add `--bin /path/to/list-detail`.

- In the [tour](../scripts/list-detail-scenario.json), compare **refresh**, **preview** and **retained**. The first Enter still opens #185. The proposed count is one while the applied list is unchanged. Maya’s closed draft remains readable and copyable. Repeat at 400×520 with one side visible.
- In [search](../scripts/list-detail-search-scenario.json), Fix time returns to From. Both boundary drafts, #184 and #182, match the corrected inclusive interval. Reset followed by Cancel preserves that interval. In the palette, search for `clear` and press Enter. All six rows return and #184 stays open. Scroll to #180 and open Advanced. Resizing wide and narrow behind the dialog must leave Esc pointing to that same row. Entering Filter and clicking the last visible row opens #180.
- In the [worker run](../scripts/list-detail-worker-scenario.json), a native paste fills 24 lines. Compare the review at both ends. After closure, Return on Copy replaces a seeded clipboard. `wl-paste` must match every byte including trailing spaces and the final newline. A deliberate send to #184 is the only delivery. The second closure retires `,g` between the two keys.

## Failures worth repeating

| Try this | Check the result |
| --- | --- |
| At 639×520 press `,d k` to focus **Reports**. Widen to 640 and press `f`. Repeat while Advanced is open and dismiss it after resizing. | The reply for #184 regains focus. The list has jump labels and **Reports** is absent. Jump to Eli and check the reply belongs to #185. Shrink again and click **Reports** to reach his row. |
| Scroll to #180, queue `,i` and press `,l`. Repeat with `,g`. | Refresh keeps #180 in view. Show focuses #186. Neither action replaces the open draft. Press Enter to check the actual owner. |
| Filter for `maya`, open #184 and press `,i ,c`. Choose **Events → Add new reports**. Repeat using **Add 1 new**. | Both toolbar buttons disappear. Shrink to 400×520 and press Enter. Copy puts Maya’s draft on the clipboard. Repeat with **Has draft** in place of the text. |
| Click Filter on a scrolled list. Without typing, click the bottom result. | The blur callback must leave that row under the pointer until release. A second click at the old coordinates can hide a lost first click. |
| Enter `eli` while Maya’s draft is open. Apply incompatible options, then clear them. | Zero results still shows Filter and Clear. The reply belongs to #184. `,b` goes to Filter until the row returns. Both drafts survive. |
| With no other restrictions, enter `Zu` followed by a combining diaeresis and `rich`. Add a space and U+200B as a separate word. | Both queries find #183. A query containing only invisible characters leaves the list unfiltered. Paste an emoji with a joiner into a reply and compare the copied bytes. |
| Set From to `08:62` and click Apply while still in Insert. Correct the time and move from To with `j x j`. | The dialog stays open during repair. Apply and Cancel keep their positions. The last toggle leaves Apply below it. Tab and Shift+Tab reach all fields. |
| Press `,d ,t ,a` on a fresh inbox. Restrict the search to Bags with a draft and let the timer finish. | The count drops from one to zero. The dialog stays put. Test Cancel, Esc at the dialog level and the title-bar Close button in separate runs. Each returns to Copy for #184. |
| Begin a reply, schedule closure and continue typing. Alternatively leave a long reply in review. | A final edit goes to its original ID even if the editor unmounts. The review keeps the recipient and actions visible while `gg` and `G` scroll. Closure revokes the decision. Check the saved draft in Closed and the absence of a delivery. |
| Schedule closure of #186 and open #185. Start a command with `,` or search `186` in the palette while waiting. Search again after closure. | The pending key cannot retarget. The old palette entry gives the reason. A fresh search returns no match. A timer label once combined digits from #185 and “6s” into a false match. |
| Park the cursor on #180, open Advanced and shrink from 1440×900 to 320×360. Repeat with the command palette and the Send review. | Dismiss the overlay. The shell reveals #180 again. Enter opens #180. A later wheel gesture can still scroll away. |
| Resize through 640 pixels while editing, in a dialog and with Events focused. Double-click the dimmed area of Advanced. | The same column returns, the editor keeps its owner and closing the dialog does not select text underneath. |

Use [the tests](../crates/sable-demo/examples/list-detail/tests.rs) to isolate a transition. A passing shell invariant cannot tell whether the wrong report received the action. Check `open`, `visible`, `drafts` and `deliveries` in addition to focus. The application exposes IDs and filter state in `observe`. While typing, `staged` holds the last committed field values. Check the live count with `h.region_text("matches")` or a screenshot. The driver’s `--report-region matches` records geometry. Read reply text inside the harness or compare the isolated clipboard.

For an [F8 note](feedback.md#leave-a-note), pin the reply field or the exact search control. The target `detail:184:reply` belongs to Maya. The same title on #185 is a different target. Use the [list and detail](../skills/sable/references/list-detail.md) and [dialog](../skills/sable/references/dialogs.md) guides for smaller implementations.
