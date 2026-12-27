# LocalKeymap, text mode and CaptureSpec

`Space Space` opens the palette, `,` or `Space m` the local commands. [Some keys](app-wide.md) work everywhere. Menus keep the messages they showed. Recheck eligibility in `update`. If it goes, `ctx.expire_local_commands(reason)` retires its commands, and their keys report the reason.

```rust
use sable::prelude::*;

fn keys(job: Option<u64>) -> LocalKeymap<u64> {
    let mut map = LocalKeymap::new();
    if let Some(id) = job {
        map.bind('p', format!("Pause job {id}"), id).expect("unique local key");
        map.bind_shared_for(SharedAction::Review, "job", id).expect("one review");
    }
    map
}
```

`SharedAction` sets one key and name for all screens: Wrap `,w`, Narrow `,n`, Save `,s`, Review `,r`. `bind` refuses `w`, `n`, Space and `: / ?`. Unbound, `q` closes the menu. Repeat no [framework key](keys.md), such as undo.

| Context | Keys |
| --- | --- |
| Normal | Ctrl with `h j k l` changes pane. `f` activates a hint, `F` focuses it. `; r` chains activations until Esc. `/` searches, `:` runs commands, `?` opens help. |
| Command line | Tab, Shift+Tab, arrows or Ctrl+n/p choose a suggestion. Enter accepts that choice even for `:theme`. Editing resets it. Check literal arguments like `:filter c`. |
| Rows | `v V` select rows. `yy` copies data. `Ctrl+t` reads text within a row. |
| Text | `Ctrl+t` without Shift enters or returns directly. `f` jumps to a block. `v` selects. `y` and `Ctrl+c` use the Vim engine's visual yank, land at the start and stay in text mode. A bare caret copies the block. Esc backs out through hints or help, selection and caret. |

Use Capture only after comparing a sustained task and error recovery against Normal. Returning `Some(CaptureSpec)` arms it. Unbound keys are consumed. Bind both `j` and `k` if browsing is essential. Check every `bind` result. Esc suspends. `Space c` or `:capture` resumes. Changing the spec ID re-arms it, so keep it stable through refresh.

Declare `scroll_target(clip_id)`. The shell reserves `J K` and routes them and `Ctrl+d/u` on actual vertical overflow. Test the same clip short, tall, short and removed. Check `capture.scroll_target`, the legend and both panes' offsets after each key.

For a race test, inspect `h.observe().local_commands` before and after the reply. It is `None` outside the local guide. Search the palette by name and a missing ID. Digits need a contiguous match.

See [editing](editing.md), [text](text.md) and [the harness](testing.md).
