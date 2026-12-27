# Keys on every page and dialog

Pages, dialogs, confirmations and drawers share these keys. Pickers keep their own. The bottom bar and `?` list them, so write no hints in the view.

| Key | Does |
| --- | --- |
| `Enter` | What a click does inside the ring |
| `o` | Opens row details, a picker or a fold |
| `x` | Marks a row, or flips a switch or choice |
| `]e ]r` | Next field with an error, or empty required one. `[` goes back |
| `gi` | Types in the last field |
| `Ctrl+Enter` | Submits the [form](editing.md) |
| `h j k l` | Moves, or scrolls a [bar](text.md). Takes a count |
| `w b` | Next or previous part of a row, or link in a paragraph |
| `0 $` | First or last part of the row |
| `{ }` | Previous or next section, table or card |
| `gg G` | First or last row or line |
| `Ctrl+d u` | Half a page |
| `H J K L` | Scrolls the area |
| `Alt+j k` | Moves an item |
| `f` | Jumps to a control |
| `Space` | [Command menu](app-wide.md) |
| `,` | This screen’s [own commands](modes.md) |
| `v` | Starts a [range](batch.md). `o` swaps ends, `gv` repeats it, `vie` takes every row |
| `]m X` | Next marked row. Clear the marks |
| `cc dd p` | Retypes, empties or pastes into a [field](editing.md) or cell. `dd` deletes a row |
| `Ctrl+a Ctrl+x` | Steps a number or [choice](controls.md). Takes a count |
| `.` | Repeats the last change on this control |
| `u Ctrl+r` | Undoes or redoes marks, values, app edits |
| `Ctrl` with `+ - 0` | [Zoom](appearance.md), even while typing |
| `Esc` | Steps back once, then closes the dialog |

## Give `{ }` somewhere to land

`El::card`, a surface with `SurfaceRole::Card`, a table and `ui.region` are sections. Loose controls between two form their own. Wrap a group with only a heading:

```rust
use sable::prelude::*;
use SableElement as El;

fn alerts(ui: &mut UiFrame<()>, on: bool) -> El {
    let sound = ui.toggle("sound", "Play a sound", on, ());
    ui.region("alerts", El::stack(vec![El::text("Alerts"), sound]))
}
```

## Connect the rest

- A table row takes `o` from its activation message.
- `ui.editable_list_row` takes one message for each direction of `Alt+j` and `Alt+k`. [Key the row](collections.md) by what it is, so focus follows a second press.
- `on_undo` and `on_redo` return the app’s messages. For several changes, call `ctx.record_change()` for each. In a dialog `u` reaches only changes made there.

## Check

Send one set of keys to a page and a dialog. Press `}` to the end, then `{` back. See [tests](testing.md).
