# ShellTestHarness and verify_app_laws

Enable `sable/testkit` for tests. Use logical pixels in `ShellTestHarness::with_viewport(app, 400., 520.)`. Run `sable::testkit::verify_app_laws::<MyApp>()` on a `ModalApp + Default`, and `verify_local_commands::<MyApp>(320., 360.)` at each extreme size to tab through each dialog a `,` command opens. `verify_zoomed::<MyApp>()` moves to every control at 200%.

Characters share one width. Check a tight label natively.

Workers wait in `h.observe().subscriptions`. Send a reply with `h.dispatch_app_msg`, or start threads with `h.run_workers()`.

## Interaction checks

```rust
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

// Name starts focused. Save commits it.
fn edit<A: ModalApp>(h: &mut ShellTestHarness<A>) {
    h.dispatch_key_tokens("enter i");
    assert_eq!(h.observe().mode_badge, "INSERT");
    h.compose_text("co", None);
    h.commit_text("Coast");
    assert!(h.region_text("preview").contains("Coast"));
    h.assert_region_visible("preview");
    assert!(h.has_target("save"));
    assert_eq!(h.target_label("save"), "Save");
    h.click_target("save");
    h.resize(400., 520.);
    h.assert_region_visible("result");
    h.assert_invariants("saved from Insert");
}
```

- `h.observe()` has `focused_id`, `status_msg`, `mode_badge`, `overlay_stack`, `selection_counts["jobs"]`, `target_bounds` and `app`. Compare `h.read_app(|a| a.saved.clone())` and `h.clipboard_text()`.
- `has_target(id)` includes offscreen controls on the active layer. `assert_target_visible(id)`, `assert_region_visible(name)` and `assert_overlay_visible()` check fit and return `Rect2D` with `x, y, w, h`.
- `region_text(name)` reads selectable text, including offscreen previews. `"confirm:summary"` has a decision’s names. Compare `h.screen_text()` and `h.overlay_heading()` per screen and dialog. `target_label(id)` covers controls, which both omit.
- Send one token per key. Try `"space space c l e a r enter"`, `repeat_key("enter")` or, after `f`, part of `hint_keys_for(id)`. After a worker moves focus from Insert, `h.repeat_key("x")` must leave the next value intact.
- Race `h.press_at(x, y)`, `h.dispatch_app_msg(reply)` and `h.release_at(x, y)`. Compare [record IDs](settings.md) and call counts. Split a double-click into `click_at` and `repeat_click_at`.
- `compose_text` takes a UTF-16 selection. Verify native input with the [driver](driver.md).

See [editing](editing.md), [scrolling](layout.md) and [queues](confirm.md).
