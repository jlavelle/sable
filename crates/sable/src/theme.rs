//! The active theme's GPUI colors and metrics, and the app-wide [`ThemeSet`] behind them.
//!
//! Themes are declarative JSON files; see [`sable_core::theme`] for the format.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

use crate::scale::px;
use gpui::{App, BoxShadow, Global, Hsla, Pixels, Rgba, SharedString, WindowAppearance, point};
pub use sable_core::theme::{
    Appearance, COLOR_TOKENS, ColorRef, ColorTokens, Rgba8, Theme, ThemeDefinition, ThemeError,
    ThemeMode, ThemeName, ThemeSet,
};

pub type ThemeColors = ColorTokens<Hsla>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Space {
    S1,
    S2,
    #[default]
    S3,
    S4,
    S5,
    S6,
}

impl Space {
    pub fn px(self) -> Pixels {
        match self {
            Self::S1 => px(2.0),
            Self::S2 => px(4.0),
            Self::S3 => px(8.0),
            Self::S4 => px(12.0),
            Self::S5 => px(16.0),
            Self::S6 => px(24.0),
        }
    }
}

impl From<Space> for Pixels {
    fn from(space: Space) -> Self {
        space.px()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
    Xxl,
}

impl FontSize {
    pub fn px(self) -> Pixels {
        match self {
            Self::Xs => px(11.0),
            Self::Sm => px(12.0),
            Self::Md => px(13.0),
            Self::Lg => px(14.0),
            Self::Xl => px(17.0),
            Self::Xxl => px(22.0),
        }
    }
}

impl From<FontSize> for Pixels {
    fn from(size: FontSize) -> Self {
        size.px()
    }
}

pub fn to_hsla(color: Rgba8) -> Hsla {
    let channel = |c: u8| f32::from(c) / 255.0;
    Rgba {
        r: channel(color.r),
        g: channel(color.g),
        b: channel(color.b),
        a: channel(color.a),
    }
    .into()
}

pub fn overlay_shadow(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.0), px(6.0)),
        blur_radius: px(18.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

#[derive(Clone, Debug, PartialEq)]
/// Sizes are in logical pixels.
pub struct ThemeMetrics {
    pub font_sans: SharedString,
    pub font_mono: SharedString,
    pub control_height: f32,
    pub control_padding: f32,
    pub radius: f32,
    pub border_width: f32,
}

impl Default for ThemeMetrics {
    fn default() -> Self {
        Self {
            font_sans: SharedString::new_static(".SystemUIFont"),
            font_mono: SharedString::new_static("JetBrains Mono"),
            control_height: 24.,
            control_padding: 8.,
            radius: 5.,
            border_width: 1.,
        }
    }
}

// An absent named font can silently fall back to the proportional UI face.
fn installed_mono(names: &[String]) -> SharedString {
    let families = [
        "JetBrains Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Noto Sans Mono",
        "Input Mono",
        "Menlo",
        "Consolas",
        "Courier New",
    ];
    let name = families
        .into_iter()
        .find(|family| names.iter().any(|n| n == family))
        .unwrap_or("monospace");
    SharedString::new_static(name)
}

// GPUI takes IBM Plex Sans as the system font on Linux. Without it, GPUI draws
// every weight and style with the regular face of a family from its own list.
fn installed_sans(names: &[String]) -> Option<SharedString> {
    let families = [
        "IBM Plex Sans",
        "Ubuntu",
        "Adwaita Sans",
        "Cantarell",
        "Noto Sans",
        "DejaVu Sans",
        "Liberation Sans",
    ];
    let name = families
        .into_iter()
        .find(|family| names.iter().any(|n| n == family))?;
    Some(SharedString::new_static(name))
}

/// The theme on screen, with its colors converted for GPUI.
#[derive(Clone, Debug, PartialEq)]
pub struct SableTheme {
    pub name: ThemeName,
    pub appearance: Appearance,
    pub colors: ThemeColors,
    pub metrics: ThemeMetrics,
}

impl From<&Theme> for SableTheme {
    fn from(theme: &Theme) -> Self {
        Self {
            name: theme.name.clone(),
            appearance: theme.appearance,
            colors: theme.colors.clone().map(to_hsla),
            metrics: ThemeMetrics::default(),
        }
    }
}

struct ThemeState {
    set: ThemeSet,
    active: SableTheme,
}

impl ThemeState {
    fn new(set: ThemeSet, system: Option<Appearance>) -> Self {
        let active = SableTheme::from(set.active(system));
        Self { set, active }
    }
}

impl Default for ThemeState {
    fn default() -> Self {
        Self::new(ThemeSet::builtin(), None)
    }
}

impl Global for ThemeState {}

fn system_appearance(cx: &App) -> Option<Appearance> {
    Some(match cx.window_appearance() {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
    })
}

fn update_themes<R>(cx: &mut App, f: impl FnOnce(&mut ThemeSet, Option<Appearance>) -> R) -> R {
    let system = system_appearance(cx);
    let state = cx.default_global::<ThemeState>();
    let out = f(&mut state.set, system);
    let mut active = SableTheme::from(state.set.active(system));
    active.metrics.clone_from(&state.active.metrics);
    state.active = active;
    cx.refresh_windows();
    out
}

pub(crate) fn resolved(cx: &App) -> &Theme {
    cx.theme_set()
        .get(cx.theme().name.as_str())
        .expect("the active theme is registered")
}

pub trait ThemeExt {
    fn theme(&self) -> &SableTheme;
    fn theme_set(&self) -> &ThemeSet;
    fn set_theme_mode(&mut self, mode: ThemeMode);
    /// Shows the registered theme `name` and returns whether one exists.
    fn select_theme(&mut self, name: &str) -> bool;
    fn toggle_theme(&mut self);
}

impl ThemeExt for App {
    fn theme(&self) -> &SableTheme {
        &state(self).active
    }

    fn theme_set(&self) -> &ThemeSet {
        &state(self).set
    }

    fn set_theme_mode(&mut self, mode: ThemeMode) {
        update_themes(self, |set, _| set.set_mode(mode));
    }

    fn select_theme(&mut self, name: &str) -> bool {
        update_themes(self, |set, _| set.select(name).is_some())
    }

    fn toggle_theme(&mut self) {
        update_themes(self, |set, system| set.toggle(system));
    }
}

fn state(cx: &App) -> &ThemeState {
    cx.try_global::<ThemeState>()
        .expect("sable::theme::init(cx) must be called before reading the theme")
}

/// Installs the builtin themes unless the `App` already has a theme set.
pub fn init(cx: &mut App) {
    if cx.try_global::<ThemeState>().is_none() {
        install(cx, ThemeSet::builtin());
    }
}

/// Replaces the `App`'s theme set with `set`.
pub fn install(cx: &mut App, set: ThemeSet) {
    install_with_family(cx, set, None);
}

pub(crate) fn install_with_family(cx: &mut App, set: ThemeSet, sans: Option<String>) {
    let system = system_appearance(cx);
    let mut state = ThemeState::new(set, system);
    let names = cx.text_system().all_font_names();
    state.active.metrics.font_mono = installed_mono(&names);
    if let Some(family) = sans.filter(|family| names.contains(family)) {
        state.active.metrics.font_sans = family.into();
    } else if cfg!(target_os = "linux")
        && let Some(family) = installed_sans(&names)
    {
        state.active.metrics.font_sans = family;
    }
    cx.set_global(state);
}

#[derive(Debug)]
pub enum ThemeFileError {
    Io(io::Error),
    Theme(ThemeError),
}

impl fmt::Display for ThemeFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Theme(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ThemeFileError {}

/// Registers every `*.json` theme file in `dir` in file-name order, so a later file replaces an
/// earlier theme of the same name, and returns each file it skipped with the reason. A missing
/// directory holds no themes.
pub fn load_theme_dir(set: &mut ThemeSet, dir: &Path) -> Vec<(PathBuf, ThemeFileError)> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => return vec![(dir.to_path_buf(), ThemeFileError::Io(e))],
    };
    let mut skipped = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            Err(e) => skipped.push((dir.to_path_buf(), ThemeFileError::Io(e))),
        }
    }
    paths.retain(|p| p.extension().is_some_and(|ext| ext == "json"));
    paths.sort();
    for path in paths {
        let loaded = fs::read_to_string(&path)
            .map_err(ThemeFileError::Io)
            .and_then(|json| Theme::from_json(&json).map_err(ThemeFileError::Theme))
            .and_then(|theme| set.insert(theme).map_err(ThemeFileError::Theme));
        if let Err(e) = loaded {
            skipped.push((path, e));
        }
    }
    skipped
}

#[cfg(test)]
mod font_tests {
    use super::*;

    #[test]
    fn missing_preferred_font_uses_an_installed_monospace_family() {
        let mut names = vec!["DejaVu Sans".to_owned(), "DejaVu Sans Mono".to_owned()];
        assert_eq!(installed_mono(&names).as_ref(), "DejaVu Sans Mono");
        names.push("JetBrains Mono".to_owned());
        assert_eq!(installed_mono(&names).as_ref(), "JetBrains Mono");
        assert_eq!(installed_mono(&[]).as_ref(), "monospace");
    }

    #[test]
    fn missing_system_font_uses_an_installed_family_with_its_weights() {
        let mut names = vec!["DejaVu Sans Mono".to_owned()];
        assert_eq!(installed_sans(&names), None);
        names.push("DejaVu Sans".to_owned());
        assert_eq!(installed_sans(&names).as_deref(), Some("DejaVu Sans"));
        names.push("IBM Plex Sans".to_owned());
        assert_eq!(installed_sans(&names).as_deref(), Some("IBM Plex Sans"));
    }
}
