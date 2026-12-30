# Floating toasts

Return timed holds and transient confirmations from `ModalApp::toasts` in chronological order (oldest first, newest last). Sable draws up to three cards above the bottom-right corner without changing pane bounds.

- Cards with `countdown` are holds and survive eviction ahead of transient cards.
- With more than three holds, the newest three show and a `+{n} more` chip (`toast:overflow`) appears at the top of the stack.
- Each card exposes `toast:{id}`. Its action button (`toast:action:{id}`) dispatches `action.msg` without stealing keyboard focus or leaving an editor.
- Its progress bar (`toast:progress:{id}`) tracks `ToastCountdown::progress()` in `[0.0, 1.0]`.
- Pick `ToastTone::Neutral`, `ToastTone::Accent`, or `ToastTone::Danger`.

## Worked example

```rust
use sable::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Undo(String),
}

fn toasts_for_screen() -> Vec<ToastCard<Msg>> {
    vec![
        ToastCard::new("saved", "Draft saved"),
        ToastCard::new("hold-1", "Archived message")
            .detail("Thread #42")
            .tone(ToastTone::Accent)
            .countdown(4.0, 5.0)
            .action("Undo", Msg::Undo("hold-1".into())),
    ]
}

let all = toasts_for_screen();
let visible = select_visible_toasts(&all, ToastCard::is_hold, MAX_VISIBLE_TOASTS);
assert_eq!(visible.items.len(), 2);
assert_eq!(visible.hidden_holds, 0);
assert_eq!(all[1].countdown.unwrap().display_secs(), "4s");
```

See [Confirmation](confirm.md) for destructive prompts, [Data states](data.md) for refresh status, and [Harness](testing.md) for asserting bounds.
