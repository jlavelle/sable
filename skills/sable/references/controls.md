# Actions, choices and overlays

Use `toggle` for a boolean, `radio_group` or `segmented` for one of a few values and `picker_trigger` for a searchable list. Moving to `access:all` keeps Team selected until Enter. `Ctrl+a` and `Ctrl+x` select the next or previous option from anywhere in the group. `[FRAME-OPTION-KEY]` means a blank key. Map `("any", "Any")` to `None` on selection.

```rust
use sable::prelude::*;
use SableElement as El;

#[derive(Clone)]
enum Msg { Choose(String), Alert, Desks, Save, Cancel }

fn form(ui: &mut UiFrame<Msg>, access: &str, alerts: bool) -> El {
    let group = ui.radio_group("access", "Access", access,
        &[("team", "Team"), ("all", "Everyone")], Msg::Choose);
    El::stack(vec![
        El::field("Access", None, group),
        ui.picker_trigger("desk", "Bags", YankPayload::inline("Bags"), Msg::Desks),
        El::row(vec![ui.toggle("alerts", "Send alerts", alerts, Msg::Alert)]),
        El::spread(
            ui.submit_button("save", "Save", Msg::Save),
            ui.action_button("cancel", "Cancel", None, Msg::Cancel),
        ),
    ])
}
```

- For [several openable records](settings.md), give each `ui.choice_card` its own key, saved detail and optional `Some(("Failed", SableTone::Danger))` badge. The entire card is one hit target.
- Every button has an outline at rest. Give one action `ButtonStyle::Primary`, the only strong fill. `ButtonStyle::Ghost` has no fill at rest.
- Mount the primary action where `j` from the last input reaches it. Separate `button` data with a `YankPayload` from `action_button` commands with `None`. Guard eligibility in `update`. `ui.copy_button(id, label, text)` preserves spaces on Enter, click and `yy`. Empty text leaves the clipboard intact.
- Push `OverlaySpec::Picker(PickerSpec::from_items(title, prompt, items, pick, dismiss).with_active_key(key))`. The Selected marker follows the supplied key. Use stable [item keys](collections.md). Filter to zero, try Enter, clear with Ctrl+u, choose, reopen and dismiss. Check the saved value separately from the draft.
- Use [Confirm](confirm.md) for decisions, `Drawer` for detail and [CustomModalSpec::live](dialogs.md) for forms. Give each overlay a unique `OverlayId`. `ctx.open_modal(id, spec, first)` names its first control. Use `ui.dismiss_button("cancel", "Cancel")` for the same cleanup as Esc. `ctx.close_overlay(id)` skips `on_dismiss`.

See [text input](editing.md) and [repeat and pointer tests](testing.md).
