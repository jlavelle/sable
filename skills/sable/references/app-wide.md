# Keys on every screen, tab counts and the window title

Declare these once, in `ModalApp`. Commands of one screen stay on [`,`](modes.md).

```rust
use sable::prelude::*;

#[derive(Clone)]
enum Msg { New, Window, Beside(String), Remove(Vec<String>) }
struct Inbox { waiting: usize, late: bool }

impl ModalApp for Inbox {
    type Screen = &'static str;
    type Msg = Msg;
    fn leader_keymap(&self) -> LeaderKeymap<Msg> {
        let mut keys = LeaderKeymap::new();
        keys.bind("n", "New job", Msg::New).unwrap();
        keys.bind("w o", "Open in a window", Msg::Window).unwrap();
        keys
    }
    fn screen_count(&self, _: Self::Screen) -> Option<usize> {
        Some(self.waiting)
    }
    fn toolbar_text(&self) -> Option<String> {
        self.late.then(|| "Backup is late".into())
    }
    fn window_title(&self) -> Option<String> {
        Some(format!("Jobs · {}", self.waiting))
    }
    fn on_open_row(&self, _: &'static str, key: &str) -> Option<(&'static str, Msg)> {
        Some(("beside", Msg::Beside(key.into())))
    }
    fn on_delete_selected(&self, _: &'static str, keys: &[String]) -> Option<Msg> {
        Some(Msg::Remove(keys.into()))
    }
    fn keeps_marks_on_delete(&self, _: &'static str) -> bool { true }
    # fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> { vec![] }
    # fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> { LocalKeymap::new() }
    # fn update(&mut self, _: Msg, _: &mut ShellCtx<Self::Screen, Msg>) {}
    # fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> SableElement { ui.vim_field("n", "N", "", false, |_| Msg::New) }
}
```

- `Space n` runs New job. It also shows in the menu, the palette and `?`. `bind` refuses a key that hides one of Sable's or yours. Dialogs and Insert keep these keys away.
- For one screen without a tab, return false from `has_tab()` and start with `LeaderKeymap::for_app(self)`. `Space 1` to `9` are yours.
- The menu keeps the message it showed. `ctx.expire_local_commands(reason)` retires it.
- On a page opened from another, return a message from `on_back(screen)`. Esc sends it when nothing is left to close, and the bottom bar says so.
- A narrow window hides counts and cuts top bar text.
- `o` sends `on_open_row` and the bottom bar shows its name.
- With `keeps_marks_on_delete`, `dd` leaves marks until `ctx.unmark`, so Cancel in a [confirmation](confirm.md) loses none.

Test with `h.observe().leader_menu`, `h.region_text("count:jobs")` and `h.window_title()`.
