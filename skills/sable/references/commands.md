# Adaptive actions with ui.command_bar

Give the bar a full row in the main screen. The first commands stay visible longest. Sable measures rendered labels and adds More only when needed. Use distinct IDs for the trigger and every command, including commands currently inside More.

```rust
use sable::prelude::*;

#[derive(Clone)]
enum Msg { Play, Mute(bool), Stop(u64) }

fn transport(ui: &mut UiFrame<Msg>, muted: bool, take: u64) -> SableElement {
    let (label, other) = if muted { ("Unmute", "Mute") } else { ("Mute", "Unmute") };
    ui.command_bar("more", [
        BarCommand::new("play", "Play", Msg::Play).style(ButtonStyle::Primary),
        BarCommand::new("sound", label, Msg::Mute(!muted)).reserve_label(other),
        BarCommand::new("stop", "Stop recording", Msg::Stop(take)),
    ])
}
```

`reserve_label` reserves the wider state. Click Mute, then the old left edge of Stop. Both should still hit their intended buttons. A plain `ui.action_button` accepts `ButtonLabel::shortcut("Save", ", s")` to show a shortcut without changing the identity of Save. Take the key of Save or Review from [`bind_shared`](modes.md).

Rebuild the command list from current state. Share each available label and message with the keymap. The palette lists only bound commands, [app-wide ones](app-wide.md) too. More follows updates by ID. A press or activation hint that began on take 7 still carries take 7 if take 8 starts under the same label. A click that also saves a field sends the message built from the saved value. Check the take and eligibility in `update`. Retire obsolete local shortcuts with `ctx.expire_local_commands(reason)`. If the focused row goes after `,`, `:` or `Space Space`, your command does not run.

Try `ctx.focus_control("stop")`, narrow the bar and press Enter on More. Stop should have focus. Search inside More, widen, then press Enter once. It should accept the search with the highlighted action focused. Check the next Enter and the actual call count. Repeat with Esc and an intermediate width where only some actions fit.

Open `Space Space` and search for Stop. End the take from a worker. Press Enter and verify the original command expired. Open the palette again and try the same query. Check Enter, also when nothing matches.

`/` from the page names a match in More and runs nothing. A visible name comes first, then More, then a fuzzy guess.

Use [dialog buttons](controls.md) inside overlays and the [harness](testing.md) to test presses across a reply.
