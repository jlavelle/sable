# scroll_area, fill_stack and reveal_region

Bound a table or scroll area with `padded_fill` and `fill_stack`. Keep actions outside it. A dialog gives a scroll area 264 px. `CustomModalSpec::scroll_height_px(420.)` allows 120 to 520. `fits_content()` fits a `ui.fitted_scroll_area` up to 85% of the window. Inside, `stack`, `padded` and `card` grow naturally. `spaced_stack`, `spaced_fill_stack` and `spaced_row` take the gap first.

```rust
use sable::prelude::*;
use SableElement as El;

fn view(ui: &mut UiFrame<bool>, open: bool, details: &str, output: &str) -> El {
    let body = ui.scroll_area("report", |ui| {
        let mut rows = vec![ui.toggle("show", "Show output", open, !open)];
        if open { rows.push(El::text(output)); }
        let result = ui.region("result", El::stack(rows));
        El::stack(vec![El::text(details), result])
    });
    El::padded_fill(El::fill_stack(vec![body]))
}

fn update(open: &mut bool, next: bool, ctx: &mut ShellCtx<&'static str, bool>) {
    *open = next;
    ctx.reveal_region("result", ScrollAlign::Top);
}
```

`ui.region` measures a group without adding a stop. Reveal trigger and result together. `ctx.scroll_to_top("report")` resets an area or table.

Build controls **inside** the `scroll_area` closure. A prebuilt button from `|_| button` can put focus offscreen. Give each area its own ID. Overflowing prose gets a stop on its bar, `scroll:report`. An area with controls gets none.

Choose [columns](list-detail.md) with `ui.pane_width()` before padding. It starts at the window width, then measures again. Use `ui.viewport_width()` for optional panes. Both count [zoomed](appearance.md) pixels, so half as many at 200%.

Use `El::row(vec![El::grow(title), save, cancel])`. A nested row claims full width and can crush the title. Grow fields too. Give a [command bar](commands.md) its own row. Use `measure` for prose and `centered_fill` for a filling child. `surface_fill` bounds a [tonal area](appearance.md).

`ui.fitted_scroll_area` is as tall as its content, so buttons stand right below. Use `limited_height` for a short table and its footer. `spread_top` with `min_height` keeps buttons still beside a changing summary.

Shrink before and after Save. Check `h.assert_region_visible("result")` in the [harness](testing.md). Sable repeats the reveal on reflow until a key, click, focus change or scroll. Press a key, resize, then check `h.observe().content_scroll["report"].offset_px`. See [nested scrolling](text.md).
