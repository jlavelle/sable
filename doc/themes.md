# Themes

sable draws every color from a theme, a JSON file that names a palette and maps each semantic color token to a palette entry or a hex literal. sable ships two themes, `nebula-dark` and `nebula-light`, in [`crates/sable-core/themes/`](../crates/sable-core/themes/). Read them as reference implementations when you write your own. Back to the [documentation index](README.md).

## Theme files

```json
{
  "name": "acme-dark",
  "appearance": "dark",
  "palette": {
    "ink": "#1c1b29",
    "paper": "#e8eaef",
    "plum": "#bd65b0"
  },
  "colors": {
    "bg": "ink",
    "fg": "paper",
    "accent": "plum",
    "scrim": "#00000073"
  }
}
```

The example shows four of the 29 tokens. A real file maps every token.

- **`name`**: the theme's identifier, typed after `:theme` and `--theme=`. It uses ASCII letters, digits, `-`, `_` and `.`.
- **`appearance`**: `dark` or `light`. sable keeps one theme of each appearance ready, so `:theme` can switch between them.
- **`palette`**: optional named colors. Each value is a hex color.
- **`colors`**: every token listed below, each set to a palette name or a hex color. A missing token, an unknown token, or a palette name the palette lacks makes the file invalid.

Hex colors take the CSS forms `#rgb`, `#rgba`, `#rrggbb` and `#rrggbbaa`. The alpha channel is straight, not premultiplied, so `#00000073` is black at 45% opacity.

## Color tokens

- **Backgrounds**: `bg`, `bg_sunken`, `bg_deep`, `surface` and `surface_raised`. sable separates panes, tiles, code blocks, inputs and table rows by these tones rather than by borders, so give them distinct lightness.
- **Overlays**: `overlay` fills floating overlays, `overlay_border` outlines them, `scrim` dims the screen behind them, and `shadow_overlay` colors their drop shadow.
- **Borders**: `border` and `border_strong`.
- **Text**: `fg`, `fg_alt`, `fg_strong`, `fg_muted`, and `fg_on_accent` for text drawn on an accent background.
- **Accents**: `accent`, `accent_strong`, `secondary`, `link`, `link_visited`, `focus` and `selection`.
- **Marked text**: `mark` is the background and `mark_fg` the text.
- **Status**: `info`, `success`, `warning` and `danger`.

## Switching themes

These Ex commands work in every sable application:

- **`:theme`**: switches between the dark and the light theme.
- **`:theme <name>`**: shows the named theme and makes it the theme for its appearance. Completion offers `theme <name>` for every registered theme.
- **`:dark`** and **`:light`**: show the dark or the light theme.

These flags choose the theme at launch:

- **`--dark`** and **`--light`**: start with the dark or the light theme.
- **`--theme=<name>`**: start with the named theme, whatever `--dark` or `--light` says.
- **`--theme-dir=<path>`**: load theme files from another directory. The flag can repeat.

## Adding themes

At launch, sable loads every `*.json` file from these directories, in this order:

1. `$XDG_CONFIG_HOME/sable/themes`, for themes shared by every sable application.
2. `$XDG_CONFIG_HOME/<app_id>/themes`, for one application.
3. Each `--theme-dir`.

`$XDG_CONFIG_HOME` defaults to `~/.config`. A later theme replaces an earlier theme of the same name, so a file whose `name` is `nebula-dark` restyles the builtin dark theme. A replacement must keep the appearance of the theme it replaces. sable skips an invalid file and prints the reason on stderr:

```text
sable: skipped theme file /home/you/.config/sable/themes/acme.json: color `focus` names `inc`, which the palette lacks
```

An application registers its own themes before it calls `run_app`, and the user's theme directories load over them:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut opts = sable::BootOptions::from_args("acme");
    let theme = sable::theme::Theme::from_json(include_str!("../themes/acme-dark.json"))?;
    opts.themes.insert(theme)?;
    opts.themes.select("acme-dark");
    sable::run_app::<AcmeApp>(opts);
    Ok(())
}
```
