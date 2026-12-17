# sable testing and verification reference

## 1. Headless GPUI tests (`sable::testkit`)

Enable `sable = { ..., features = ["testkit"] }` in `[dev-dependencies]` (never depend on `gpui` directly).

- **Bounded window harness:**
  - `ShellTestHarness::new(app)` opens a `1440x900` headless window.
  - `ShellTestHarness::with_size(app, ...)` tests tight viewports where long text, rubrics, and bottom splits actually overflow.
  - Drive input with `h.dispatch_key_tokens("escape ctrl-l ctrl-d")` (or `h.keystrokes(...)`) and `h.simulate_input("text")`.
  - Observe state with `h.observe()` (`screen_id`, `mode_kind`, `active_pane`, `focused_id`, `visible_targets`, `content_scroll`, `table_scroll_status`, `capture`, `capture_suspended`, `invariants_ok`, `invariant_errors`, `app`).
  - Activate specific controls externally via `h.keystrokes("f")` + `h.hint_keys_for("target:id")`.
- **Invariants checked by `h.assert_invariants(label)`:**
  - `[FOCUS-MISSING]`, `[OVERLAY-DUP]`, `[SPLIT-BOUNDS]`, `[RESIZE-OVERLAY]`, `[FOCUS-HANDLE-LOST]`, `[GHOST-TARGET]`, `[FOCUS-CLIPPED]`, `[SCROLL-UNBOUNDED]`, `[FRAME-DUP-ID]`, `[FRAME-EMPTY-YANK]`.
- **Long-content test checklist:**
  1. Seed fixtures that genuinely exceed the pane height (e.g. 60–120 lines in Main, Inspector, and Bottom).
  2. Assert `h.assert_invariants(...)` passes (verifying zero `[SCROLL-UNBOUNDED]` violations).
  3. Assert `obs.content_scroll[clip].max_offset_px > 50.0` for every tall pane.
  4. Verify fixed footer controls sit inside `region:main` (not merely inside the window height, because a 260px Bottom split hides controls pushed below `region:main.bottom()`).
  5. On Capture screens, exercise `Esc` -> Normal mode, `C-l` / `C-j` reaching text-only Inspector/Bottom `ScrollRegion`s, scrolling them, and verifying Capture re-arm behavior on `spec.id()` transitions.
- **Generic app-law fuzzer:**
  - Call `sable::testkit::verify_app_laws::<MyApp>()` in a `#[test]` to audit every screen, yank contracts, Help/Palette focus restoration, Resize mode unwind, and 300 seeded random keystrokes.

### Interaction checks

Write down the initial screen, mode, pane, focused control and open item. Replay the user's keys with `dispatch_key_tokens`. Split the sequence at each change of target or mode. Use `simulate_input` for text. A test that sends the final message directly skips focus, key routing and disabled bindings.

Observe both sides of the interaction. Read `focused_id`, `active_pane`, `mode_kind`, `overlay_stack` and offsets from `h.observe()`. Read the actual preview key, visible row keys and draft from `h.read_shell(|s, _| ...)` or expose them via `ModalApp::observe`. Record submitted keys in a fake transport. Deriving the expected action key from the same code that chooses the target hides mistakes.

#### Find and act on the right item

Use rows A and B with identical titles, a read-only row C, and enough filler to scroll. Give the records different bodies and stable IDs. The [worked example](../SKILL.md#minimal-worked-example) exercises the single-item case. For a list, add these steps.

| Drive | Check before continuing |
| --- | --- |
| Focus A, then `j` | B owns the visible ring. A live preview shows B. With explicit open, A stays labelled as open and a conflicting shortcut submits nothing. |
| `k`, then `j` and `enter` if needed | The route works in both directions. B's details, available actions and ID agree. |
| Open a decision on B, then reorder or refresh the fixture | Confirm still targets B or safely refuses a stale decision. Removing B cannot redirect the action to A. |
| Approve B on a fresh fixture | Exactly one call names B. A and its draft survive. The successor is visible. Repeat on the last and only rows. |
| Narrow, sort both ways, refresh, clear | Assert the exact visible key sequence, counts and active controls. Check a surviving key, an excluded key and zero results. Reset restores the default order. |

Include the first and last movement, an off-screen move, and a pane round trip. Inspect a screenshot where the cursor and opened item differ. If both look actionable, the design still needs work even when all IDs are valid.

#### Audit what the UI promises

Read the rendered header, buttons, footer, local menu and mode legend independently of the binding declarations. For each advertised chord, start from the pictured state, press the exact sequence and assert its effect. Repeat on C, an empty result, and with a dialog in front. Unavailable actions should disappear or be visibly disabled. Check that no action reaches a background item.

- For Capture, compare `capture.legend` to the fixture's permitted actions. Test entry, an unbound key, `escape`, changing rows while suspended, `space c` and returning from an editor. Inspect the focused field in both screenshots. Its Normal entry hint must disappear when Capture owns Enter. A screen designed for Normal should stay there after refresh.
- For scrolling, first prove overflow with `max_offset_px > 0`. Test `shift-j`, `shift-k`, `ctrl-d` and `ctrl-u` separately where advertised. Start with room in the requested direction. Compare the intended clip's offset before and after each key and check adjacent clips stay put. A combined sequence can pass when only one key works. Change the same clip from short to tall and back. Assert `capture.scroll_target` changes from `None` to the clip ID and back without a second key. Remove the clip, try the keys, then remount it and verify its offset stayed put.

#### Exercise every way out

For each custom dialog, type a draft, leave field editing, navigate to Cancel, assert its focused ID and press `enter`. Repeat from scratch with dialog-level `escape`. Assert the original overlay stack, focus, pane, mode, open key, draft policy and zero submissions. Reopen and check the field value. Test invalid input and a valid confirmation separately. Check for exactly one submission and no extra dismissal.

An app flag can become false while the overlay stays open. Check both in a driver scenario. Adapt these IDs and app fields to the fixture. The first step assumes a reason field starts in Vim Normal and Cancel sits to the right of Submit.

```json
[
  {
    "name": "focus-cancel",
    "keys": ", r escape j l",
    "expect": {
      "focused_id": "reason:cancel",
      "overlays": ["reason"],
      "app": { "pending": true }
    }
  },
  {
    "name": "cancel-by-enter",
    "keys": "enter",
    "expect": {
      "mode": "UiNormal",
      "focused_id": "row:B",
      "overlays": [],
      "app": { "pending": false, "opened": "B", "submissions": 0 }
    }
  }
]
```

## 2. End-to-end headless Sway drive (`sable-drive`)

Run the compiled binary inside a private headless Sway session with `sable-drive` (exposed by the sable flake as `packages.<system>.sable-drive`):

```sh
headless-sway sable-drive \
  --bin ./target/debug/my-app \
  --app-id my-app \
  --scenario ./scripts/drive-scenario.json \
  --out ./screenshots/drive
```

Each scenario step supports `name`, optional `run` (shell command), optional `wait_app` (dotted JSON assertions polled until satisfied), optional `keys` (space-separated tokens parsed by `sable::driver::parse_key_sequence`), and `expect` (`screen`, `mode`, `focused_id`, `overlays`, `targets_include`, `targets_exclude`, `content_scroll_gt`, `bottom_split_visible`, `app` dotted checks). Inspect the saved PNG screenshots after any layout or chrome change.
