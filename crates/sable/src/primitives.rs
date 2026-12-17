//! Native zero-border-noise GPUI chrome and display primitives for `sable`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
    canvas, div, point, px,
};
use sable_core::{core::WhichKeyEntry, yank::SableTone};

use crate::theme::{ThemeExt as _, overlay_shadow};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Native border-noise-free tonal button.
#[derive(IntoElement)]
pub struct SableButton {
    id: SharedString,
    label: SharedString,
    style: ButtonStyle,
    prefix: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl SableButton {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            style: ButtonStyle::Secondary,
            prefix: None,
            on_click: None,
        }
    }

    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    pub fn prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SableButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let (bg, fg, border_opt) = match self.style {
            ButtonStyle::Primary => (
                colors.accent.alpha(0.20),
                colors.fg_strong,
                Some(colors.accent),
            ),
            ButtonStyle::Secondary => (colors.surface, colors.fg_strong, None),
            ButtonStyle::Ghost => (gpui::transparent_black(), colors.fg_muted, None),
            ButtonStyle::Danger => (colors.danger.alpha(0.16), colors.danger, None),
        };
        let hover_bg = match self.style {
            ButtonStyle::Primary => colors.accent.alpha(0.30),
            ButtonStyle::Secondary | ButtonStyle::Ghost => colors.surface_raised,
            ButtonStyle::Danger => colors.danger.alpha(0.26),
        };

        let mut btn = div()
            .id(self.id)
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(5.0))
            .bg(bg)
            .hover(move |s| s.bg(hover_bg))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .whitespace_nowrap()
            .text_size(px(12.0))
            .font_weight(if self.style == ButtonStyle::Primary {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg);
        if let Some(bc) = border_opt {
            btn = btn.border_1().border_color(bc);
        }
        if let Some(pfx) = self.prefix {
            btn = btn.child(div().text_size(px(11.0)).child(pfx));
        }
        btn = btn.child(self.label);
        if let Some(cb) = self.on_click {
            btn = btn.on_click(move |ev, win, cx| cb(ev, win, cx));
        }
        btn
    }
}

/// Compact borderless tonal badge.
#[derive(IntoElement)]
pub struct SableBadge {
    label: SharedString,
    tone: SableTone,
}

impl SableBadge {
    pub fn new(label: impl Into<SharedString>, tone: SableTone) -> Self {
        Self {
            label: label.into(),
            tone,
        }
    }
}

impl RenderOnce for SableBadge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mono = cx.theme().metrics.font_mono.clone();
        let tint = colors.tone(self.tone);
        div()
            .px(px(6.0))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(tint.alpha(0.16))
            .font_family(mono)
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tint)
            .whitespace_nowrap()
            .child(self.label)
    }
}

/// Colored status dot + label.
#[derive(IntoElement)]
pub struct SableStatus {
    label: SharedString,
    tone: SableTone,
}

impl SableStatus {
    pub fn new(label: impl Into<SharedString>, tone: SableTone) -> Self {
        Self {
            label: label.into(),
            tone,
        }
    }
}

impl RenderOnce for SableStatus {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let dot = colors.tone(self.tone);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .whitespace_nowrap()
            .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(dot))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(colors.fg)
                    .child(self.label),
            )
    }
}

/// Borderless tonal toggle switch + label.
#[derive(IntoElement)]
pub struct SableSwitch {
    id: SharedString,
    label: SharedString,
    checked: bool,
    on_toggle: Option<ToggleHandler>,
}

impl SableSwitch {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            on_toggle: None,
        }
    }

    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SableSwitch {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let checked = self.checked;
        let track_bg = if checked {
            colors.accent.alpha(0.35)
        } else {
            colors.bg_deep
        };
        let knob_bg = if checked {
            colors.accent
        } else {
            colors.fg_muted
        };
        let track = div()
            .w(px(28.0))
            .h(px(16.0))
            .rounded_full()
            .bg(track_bg)
            .px(px(2.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_start()
            .child(
                div()
                    .ml(if checked { px(12.0) } else { px(0.0) })
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(knob_bg),
            );
        let mut root = div()
            .id(self.id)
            .px(px(4.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(7.0))
            .whitespace_nowrap()
            .child(track)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(if checked { colors.fg_strong } else { colors.fg })
                    .child(self.label),
            );
        if let Some(cb) = self.on_toggle {
            root = root.on_click(move |_, win, cx| cb(!checked, win, cx));
        }
        root
    }
}

/// Horizontal tonal progress meter.
#[derive(IntoElement)]
pub struct SableMeter {
    value: f32,
    max: f32,
}

impl SableMeter {
    pub fn new(value: f32, max: f32) -> Self {
        Self { value, max }
    }
}

impl RenderOnce for SableMeter {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let ratio = if self.max > 0.0 {
            (self.value / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill = if ratio >= 0.85 {
            colors.danger
        } else if ratio >= 0.65 {
            colors.warning
        } else {
            colors.success
        };
        div()
            .w_full()
            .h(px(5.0))
            .rounded_full()
            .bg(colors.bg_deep)
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(ratio))
                    .rounded_full()
                    .bg(fill),
            )
    }
}

/// Native GPUI canvas polyline sparkline.
#[derive(IntoElement)]
pub struct SableSparkline {
    samples: Vec<f32>,
    tone: SableTone,
    width: Pixels,
    height: Pixels,
}

impl SableSparkline {
    pub fn new(samples: Vec<f32>, tone: SableTone) -> Self {
        Self {
            samples,
            tone,
            width: px(88.0),
            height: px(20.0),
        }
    }
}

impl RenderOnce for SableSparkline {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let stroke_color = cx.theme().colors.tone(self.tone);
        let samples = self.samples;
        div().w(self.width).h(self.height).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _cx| {
                    if samples.len() < 2 {
                        return;
                    }
                    let min = samples.iter().copied().fold(f32::INFINITY, f32::min);
                    let max = samples.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    let span = (max - min).max(1e-3);
                    let w = f32::from(bounds.size.width).max(1.0);
                    let h = f32::from(bounds.size.height).max(1.0);
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let pad = 2.0_f32;
                    let mut pb = PathBuilder::stroke(px(1.5));
                    for (i, &val) in samples.iter().enumerate() {
                        let tx = i as f32 / (samples.len() - 1) as f32;
                        let ty = (val - min) / span;
                        let x = ox + tx * w;
                        let y = oy + h - pad - ty * (h - pad * 2.0);
                        let pt = point(px(x), px(y));
                        if i == 0 {
                            pb.move_to(pt);
                        } else {
                            pb.line_to(pt);
                        }
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, stroke_color);
                    }
                },
            )
            .size_full(),
        )
    }
}

/// Inline monospace code chip.
#[derive(IntoElement)]
pub struct SableCode(SharedString);

impl SableCode {
    pub fn plain(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }
}

impl RenderOnce for SableCode {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mono = cx.theme().metrics.font_mono.clone();
        div()
            .px(px(5.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .bg(colors.bg_deep)
            .font_family(mono)
            .text_size(px(11.0))
            .text_color(colors.fg_strong)
            .child(self.0)
    }
}

/// Compact keycap badge.
#[derive(IntoElement)]
pub struct SableKbd(SharedString);

impl SableKbd {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }
}

impl RenderOnce for SableKbd {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mono = cx.theme().metrics.font_mono.clone();
        div()
            .px(px(6.0))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(colors.bg_deep)
            .font_family(mono)
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.accent)
            .whitespace_nowrap()
            .child(self.0)
    }
}

/// Horizontal wrapping cluster of items.
#[derive(IntoElement)]
pub struct SableCluster {
    children: Vec<AnyElement>,
}

impl Default for SableCluster {
    fn default() -> Self {
        Self::new()
    }
}

impl SableCluster {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SableCluster {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut el = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        for ch in self.children {
            el = el.child(ch);
        }
        el
    }
}

/// Fixed-column responsive grid.
#[derive(IntoElement)]
pub struct SableGrid {
    cols: usize,
    children: Vec<AnyElement>,
}

impl SableGrid {
    pub fn new(cols: u16) -> Self {
        Self {
            cols: (cols as usize).max(1),
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SableGrid {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut col = div().w_full().flex().flex_col().gap(px(10.0));
        let mut iter = self.children.into_iter().peekable();
        while iter.peek().is_some() {
            let mut row = div().w_full().flex().flex_row().gap(px(10.0));
            for _ in 0..self.cols {
                if let Some(ch) = iter.next() {
                    row = row.child(div().flex_1().min_w_0().child(ch));
                } else {
                    row = row.child(div().flex_1().min_w_0());
                }
            }
            col = col.child(row);
        }
        col
    }
}

/// Stacked label + control + optional hint.
#[derive(IntoElement)]
pub struct SableField {
    label: SharedString,
    hint: Option<SharedString>,
    child: Option<AnyElement>,
}

impl SableField {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            hint: None,
            child: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.child = Some(child.into_any_element());
        self
    }
}

impl RenderOnce for SableField {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mut col = div().w_full().flex().flex_col().gap(px(4.0)).child(
            div()
                .text_size(px(11.5))
                .text_color(colors.fg_muted)
                .child(self.label),
        );
        if let Some(ch) = self.child {
            col = col.child(ch);
        }
        if let Some(h) = self.hint {
            col = col.child(
                div()
                    .text_size(px(10.5))
                    .text_color(colors.fg_muted)
                    .child(h),
            );
        }
        col
    }
}

/// Top tonal toolbar chrome (borderless tonal separation).
#[derive(IntoElement)]
pub struct SableToolbar {
    children: Vec<AnyElement>,
}

impl Default for SableToolbar {
    fn default() -> Self {
        Self::new()
    }
}

impl SableToolbar {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SableToolbar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mut bar = div()
            .w_full()
            .h(px(36.0))
            .flex_shrink_0()
            .px(px(10.0))
            .bg(colors.bg_sunken)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0));
        for ch in self.children {
            bar = bar.child(ch);
        }
        bar
    }
}

/// Bottom modal statusbar chrome.
#[derive(IntoElement)]
pub struct SableStatusbar {
    mode: SharedString,
    message: SharedString,
    right: SharedString,
}

impl SableStatusbar {
    pub fn new(
        mode: impl Into<SharedString>,
        message: impl Into<SharedString>,
        right: impl Into<SharedString>,
    ) -> Self {
        Self {
            mode: mode.into(),
            message: message.into(),
            right: right.into(),
        }
    }
}

impl RenderOnce for SableStatusbar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mono = cx.theme().metrics.font_mono.clone();
        div()
            .w_full()
            .h(px(24.0))
            .flex_shrink_0()
            .bg(colors.bg_sunken)
            .pr(px(10.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .min_w_0()
                    .child(
                        div()
                            .h(px(24.0))
                            .px(px(10.0))
                            .bg(colors.accent)
                            .flex()
                            .items_center()
                            .font_family(mono.clone())
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.fg_on_accent)
                            .whitespace_nowrap()
                            .child(self.mode),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.fg)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(self.message),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(mono)
                    .text_size(px(11.0))
                    .text_color(colors.fg_muted)
                    .whitespace_nowrap()
                    .child(self.right),
            )
    }
}

/// Root chrome shell composing toolbar, workspace content, and statusbar.
#[derive(IntoElement)]
pub struct SableAppShell {
    toolbar: Option<AnyElement>,
    capture_bar: Option<AnyElement>,
    statusbar: Option<AnyElement>,
    body: Option<AnyElement>,
}

impl Default for SableAppShell {
    fn default() -> Self {
        Self::new()
    }
}

impl SableAppShell {
    pub fn new() -> Self {
        Self {
            toolbar: None,
            capture_bar: None,
            statusbar: None,
            body: None,
        }
    }

    pub fn toolbar(mut self, el: impl IntoElement) -> Self {
        self.toolbar = Some(el.into_any_element());
        self
    }

    pub fn capture_bar(mut self, el: impl IntoElement) -> Self {
        self.capture_bar = Some(el.into_any_element());
        self
    }

    pub fn statusbar(mut self, el: impl IntoElement) -> Self {
        self.statusbar = Some(el.into_any_element());
        self
    }

    pub fn child(mut self, el: impl IntoElement) -> Self {
        self.body = Some(el.into_any_element());
        self
    }
}

impl RenderOnce for SableAppShell {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let sans = cx.theme().metrics.font_sans.clone();
        let mut root = div()
            .size_full()
            .bg(colors.bg)
            .text_color(colors.fg)
            .font_family(sans)
            .flex()
            .flex_col()
            .overflow_hidden();
        if let Some(tb) = self.toolbar {
            root = root.child(tb);
        }
        if let Some(b) = self.body {
            root = root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(b),
            );
        }
        if let Some(cb) = self.capture_bar {
            root = root.child(cb);
        }
        if let Some(sb) = self.statusbar {
            root = root.child(sb);
        }
        root
    }
}

/// Floating WhichKey leader-chord discovery popup.
#[derive(IntoElement)]
pub struct SableWhichKey {
    prefix: SharedString,
    entries: Vec<WhichKeyEntry>,
}

impl SableWhichKey {
    pub fn new(prefix: impl Into<SharedString>, entries: Vec<WhichKeyEntry>) -> Self {
        Self {
            prefix: prefix.into(),
            entries,
        }
    }
}

impl RenderOnce for SableWhichKey {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mono = cx.theme().metrics.font_mono.clone();
        let mut grid = div().flex().flex_row().flex_wrap().gap(px(10.0));
        for e in self.entries {
            grid = grid.child(
                div()
                    .min_w(px(160.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(SableKbd::new(e.key))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(if e.group { colors.accent } else { colors.fg })
                            .child(e.label),
                    ),
            );
        }
        div()
            .w_full()
            .rounded(px(8.0))
            .bg(colors.overlay)
            .border_1()
            .border_color(colors.overlay_border)
            .shadow(overlay_shadow(colors.shadow_overlay))
            .px(px(14.0))
            .py(px(10.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .font_family(mono)
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors.accent)
                    .child(self.prefix),
            )
            .child(grid)
    }
}

/// Splits `text` into alternating `(segment, is_matched)` spans for fuzzy/substring highlight rendering.
pub fn highlight_segments(text: &str, matched_byte_indices: &[usize]) -> Vec<(String, bool)> {
    if matched_byte_indices.is_empty() {
        return vec![(text.to_owned(), false)];
    }
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut cur = String::new();
    let mut cur_hit = false;
    for (byte_idx, ch) in text.char_indices() {
        let hit = matched_byte_indices.binary_search(&byte_idx).is_ok();
        if !cur.is_empty() && hit != cur_hit {
            out.push((std::mem::take(&mut cur), cur_hit));
        }
        cur_hit = hit;
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push((cur, cur_hit));
    }
    out
}

/// Equal-width buckets. Missing values break a line and contribute nothing to stacks.
#[derive(IntoElement)]
pub struct SablePlot {
    pub series: Vec<(SableTone, Vec<Option<f32>>)>,
    pub ceiling: f32,
    pub stacked: bool,
}

fn plot_value(value: Option<f32>, ceiling: f32) -> Option<f32> {
    value
        .filter(|v| v.is_finite())
        .map(|v| (v / ceiling).clamp(0., 1.))
}

impl RenderOnce for SablePlot {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui::{Bounds, fill, size};
        let palette = &cx.theme().colors;
        let grid = palette.fg_muted.alpha(0.25);
        let series: Vec<_> = self
            .series
            .into_iter()
            .map(|(tone, values)| (palette.tone(tone), values))
            .collect();
        let count = series
            .iter()
            .map(|(_, v)| v.len())
            .max()
            .unwrap_or_default();
        let ceiling = self.ceiling;
        div().w_full().h(px(130.)).flex_shrink_0().child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    if count == 0 || !ceiling.is_finite() || ceiling <= 0. {
                        return;
                    }
                    let width = f32::from(bounds.size.width);
                    let height = (f32::from(bounds.size.height) - 4.).max(1.);
                    let x = f32::from(bounds.origin.x);
                    let y = f32::from(bounds.origin.y) + 2.;
                    let step = width / count as f32;
                    let rect = |left: f32, top: f32, w: f32, h: f32| {
                        Bounds::new(point(px(left), px(top)), size(px(w), px(h)))
                    };
                    for fraction in [0., 0.5, 1.] {
                        window.paint_quad(fill(rect(x, y + height * fraction, width, 1.), grid));
                    }
                    let mut totals = vec![0_f32; count];
                    for (color, values) in series {
                        let mut prev = None;
                        for (i, raw) in values.into_iter().enumerate() {
                            let Some(v) = plot_value(raw, ceiling) else {
                                prev = None;
                                continue;
                            };
                            let left = x + i as f32 * step;
                            if self.stacked {
                                let base = totals[i];
                                let top = (base + v).min(1.);
                                if top > base {
                                    window.paint_quad(fill(
                                        rect(
                                            left,
                                            y + height * (1. - top),
                                            step * 0.85,
                                            height * (top - base),
                                        ),
                                        color,
                                    ));
                                }
                                totals[i] = top;
                            } else {
                                let top = y + height * (1. - v);
                                let center = left + step / 2.;
                                let pt = point(px(center), px(top));
                                if let Some(start) = prev {
                                    let mut path = PathBuilder::stroke(px(1.75));
                                    path.move_to(start);
                                    path.line_to(pt);
                                    if let Ok(line) = path.build() {
                                        window.paint_path(line, color);
                                    }
                                }
                                window.paint_quad(fill(rect(center - 1., top - 1., 2., 2.), color));
                                prev = Some(pt);
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
    }
}

#[test]
fn plot_samples_have_a_fixed_scale_and_preserve_gaps() {
    assert_eq!(plot_value(None, 100.), None);
    assert_eq!(plot_value(Some(f32::NAN), 100.), None);
    assert_eq!(plot_value(Some(25.), 100.), Some(0.25));
    assert_eq!(plot_value(Some(110.), 100.), Some(1.));
    assert_eq!(plot_value(Some(-2.), 100.), Some(0.));
}
