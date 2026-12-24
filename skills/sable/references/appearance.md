# SurfaceRole, badge_pair and contrast_on

Decide what a reader should group. Start with spacing. Add a shared background when it helps connect a label, control and result. Compare the same screen with the fill removed. Keep the positions and words fixed.

```rust
use sable::prelude::*;

fn outcome(ui: &UiFrame<()>) -> SableElement {
    let colors = &ui.theme().colors;
    let (ink, fill) = colors.badge_pair(SableTone::Danger);
    let label = ink.contrast_on(fill)
        .map(|r| format!("{r:.2}"))
        .unwrap_or_else(|| "unknown backdrop".into());
    SableElement::surface(SurfaceRole::Card, SableElement::padded(
        SableElement::row(vec![
            SableElement::badge("Failed", SableTone::Danger),
            SableElement::text(format!("Contrast {label}")),
        ])
    ))
}
```

| Role | Token | Typical use |
| --- | --- | --- |
| Pane | `bg` | Work area |
| Sunken | `bg_sunken` | Related context |
| Deep | `bg_deep` | Source or input |
| Card | `surface` | One task |
| Raised | `surface_raised` | Preview inside a group |

Read `ui.theme().colors.entries()` in a mounted view. For translucent layers compose `Rgba8::over` in paint order, starting from an opaque base. Include selection, focus and hover tints. Test the raw ratio before rounding. A value just below 4.5 can print as 4.50. Repeat in both themes via `ctx.toggle_theme()`.

Use the strongest status color on a labeled badge. In a [table](collections.md), separate the keyboard ring, persistent check, proposed range and open item. Try all on one row, then move the pointer to another and press Enter. Check the target in grayscale. Reserve borders for buttons, focus, floating layers and a pane divider.

The user zooms the whole app from 50% to 200% with `Ctrl` and `+`, `-` or `0`, so add no text size control. Every size you pass stays in logical pixels. `ui.viewport_width()` shrinks as the zoom grows, and a layout that fits a narrow window also fits a large zoom. An app opens at 100%.

See [text states](text.md) and [visual comparison](review.md).
