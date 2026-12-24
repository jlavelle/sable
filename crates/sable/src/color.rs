//! Exact theme values and small specimens for color inspection.
use super::*;
use crate::theme::{ColorTokens, Rgba8, Theme, ThemeSet, to_hsla};

impl<Msg: Clone + 'static> UiFrame<'_, Msg> {
    /// The active resolved theme. The headless control pass uses the built-in dark theme.
    pub fn theme(&self) -> &Theme {
        if let Some(env) = &self.env {
            return crate::theme::resolved(env.app_cx);
        }
        static DEFAULTS: std::sync::OnceLock<ThemeSet> = std::sync::OnceLock::new();
        DEFAULTS.get_or_init(ThemeSet::builtin).active(None)
    }
}

/// Backgrounds for in-flow content. Floating layers get their own backing,
/// shadow and input scope from the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceRole {
    Pane,
    Sunken,
    Deep,
    Card,
    Raised,
}

impl SurfaceRole {
    pub fn token(self) -> &'static str {
        match self {
            Self::Pane => "bg",
            Self::Sunken => "bg_sunken",
            Self::Deep => "bg_deep",
            Self::Card => "surface",
            Self::Raised => "surface_raised",
        }
    }

    pub fn color<T: Copy>(self, colors: &ColorTokens<T>) -> T {
        match self {
            Self::Pane => colors.bg,
            Self::Sunken => colors.bg_sunken,
            Self::Deep => colors.bg_deep,
            Self::Card => colors.surface,
            Self::Raised => colors.surface_raised,
        }
    }
}

impl SableElement {
    /// Give a content group a tonal background. Padding stays with the child,
    /// so switching roles never moves targets or changes the reading width.
    pub fn surface(role: SurfaceRole, child: Self) -> Self {
        Self::surface_layout(role, child, false)
    }

    /// Apply a tonal background to a full-height pane with a constrained body.
    /// Wrap an [Self::padded_fill] or an [Self::fill_stack] to preserve scroll limits.
    pub fn surface_fill(role: SurfaceRole, child: Self) -> Self {
        Self::surface_layout(role, child, true)
    }

    fn surface_layout(role: SurfaceRole, child: Self, fill: bool) -> Self {
        #[derive(IntoElement)]
        struct Surface(SurfaceRole, AnyElement, bool);
        impl RenderOnce for Surface {
            fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
                let base = if self.0 == SurfaceRole::Card {
                    selection::card(div())
                } else {
                    div()
                }
                .w_full();
                let base = if self.2 {
                    base.h_full().min_h_0().flex().flex_col()
                } else {
                    base
                };
                base.min_w_0()
                    .rounded(px(6.))
                    .bg(self.0.color(&cx.theme().colors))
                    .child(self.1)
            }
        }
        Self::from_any(Surface(role, child.0, fill).into_any_element())
    }

    /// Render a labeled color pair exactly as specified for theme inspection.
    /// The label participates in normal text selection.
    pub fn color_sample(
        foreground: Rgba8,
        background: Rgba8,
        label: impl Into<SharedString>,
    ) -> Self {
        #[derive(IntoElement)]
        struct Sample(Rgba8, Rgba8, SharedString);
        impl RenderOnce for Sample {
            fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
                selection::plain(
                    div()
                        .w_full()
                        .min_w_0()
                        .py(px(6.))
                        .px(px(8.))
                        .rounded(px(4.))
                        .font_family(cx.theme().metrics.font_mono.clone())
                        .text_size(px(12.))
                        .text_color(to_hsla(self.0))
                        .bg(to_hsla(self.1))
                        .whitespace_nowrap(),
                    self.2,
                )
            }
        }
        Self::from_any(Sample(foreground, background, label.into()).into_any_element())
    }
}
