//! Declarative color themes: hex colors, theme definitions as written in theme files, their
//! resolution into concrete colors, and the dark/light selection an application switches between.
//!
//! A theme file is JSON:
//!
//! ```json
//! {
//!   "name": "nebula-dark",
//!   "appearance": "dark",
//!   "palette": { "orchid": "#d292d0", "base0": "#1c1b29" },
//!   "colors": { "accent": "orchid", "bg_deep": "base0", "scrim": "#00000073" }
//! }
//! ```
//!
//! `colors` must name every token in [`COLOR_TOKENS`], each as a hex literal or a `palette` name.

use std::{collections::BTreeMap, convert::Infallible, fmt, str::FromStr};

use serde::Deserialize;

use crate::yank::SableTone;

/// An sRGB color with 8-bit channels and straight alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// A string that is not `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexColorError(pub String);

impl fmt::Display for HexColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "expected a color as #rgb, #rgba, #rrggbb or #rrggbbaa, found `{}`",
            self.0
        )
    }
}

impl std::error::Error for HexColorError {}

impl FromStr for Rgba8 {
    type Err = HexColorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || HexColorError(s.to_owned());
        let nibbles: Vec<u8> = s
            .strip_prefix('#')
            .ok_or_else(invalid)?
            .chars()
            .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
            .collect::<Option<_>>()
            .ok_or_else(invalid)?;
        let channels: Vec<u8> = match nibbles.len() {
            3 | 4 => nibbles.iter().map(|n| n * 0x11).collect(),
            6 | 8 => nibbles.chunks(2).map(|p| p[0] * 0x10 + p[1]).collect(),
            _ => return Err(invalid()),
        };
        match channels[..] {
            [r, g, b] => Ok(Self { r, g, b, a: 0xff }),
            [r, g, b, a] => Ok(Self { r, g, b, a }),
            _ => Err(invalid()),
        }
    }
}

impl TryFrom<String> for Rgba8 {
    type Error = HexColorError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl fmt::Display for Rgba8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02x}", self.a)?;
        }
        Ok(())
    }
}

impl Rgba8 {
    /// Source-over composition of straight-alpha sRGB channels.
    pub fn over(self, base: Self) -> Self {
        let front = u32::from(self.a) * 255;
        let back = u32::from(base.a) * (255 - u32::from(self.a));
        let sum = front + back;
        if sum == 0 {
            return base;
        }
        let channel = |a, b| ((u32::from(a) * front + u32::from(b) * back + sum / 2) / sum) as u8;
        Self {
            r: channel(self.r, base.r),
            g: channel(self.g, base.g),
            b: channel(self.b, base.b),
            a: ((sum + 127) / 255) as u8,
        }
    }

    /// Replace the alpha channel with a fraction in the range 0 to 1.
    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (alpha.clamp(0., 1.) * 255.).round() as u8,
            ..self
        }
    }

    /// Contrast of the rendered foreground against an opaque background.
    /// Resolve any translucent background layers with `over` first.
    pub fn contrast_on(self, background: Self) -> Option<f64> {
        fn luminance(color: Rgba8) -> f64 {
            let linear = |x: u8| {
                let x = f64::from(x) / 255.;
                if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        }
        if background.a != 255 {
            return None;
        }
        let front = luminance(self.over(background));
        let back = luminance(background);
        Some((front.max(back) + 0.05) / (front.min(back) + 0.05))
    }
}

/// A theme's identifier, such as `nebula-dark`, made of ASCII letters, digits, `-`, `_` and `.`
/// so it can be typed after `:theme` and `--theme=`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct ThemeName(String);

/// A string that is empty or holds a character a [`ThemeName`] cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeNameError(pub String);

impl fmt::Display for ThemeNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "expected a theme name of ASCII letters, digits, `-`, `_` and `.`, found `{}`",
            self.0
        )
    }
}

impl std::error::Error for ThemeNameError {}

impl ThemeName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ThemeName {
    type Error = ThemeNameError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        let valid = !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if valid {
            Ok(Self(s))
        } else {
            Err(ThemeNameError(s))
        }
    }
}

impl FromStr for ThemeName {
    type Err = ThemeNameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_from(s.to_owned())
    }
}

impl fmt::Display for ThemeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for ThemeName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Dark,
    Light,
}

impl Appearance {
    pub const fn opposite(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

impl fmt::Display for Appearance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Dark => "dark",
            Self::Light => "light",
        })
    }
}

/// A color as written in a theme's `colors`: a hex literal, or the name of a `palette` entry.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum ColorRef {
    Hex(Rgba8),
    Palette(String),
}

impl TryFrom<String> for ColorRef {
    type Error = HexColorError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        if s.starts_with('#') {
            s.parse().map(Self::Hex)
        } else {
            Ok(Self::Palette(s))
        }
    }
}

macro_rules! color_tokens {
    ($($(#[$doc:meta])* $token:ident,)+) => {
        /// The semantic colors every theme defines, generic over how a color is represented.
        #[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct ColorTokens<C> {
            $($(#[$doc])* pub $token: C,)+
        }

        /// The key of every [`ColorTokens`] field, in declaration order.
        pub const COLOR_TOKENS: &[&str] = &[$(stringify!($token)),+];

        impl<C: Copy> ColorTokens<C> {
            /// All named roles in theme declaration order, including translucent colors.
            pub fn entries(&self) -> [(&'static str, C); COLOR_TOKENS.len()] {
                [ $((stringify!($token), self.$token)),+ ]
            }
        }

        impl<C> ColorTokens<C> {
            /// Converts every token, passing `f` the token's name, and stops at the first error.
            pub fn try_map<D, E>(
                self,
                mut f: impl FnMut(&'static str, C) -> Result<D, E>,
            ) -> Result<ColorTokens<D>, E> {
                Ok(ColorTokens {
                    $($token: f(stringify!($token), self.$token)?,)+
                })
            }
        }
    };
}

color_tokens! {
    bg,
    bg_sunken,
    bg_deep,
    surface,
    surface_raised,
    /// Background of floating overlays.
    overlay,
    overlay_border,
    border,
    border_strong,
    fg,
    fg_alt,
    fg_strong,
    fg_muted,
    /// Text drawn on an accent background.
    fg_on_accent,
    accent,
    accent_strong,
    secondary,
    link,
    link_visited,
    focus,
    selection,
    /// Background of marked text.
    mark,
    /// Marked text.
    mark_fg,
    info,
    success,
    warning,
    danger,
    /// Backdrop behind modal overlays.
    scrim,
    /// Drop shadow under floating overlays.
    shadow_overlay,
}

impl<C> ColorTokens<C> {
    pub fn map<D>(self, mut f: impl FnMut(C) -> D) -> ColorTokens<D> {
        match self.try_map(|_, c| Ok::<_, Infallible>(f(c))) {
            Ok(tokens) => tokens,
            Err(never) => match never {},
        }
    }
}

impl<C: Copy> ColorTokens<C> {
    pub fn tone(&self, tone: SableTone) -> C {
        match tone {
            SableTone::Neutral => self.fg_muted,
            SableTone::Accent => self.accent,
            SableTone::Info => self.info,
            SableTone::Success => self.success,
            SableTone::Warning => self.warning,
            SableTone::Danger => self.danger,
        }
    }
}

impl<C: Copy + PartialEq> ColorTokens<C> {
    /// Fill for a text field on a dialog, where a theme may already use its
    /// deepest background for the dialog itself.
    pub fn dialog_field(&self) -> C {
        if self.bg_deep == self.overlay {
            self.bg
        } else {
            self.bg_deep
        }
    }
}

impl ColorTokens<Rgba8> {
    /// Resolve a badge against a stable backing so a selected row cannot
    /// wash out its text. Return (foreground, background) for inspection.
    pub fn badge_pair(&self, tone: SableTone) -> (Rgba8, Rgba8) {
        let tint = self.tone(tone);
        let fill = tint.with_alpha(0.16).over(self.bg_deep);
        let ink = if tint.contrast_on(fill).is_some_and(|ratio| ratio < 4.5)
            && self.fg_strong.contrast_on(fill) > tint.contrast_on(fill)
        {
            self.fg_strong
        } else {
            tint
        };
        (ink, fill)
    }
}

/// A theme as written in a theme file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeDefinition {
    pub name: ThemeName,
    pub appearance: Appearance,
    #[serde(default)]
    pub palette: BTreeMap<String, Rgba8>,
    pub colors: ColorTokens<ColorRef>,
}

impl ThemeDefinition {
    /// Replaces every palette reference in `colors` with the palette's color.
    pub fn resolve(self) -> Result<Theme, ThemeError> {
        let palette = self.palette;
        let colors = self.colors.try_map(|token, color| match color {
            ColorRef::Hex(rgba) => Ok(rgba),
            ColorRef::Palette(name) => palette
                .get(&name)
                .copied()
                .ok_or(ThemeError::UnknownPaletteColor { token, name }),
        })?;
        Ok(Theme {
            name: self.name,
            appearance: self.appearance,
            colors,
        })
    }
}

/// A theme with every color resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: ThemeName,
    pub appearance: Appearance,
    pub colors: ColorTokens<Rgba8>,
}

impl Theme {
    /// Parses and resolves a theme file.
    pub fn from_json(json: &str) -> Result<Self, ThemeError> {
        serde_json::from_str::<ThemeDefinition>(json)
            .map_err(ThemeError::Json)?
            .resolve()
    }
}

#[derive(Debug)]
pub enum ThemeError {
    Json(serde_json::Error),
    UnknownPaletteColor {
        token: &'static str,
        name: String,
    },
    /// A theme would replace a registered theme of the same name but the other appearance.
    AppearanceChanged {
        name: ThemeName,
        registered: Appearance,
    },
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "invalid theme file: {e}"),
            Self::UnknownPaletteColor { token, name } => {
                write!(f, "color `{token}` names `{name}`, which the palette lacks")
            }
            Self::AppearanceChanged { name, registered } => write!(
                f,
                "theme `{name}` is already registered as a {registered} theme"
            ),
        }
    }
}

impl std::error::Error for ThemeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            Self::UnknownPaletteColor { .. } | Self::AppearanceChanged { .. } => None,
        }
    }
}

/// Which of a [`ThemeSet`]'s two themes is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    /// Follows the system appearance, falling back to dark when it is unknown.
    System,
}

impl From<Appearance> for ThemeMode {
    fn from(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Dark => Self::Dark,
            Appearance::Light => Self::Light,
        }
    }
}

/// The themes an application can show, and which it shows: one dark theme, one light theme,
/// and a [`ThemeMode`] choosing between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeSet {
    themes: BTreeMap<ThemeName, Theme>,
    dark: Theme,
    light: Theme,
    mode: ThemeMode,
}

const NEBULA_DARK_JSON: &str = include_str!("../themes/nebula-dark.json");
const NEBULA_LIGHT_JSON: &str = include_str!("../themes/nebula-light.json");

impl ThemeSet {
    /// The themes that ship with sable, `nebula-dark` and `nebula-light`, in dark mode.
    pub fn builtin() -> Self {
        let parse = |json| Theme::from_json(json).expect("builtin themes are valid");
        let dark = parse(NEBULA_DARK_JSON);
        let light = parse(NEBULA_LIGHT_JSON);
        Self {
            themes: [&dark, &light]
                .into_iter()
                .map(|t| (t.name.clone(), t.clone()))
                .collect(),
            dark,
            light,
            mode: ThemeMode::Dark,
        }
    }

    /// Registers `theme`, replacing a theme of the same name and appearance, including the one
    /// shown.
    pub fn insert(&mut self, theme: Theme) -> Result<(), ThemeError> {
        if let Some(registered) = self.themes.get(&theme.name)
            && registered.appearance != theme.appearance
        {
            return Err(ThemeError::AppearanceChanged {
                name: theme.name,
                registered: registered.appearance,
            });
        }
        let slot = self.slot_mut(theme.appearance);
        if slot.name == theme.name {
            *slot = theme.clone();
        }
        self.themes.insert(theme.name.clone(), theme);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Theme> {
        self.themes.get(name)
    }

    /// Every registered theme, ordered by name.
    pub fn iter(&self) -> impl Iterator<Item = &Theme> {
        self.themes.values()
    }

    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: ThemeMode) {
        self.mode = mode;
    }

    /// Makes `name` the theme for its appearance and switches to that appearance.
    pub fn select(&mut self, name: &str) -> Option<&Theme> {
        let theme = self.themes.get(name)?.clone();
        self.mode = theme.appearance.into();
        let slot = self.slot_mut(theme.appearance);
        *slot = theme;
        Some(slot)
    }

    /// Switches to the appearance opposite the one shown.
    pub fn toggle(&mut self, system: Option<Appearance>) {
        self.mode = self.appearance(system).opposite().into();
    }

    /// The appearance shown under `system`, the platform's appearance when known.
    pub fn appearance(&self, system: Option<Appearance>) -> Appearance {
        match self.mode {
            ThemeMode::Dark => Appearance::Dark,
            ThemeMode::Light => Appearance::Light,
            ThemeMode::System => system.unwrap_or(Appearance::Dark),
        }
    }

    /// The theme shown under `system`, the platform's appearance when known.
    pub fn active(&self, system: Option<Appearance>) -> &Theme {
        match self.appearance(system) {
            Appearance::Dark => &self.dark,
            Appearance::Light => &self.light,
        }
    }

    fn slot_mut(&mut self, appearance: Appearance) -> &mut Theme {
        match appearance {
            Appearance::Dark => &mut self.dark,
            Appearance::Light => &mut self.light,
        }
    }
}
