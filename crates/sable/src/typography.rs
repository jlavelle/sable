//! Semantic reading styles, styled paragraphs and source text. Keep GPUI inside Sable.
#[path = "typography/pan.rs"]
mod pan;
#[path = "typography/source.rs"]
mod source;
#[path = "typography/syntax.rs"]
mod syntax;

pub use source::{SourceDocument, SourceOptions, SourceView};
pub use syntax::SourceSyntax;

use super::*;
use crate::scale::{logical, stroke};
use gpui::{
    AvailableSpace, Bounds, Element, ElementId, FontFeatures, GlobalElementId, InspectorElementId,
    InteractiveText, LayoutId, MouseButton, Pixels, Style, StyledText, TextRun, font,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeWeight {
    Regular,
    Medium,
    Semibold,
    Bold,
}

impl TypeWeight {
    /// Requested OpenType weight. Individual families may substitute a nearby face.
    pub fn number(self) -> u16 {
        self.native().0 as u16
    }

    fn native(self) -> FontWeight {
        match self {
            Self::Regular => FontWeight::NORMAL,
            Self::Medium => FontWeight::MEDIUM,
            Self::Semibold => FontWeight::SEMIBOLD,
            Self::Bold => FontWeight::BOLD,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FigureStyle {
    Default,
    Proportional,
    Tabular,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFit {
    Wrap,
    End,
    Middle,
    Clamp(usize),
}

/// States presented by a specimen or a read-only value. Does not enable or disable input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextState {
    Normal,
    Focused,
    Selected,
    Disabled,
    Error,
}

#[derive(Clone, Copy, Debug)]
pub struct TypeStyle {
    pub role: TextRole,
    pub weight: TypeWeight,
    pub align: TypeAlign,
    pub fit: TextFit,
    pub state: TextState,
    pub figures: FigureStyle,
    pub scale: f32,
    pub leading: f32,
    /// Replaces the color of the role, such as Neutral for a quiet detail.
    pub tone: Option<sable_core::yank::SableTone>,
}

impl TypeStyle {
    pub fn new(role: TextRole) -> Self {
        let weight = match role {
            TextRole::Title | TextRole::Heading | TextRole::Label => TypeWeight::Semibold,
            _ => TypeWeight::Regular,
        };
        Self {
            role,
            weight,
            align: TypeAlign::Left,
            fit: TextFit::Wrap,
            state: TextState::Normal,
            figures: FigureStyle::Default,
            scale: 1.,
            leading: 1.,
            tone: None,
        }
    }

    pub fn metrics(self) -> (f32, f32) {
        let (size, height) = self.role.metrics();
        let scale = self.scale.clamp(0.5, 4.);
        (size * scale, (height * self.leading).max(size) * scale)
    }

    fn family(self, cx: &App) -> SharedString {
        let m = &cx.theme().metrics;
        if self.role == TextRole::Code {
            m.font_mono.clone()
        } else {
            m.font_sans.clone()
        }
    }

    fn face(self, cx: &App) -> gpui::Font {
        let mut face = font(self.family(cx));
        face.weight = self.weight.native();
        let feature = match self.figures {
            FigureStyle::Default => return face,
            FigureStyle::Proportional => "pnum",
            FigureStyle::Tabular => "tnum",
        };
        face.features = FontFeatures(std::sync::Arc::new(vec![(feature.into(), 1)]));
        face
    }

    fn color(self, cx: &App) -> gpui::Hsla {
        let c = &cx.theme().colors;
        match self.state {
            TextState::Error => c.danger,
            TextState::Disabled => c.fg_muted,
            TextState::Selected => c.fg_strong,
            _ => match (self.tone, self.role) {
                (Some(tone), _) => c.tone(tone),
                (None, TextRole::Title | TextRole::Heading) => c.fg_strong,
                (None, TextRole::Caption) => c.fg_alt,
                _ => c.fg,
            },
        }
    }

    fn container(self, cx: &App) -> gpui::Div {
        let (size, height) = self.metrics();
        let c = &cx.theme().colors;
        let mut el = div()
            .min_w_0()
            .font_family(self.family(cx))
            .text_size(px(size))
            .line_height(px(height))
            .font_weight(self.weight.native())
            .text_color(self.color(cx));
        if self.figures != FigureStyle::Default {
            el = el.font_features(self.face(cx).features);
        }
        el = match self.align {
            TypeAlign::Left => el.text_left(),
            TypeAlign::Center => el.w_full().text_center(),
            TypeAlign::Right => el.w_full().text_right(),
        };
        el = match self.fit {
            TextFit::Wrap => el,
            TextFit::End => el.w_full().truncate(),
            TextFit::Middle => el
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_middle(),
            TextFit::Clamp(n) => el.w_full().line_clamp(n.max(1)).text_ellipsis(),
        };
        match self.state {
            TextState::Normal => el,
            TextState::Focused => el
                .rounded(px(4.))
                .border(px(1.))
                .border_color(c.focus)
                .p(px(5.)),
            TextState::Selected => el.rounded(px(4.)).bg(c.selection).p(px(6.)),
            TextState::Disabled => el.rounded(px(4.)).bg(c.bg_deep).p(px(6.)),
            TextState::Error => el.rounded(px(4.)).bg(c.bg_deep).p(px(6.)),
        }
    }

    pub fn text(self, content: impl Into<String>) -> SableElement {
        SableElement::from_any(Typeset(self, content.into(), false).into_any_element())
    }

    /// A single paragraph. Adjacent spans share baseline, wrapping and punctuation.
    pub fn paragraph(self, spans: Vec<TextSpan>) -> SableElement {
        let spans = spans
            .into_iter()
            .map(|span| (Ink::Text(span.style), span.text))
            .collect();
        SableElement::from_any(Paragraph(self, spans).into_any_element())
    }

    /// A short display label with explicit spacing between graphemes.
    /// Use normal shaping for joining scripts and paragraphs.
    pub fn tracked_label(self, label: &str, gap: f32) -> SableElement {
        let mut row = div()
            .flex()
            .flex_row()
            .items_baseline()
            .gap(px(gap.max(0.)));
        for (i, cluster) in label.graphemes(true).enumerate() {
            row = row.child(Typeset(self, cluster.to_owned(), i != 0));
        }
        SableElement::from_any(row.into_any_element())
    }
}

#[derive(IntoElement)]
struct Typeset(TypeStyle, String, bool);
impl RenderOnce for Typeset {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.0.fit == TextFit::Wrap && has_rtl(&self.1) {
            return Paragraph(self.0, vec![(Ink::Text(SpanStyle::Plain), self.1)])
                .into_any_element();
        }
        // A tab stop can land right after a digit in proportional text.
        // Separate the values by one em and keep the original tab for copy.
        if !self.2 && self.0.role != TextRole::Code && self.1.contains('\t') {
            const GAP: &str = "\u{2003}";
            let tabs = self
                .1
                .match_indices('\t')
                .enumerate()
                .map(|(i, (at, _))| {
                    let start = at + i * (GAP.len() - 1);
                    start..start + GAP.len()
                })
                .collect();
            return selection::row(
                self.0.container(cx),
                StyledText::new(self.1.replace('\t', GAP)),
                self.1.into(),
                selection::RowMap { start: 0, tabs },
                false,
                None,
            )
            .into_any_element();
        }
        selection::styled(self.0.container(cx), StyledText::new(self.1), self.2).into_any_element()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanStyle {
    Plain,
    Emphasis,
    Strong,
    Underline,
    Removed,
    Mark,
    Accent,
    Code,
}

#[derive(Clone, Debug)]
pub struct TextSpan {
    pub text: String,
    pub style: SpanStyle,
}

impl TextSpan {
    pub fn new(style: SpanStyle, text: impl Into<String>) -> Self {
        Self {
            style,
            text: text.into(),
        }
    }
}

/// Text with an address of its own. Enter or a click sends `message`.
#[derive(Clone, Debug)]
pub struct Link<Msg> {
    pub key: String,
    pub text: String,
    pub message: Msg,
    styles: Vec<(SpanStyle, usize)>,
}

impl<Msg> Link<Msg> {
    fn inks(&self, focused: bool) -> Vec<(Ink, String)> {
        let mut rest = self.text.as_str();
        // An app can change the text after the styles were measured on it.
        let plain = (SpanStyle::Plain, usize::MAX);
        let part = |&(style, len): &(SpanStyle, usize)| {
            let (part, after) = rest.split_at(rest.floor_char_boundary(len));
            rest = after;
            (Ink::Link { style, focused }, part.to_owned())
        };
        let parts = self.styles.iter().chain([&plain]).map(part);
        parts.filter(|(_, part)| !part.is_empty()).collect()
    }
}

/// A piece of a paragraph that has links in it.
#[derive(Clone, Debug)]
pub enum ParagraphSpan<Msg> {
    Text(TextSpan),
    Link(Link<Msg>),
}

impl<Msg> ParagraphSpan<Msg> {
    /// The key has to be unique in its paragraph.
    pub fn link(key: impl Into<String>, text: impl Into<String>, message: Msg) -> Self {
        Self::link_spans(key, vec![TextSpan::new(SpanStyle::Plain, text)], message)
    }

    /// One link whose words differ in style, such as a search match inside
    /// it. It stays underlined and in one piece for focus, clicks and copies.
    pub fn link_spans(key: impl Into<String>, spans: Vec<TextSpan>, message: Msg) -> Self {
        Self::Link(Link {
            key: key.into(),
            text: spans.iter().map(|span| span.text.as_str()).collect(),
            message,
            styles: (spans.iter().map(|span| (span.style, span.text.len()))).collect(),
        })
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Text(span) => &span.text,
            Self::Link(link) => &link.text,
        }
    }
}

impl<Msg> From<TextSpan> for ParagraphSpan<Msg> {
    fn from(span: TextSpan) -> Self {
        Self::Text(span)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ink {
    Text(SpanStyle),
    Link { style: SpanStyle, focused: bool },
}

pub(crate) fn inline_code_fill(colors: &crate::theme::ThemeColors) -> gpui::Hsla {
    colors.bg_sunken.alpha(0.55)
}

#[derive(IntoElement)]
struct Paragraph(TypeStyle, Vec<(Ink, String)>);

impl Paragraph {
    fn runs(&self, cx: &App) -> (String, Vec<TextRun>) {
        let c = &cx.theme().colors;
        let mut text = String::new();
        let mut runs = Vec::new();
        for (ink, span) in &self.1 {
            text.push_str(span);
            let face = self.0.face(cx);
            let mut run = TextRun {
                len: span.len(),
                font: face,
                color: self.0.color(cx),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let underline = Some(gpui::UnderlineStyle {
                thickness: stroke(1.),
                color: None,
                wavy: false,
            });
            let (Ink::Text(style) | Ink::Link { style, .. }) = *ink;
            match style {
                SpanStyle::Plain => {}
                SpanStyle::Emphasis => run.font.style = gpui::FontStyle::Italic,
                SpanStyle::Strong => run.font.weight = FontWeight::BOLD,
                SpanStyle::Code => {
                    run.font.family = cx.theme().metrics.font_mono.clone();
                    run.color = c.secondary;
                    run.background_color = Some(inline_code_fill(c));
                }
                SpanStyle::Accent => {
                    run.color = c.link;
                    run.font.weight = FontWeight::BOLD;
                }
                SpanStyle::Mark => {
                    run.color = c.mark_fg;
                    run.background_color = Some(c.mark);
                }
                SpanStyle::Removed => {
                    run.strikethrough = Some(gpui::StrikethroughStyle {
                        thickness: stroke(1.),
                        color: None,
                    })
                }
                SpanStyle::Underline => run.underline = underline,
            }
            if let Ink::Link { focused, .. } = *ink {
                run.underline = underline;
                if style != SpanStyle::Mark {
                    run.color = if focused { c.fg_strong } else { c.link };
                }
            }
            runs.push(run);
        }
        (text, runs)
    }
}

impl RenderOnce for Paragraph {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (text, runs) = self.runs(cx);
        if self.0.fit == TextFit::Wrap && has_rtl(&text) {
            return WrappedBlock::logical(text, runs, self.0).into_any_element();
        }
        let text = StyledText::new(text);
        selection::rich(self.0.container(cx), text.layout().clone(), &runs, cx)
            .child(text.with_runs(runs))
            .into_any_element()
    }
}

#[derive(IntoElement)]
struct Baseline(Vec<(TypeStyle, String)>);
impl RenderOnce for Baseline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let positions: Vec<_> = self
            .0
            .iter()
            .map(|(style, text)| {
                let line = style.shape(text, window, cx);
                (px(style.metrics().1) + line.ascent - line.descent) / 2.
            })
            .collect();
        let baseline = positions.iter().copied().fold(px(0.), |a, b| a.max(b));
        let mut row = div().flex().flex_row().items_start().gap(px(8.)).min_w_0();
        for ((style, text), offset) in self.0.into_iter().zip(positions) {
            row = row.child(div().pt(baseline - offset).child(style.text(text).0));
        }
        row
    }
}

impl SableElement {
    /// Align the first baselines of mixed sizes using each font's ascent and descent.
    pub fn baseline(children: Vec<(TypeStyle, &str)>) -> Self {
        let runs = children
            .into_iter()
            .map(|(style, s)| (style, s.to_owned()))
            .collect();
        Self::from_any(Baseline(runs).into_any_element())
    }

    /// Reserve an equal column width across aligned rows.
    pub fn column(width: f32, child: Self) -> Self {
        Self::from_any(
            div()
                .w(px(width.max(0.)))
                .flex_shrink_0()
                .child(child.0)
                .into_any_element(),
        )
    }
}

impl<Msg: Clone + 'static> UiFrame<'_, Msg> {
    pub fn type_family(&self, role: TextRole) -> String {
        self.env.as_ref().map_or_else(String::new, |env| {
            TypeStyle::new(role).family(env.app_cx).to_string()
        })
    }

    /// A paragraph whose links take focus themselves, as `<id>:<key>`. Enter or
    /// a click follows one and `yy` copies its text. The paragraph around them
    /// is plain text to drag over or read in text mode.
    pub fn link_paragraph(
        &mut self,
        id: &str,
        style: TypeStyle,
        spans: Vec<ParagraphSpan<Msg>>,
    ) -> SableElement {
        self.link_text(id, style, spans, None)
    }

    /// A compact text action with a stable ID and an independent yank payload.
    pub fn inline_action(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        style: TypeStyle,
        yank: YankPayload,
        message: Msg,
    ) -> SableElement {
        let id = id.into();
        self.link_text(
            &id,
            style,
            vec![ParagraphSpan::link("", label, message)],
            Some(yank),
        )
    }

    fn link_text(
        &mut self,
        id: &str,
        style: TypeStyle,
        spans: Vec<ParagraphSpan<Msg>>,
        inline_yank: Option<YankPayload>,
    ) -> SableElement {
        let paragraph: Rc<str> = id.into();
        let mut inks = Vec::new();
        let mut links = Vec::new();
        let mut at = 0;
        for span in spans {
            let text = span.text().to_owned();
            let bytes = at..at + text.len();
            at = bytes.end;
            match span {
                ParagraphSpan::Text(span) => inks.push((Ink::Text(span.style), text)),
                ParagraphSpan::Link(link) => {
                    let id = if inline_yank.is_some() {
                        paragraph.to_string()
                    } else {
                        format!("{paragraph}:{}", link.key)
                    };
                    let mut ctrl = self.blank_control(
                        ControlId::new(&id),
                        link.text.clone(),
                        link.text.to_lowercase(),
                        YankSpec::payload(
                            inline_yank
                                .clone()
                                .unwrap_or_else(|| YankPayload::inline(&link.text)),
                        ),
                        TargetKind::Action,
                        Some(link.message.clone()),
                    );
                    ctrl.paragraph = Some(paragraph.clone());
                    if self.emit_control(ctrl).is_none() {
                        return SableElement::text(format!("[FRAME-ERR: {id}]"));
                    }
                    let focused = self.env.as_ref().is_some_and(|env| env.focused_id == id);
                    inks.extend(link.inks(focused));
                    links.push(PlacedLink {
                        hit: self.is_hit(&link.text),
                        id,
                        bytes,
                        focused,
                        message: link.message,
                    });
                }
            }
        }
        let text = Paragraph(style, inks);
        let Some(env) = &self.env else {
            return SableElement::from_any(text.into_any_element());
        };
        SableElement::from_any(
            LinkText {
                id: paragraph,
                inline: inline_yank.is_some(),
                paragraph: text,
                links,
                book: env.bounds_book.clone(),
                clip: self.active_clip.clone(),
                dispatch: env.dispatcher.clone(),
                set_focus: env.set_focus.clone(),
            }
            .into_any_element(),
        )
    }
}

#[derive(Clone)]
struct PlacedLink<Msg> {
    id: String,
    bytes: Range<usize>,
    focused: bool,
    hit: bool,
    message: Msg,
}

#[derive(IntoElement)]
struct LinkText<Msg: Clone + 'static> {
    id: Rc<str>,
    paragraph: Paragraph,
    inline: bool,
    links: Vec<PlacedLink<Msg>>,
    book: BoundsBook,
    clip: Option<String>,
    dispatch: MsgDispatcher<Msg>,
    set_focus: FocusSetter,
}

impl<Msg: Clone + 'static> RenderOnce for LinkText<Msg> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::cell::Cell;
        let (plain, runs) = self.paragraph.runs(cx);
        let rich = StyledText::new(plain);
        let layout = rich.layout().clone();
        let container = selection::rich(self.paragraph.0.container(cx), layout.clone(), &runs, cx);
        let rich = rich.with_runs(runs);
        let pressed = window.use_keyed_state(
            SharedString::from(format!("drag:{}", self.id)),
            cx,
            |_, _| Cell::new(None::<usize>),
        );
        let at = {
            let layout = layout.clone();
            move |p| layout.index_for_position(p).unwrap_or_else(|i| i)
        };
        let ranges = self.links.iter().map(|link| link.bytes.clone()).collect();
        let targets: Vec<_> = self
            .links
            .iter()
            .map(|link| (link.id.clone(), link.message.clone()))
            .collect();
        let (dispatch, set_focus) = (self.dispatch, self.set_focus);
        let (down, down_at) = (pressed.clone(), at.clone());
        let interactive = InteractiveText::new(
            SharedString::from(format!("links:{}", self.id)),
            rich,
        )
        .on_click(ranges, move |index, window, cx| {
            // A drag inside a link selects its text without following it.
            if pressed.read(cx).get() == Some(at(window.mouse_position()))
                && let Some((id, message)) = targets.get(index)
            {
                set_focus(id.clone(), cx);
                dispatch(message.clone(), window, cx);
            }
        });
        let colors = &cx.theme().colors;
        let (ring, fill, found) = (
            colors.focus,
            crate::target::focus_fill(colors),
            colors.warning.alpha(0.20),
        );
        let (links, book, clip) = (self.links, self.book, self.clip);
        let marks = gpui::canvas(
            move |_, window, _| {
                let align = window.text_style().text_align;
                let mask = window.content_mask().bounds;
                links
                    .into_iter()
                    .map(|link| {
                        let lines = selection::line_boxes(&layout, align, link.bytes);
                        book.record_lines(&link.id, &lines, clip.as_deref(), mask);
                        (link.focused, link.hit, lines)
                    })
                    .collect::<Vec<_>>()
            },
            move |_, marks, window, _| {
                for (focused, hit, lines) in marks {
                    let (background, border) = match (focused, hit) {
                        (true, _) => (fill, ring),
                        (false, true) => (found, gpui::transparent_black()),
                        (false, false) => continue,
                    };
                    for line in lines {
                        let bounds = Bounds::new(
                            gpui::point(px(line.x - 2.), px(line.y)),
                            gpui::size(px(line.w + 4.), px(line.h)),
                        );
                        window.paint_quad(gpui::quad(
                            bounds,
                            px(3.),
                            background,
                            px(1.),
                            border,
                            gpui::BorderStyle::default(),
                        ));
                    }
                }
            },
        )
        .absolute()
        .inset_0();
        let container = if self.inline {
            container.flex_shrink_0().whitespace_nowrap()
        } else {
            container.w_full()
        };
        container
            .relative()
            .id(SharedString::from(format!("paragraph:{}", self.id)))
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                down.read(cx).set(Some(down_at(ev.position)));
            })
            .child(interactive)
            .child(marks)
    }
}

fn has_rtl(text: &str) -> bool {
    use unicode_bidi::{BidiClass, bidi_class};
    !text.is_ascii()
        && text
            .chars()
            .any(|ch| matches!(bidi_class(ch), BidiClass::AL | BidiClass::R))
}

// GPUI wraps shaped glyphs in visual order. For a mixed-direction paragraph,
// choose break opportunities in logical order first, then shape each line.
pub(crate) fn logical_lines(text: &str, fits: impl Fn(Range<usize>) -> bool) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut base = 0;
    for paragraph in text.split('\n') {
        let mut start = base;
        let mut last = base;
        for (end, _) in unicode_linebreak::linebreaks(paragraph) {
            let end = base + end;
            if fits(start..end) {
                last = end;
                continue;
            }
            if last > start {
                lines.push(start..last);
                start = last;
            }
            if !fits(start..end) {
                let word = start;
                let mut previous = word;
                for (i, cluster) in text[word..end].grapheme_indices(true) {
                    let next = word + i + cluster.len();
                    if previous > start && !fits(start..next) {
                        lines.push(start..previous);
                        start = previous;
                    }
                    previous = next;
                }
            }
            last = end;
        }
        lines.push(start..last);
        base += paragraph.len() + 1;
    }
    lines
}

fn slice_runs(runs: &[TextRun], range: &Range<usize>) -> Vec<TextRun> {
    let mut at = 0;
    let mut result = Vec::new();
    for run in runs {
        let end = at + run.len;
        let len = end.min(range.end).saturating_sub(at.max(range.start));
        if len != 0 {
            result.push(TextRun { len, ..run.clone() });
        }
        at = end;
        if at >= range.end {
            break;
        }
    }
    result
}

#[derive(Clone)]
enum Wrapping {
    Source(Rc<source::Layout>),
    Logical(Rc<[TextRun]>),
}

// Measure synchronously. A one-frame estimate would clamp a restored scroll position
// to the height of an unwrapped block while remounting a view.
#[derive(Clone)]
struct WrappedBlock {
    text: SharedString,
    method: Wrapping,
    style: TypeStyle,
}

impl WrappedBlock {
    fn logical(text: String, runs: Vec<TextRun>, style: TypeStyle) -> gpui::Div {
        div().w_full().min_w_0().child(Self {
            text: text.into(),
            style,
            method: Wrapping::Logical(runs.into()),
        })
    }

    fn ranges(&self, width: Pixels, window: &Window, runs: &[TextRun]) -> Vec<Range<usize>> {
        let size = px(self.style.metrics().0);
        logical_lines(&self.text, |range| {
            window
                .text_system()
                .shape_line(
                    self.text[range.clone()].to_owned().into(),
                    size,
                    &slice_runs(runs, &range),
                    None,
                )
                .width()
                <= width
        })
    }

    fn column(&self, width: Pixels, window: &Window, cx: &App) -> gpui::Div {
        let runs = match &self.method {
            Wrapping::Source(layout) => {
                return layout.column(&self.text, width, cx);
            }
            Wrapping::Logical(runs) => runs,
        };
        let height = px(self.style.metrics().1);
        let mut column = self
            .style
            .container(cx)
            .w_full()
            .whitespace_nowrap()
            .flex()
            .flex_col();
        let mut continues = false;
        for range in self.ranges(width, window, runs) {
            let line = StyledText::new(self.text[range.clone()].to_owned())
                .with_runs(slice_runs(runs, &range));
            column = column.child(selection::row(
                div().w_full().h(height).flex_shrink_0(),
                line,
                self.text.clone(),
                selection::RowMap {
                    start: range.start,
                    ..Default::default()
                },
                continues,
                None,
            ));
            continues |= !range.is_empty();
        }
        column
    }
}

impl Element for WrappedBlock {
    type RequestLayoutState = ();
    type PrepaintState = AnyElement;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let block = self.clone();
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let (size, height) = block.style.metrics();
                let width = known.width.unwrap_or_else(|| match available.width {
                    AvailableSpace::Definite(width) => width,
                    AvailableSpace::MinContent => px(size),
                    AvailableSpace::MaxContent => px(size * block.text.width() as f32 + 2.),
                });
                let block_height = match &block.method {
                    Wrapping::Source(layout) => layout.height(&block.text, width),
                    Wrapping::Logical(runs) => {
                        px(height * block.ranges(width, window, runs).len() as f32)
                    }
                };
                gpui::size(width, block_height)
            });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let mut child = self
            .column(bounds.size.width, window, cx)
            .into_any_element();
        child.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
        child.prepaint_at(bounds.origin, window, cx);
        child
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        child: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_keeps_logical_order_and_whole_clusters() {
        for sample in [
            "القطار IC 108 إلى بازل يغادر من الرصيف ٨ الساعة 07:18",
            "רכבת IC 108 לבזל יוצאת מרציף 8 בשעה 07:18",
            "क्षि 👩🏽‍💻 🇨🇭 e\u{301} 🏳️‍🌈",
            "京都駅から東京駅までの新幹線",
            "👩🏽‍💻a\u{301}z\nไทย\n\n🇨🇭",
        ] {
            for width in 1..=40 {
                let ranges = logical_lines(sample, |r| sample[r].graphemes(true).count() <= width);
                let fragments: Vec<_> = ranges.iter().map(|r| &sample[r.clone()]).collect();
                assert_eq!(fragments.concat(), sample.replace('\n', ""));
                for range in ranges {
                    assert!(sample[range.clone()].graphemes(true).count() <= width);
                    let mut edges = sample.grapheme_indices(true).map(|(i, _)| i);
                    assert!(edges.any(|i| i == range.start));
                }
            }
        }
        let s = "IC\u{a0}108 42\u{a0}km";
        let lines = logical_lines(s, |r| s[r].graphemes(true).count() <= 7);
        assert_eq!(
            lines.iter().map(|r| &s[r.clone()]).collect::<Vec<_>>(),
            ["IC\u{a0}108 ", "42\u{a0}km"]
        );
    }

    fn luminance(color: gpui::Hsla) -> f32 {
        let rgb = color.to_rgb();
        let linear = |x: f32| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
    }

    #[test]
    fn a_match_in_a_link_is_marked_and_the_link_stays_underlined() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            crate::theme::init(cx);
            let words = [(SpanStyle::Plain, "the "), (SpanStyle::Mark, "reason")];
            let spans = words.map(|(style, text)| TextSpan::new(style, text));
            let ParagraphSpan::Link(link) = ParagraphSpan::link_spans("why", spans.into(), ())
            else {
                unreachable!()
            };
            for focused in [false, true] {
                let paragraph = Paragraph(TypeStyle::new(TextRole::Body), link.inks(focused));
                let (text, runs) = paragraph.runs(cx);
                assert_eq!(text, "the reason");
                assert_eq!(runs.iter().map(|run| run.len).collect::<Vec<_>>(), [4, 6]);
                assert!(runs.iter().all(|run| run.underline.is_some()));
                let mark = cx.theme().colors.mark;
                assert_eq!(runs[0].background_color, None);
                assert_eq!(runs[1].background_color, Some(mark));
            }
        });
    }

    #[test]
    fn a_link_shows_a_text_that_was_changed_afterwards() {
        let spans = || {
            let marked = TextSpan::new(SpanStyle::Mark, "café");
            vec![TextSpan::new(SpanStyle::Plain, "the "), marked]
        };
        for text in ["", "th", "the caf\u{e9}", "日本", "the café is open"] {
            let ParagraphSpan::Link(mut link) = ParagraphSpan::link_spans("a", spans(), ()) else {
                unreachable!()
            };
            link.text = text.to_owned();
            let shown: String = link.inks(false).into_iter().map(|(_, part)| part).collect();
            assert_eq!(shown, text);
        }
    }

    #[test]
    fn specimen_contrast_includes_the_focus_fill() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            crate::theme::init(cx);
            for theme in ["nebula-dark", "nebula-light"] {
                assert!(cx.select_theme(theme));
                let c = &cx.theme().colors;
                let check = |fg, bg| {
                    let (a, b) = (luminance(fg), luminance(bg));
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(ratio >= 4.5, "{theme} {fg:?} on {bg:?} measured {ratio}");
                };
                check(c.fg_on_accent, c.accent);
                use syntax::Ink as Syntax;
                let marked = c.bg_deep.blend(c.accent.alpha(0.1));
                for ink in [
                    Syntax::Text,
                    Syntax::Key,
                    Syntax::String,
                    Syntax::Number,
                    Syntax::Literal,
                    Syntax::Meta,
                    Syntax::Addition,
                    Syntax::Removal,
                ] {
                    let fg = ink.color(c);
                    check(fg, c.bg_deep);
                    check(fg, marked);
                    if matches!(ink, Syntax::Addition | Syntax::Removal) {
                        let diff = c.bg_deep.blend(fg.alpha(0.1));
                        check(fg, diff);
                        check(c.fg_muted, diff);
                    }
                }
                let style = TypeStyle::new(TextRole::Body);
                for (state, bg) in [
                    (TextState::Normal, c.bg),
                    (TextState::Focused, c.bg),
                    (TextState::Selected, c.selection),
                    (TextState::Disabled, c.bg_deep),
                    (TextState::Error, c.bg_deep),
                ] {
                    check(TypeStyle { state, ..style }.color(cx), bg);
                }
                check(TypeStyle::new(TextRole::Caption).color(cx), c.surface);
                let quiet = TypeStyle {
                    tone: Some(sable_core::yank::SableTone::Neutral),
                    ..TypeStyle::new(TextRole::Title)
                };
                assert_eq!(quiet.color(cx), c.fg_muted);
                for focused in [false, true] {
                    let paragraph = Paragraph(
                        style,
                        [
                            Ink::Link {
                                style: SpanStyle::Plain,
                                focused,
                            },
                            Ink::Link {
                                style: SpanStyle::Code,
                                focused,
                            },
                            Ink::Text(SpanStyle::Mark),
                            Ink::Text(SpanStyle::Code),
                            Ink::Text(SpanStyle::Plain),
                        ]
                        .map(|ink| (ink, "a".into()))
                        .into(),
                    );
                    let surface = if focused {
                        c.surface.blend(crate::target::focus_fill(c))
                    } else {
                        c.surface
                    };
                    for run in paragraph.runs(cx).1 {
                        check(
                            run.color,
                            run.background_color.map_or(surface, |bg| surface.blend(bg)),
                        );
                    }
                }
            }
        });
    }

    #[test]
    fn inline_code_uses_secondary_ink_and_subtle_fill_in_both_themes() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            crate::theme::init(cx);
            for theme in ["nebula-dark", "nebula-light"] {
                assert!(cx.select_theme(theme));
                let c = &cx.theme().colors;
                let mono = cx.theme().metrics.font_mono.clone();
                let subtle = inline_code_fill(c);
                assert_ne!(
                    subtle, c.bg_deep,
                    "{theme}: inline code must not use harsh bg_deep fill"
                );
                let style = TypeStyle {
                    fit: TextFit::Wrap,
                    ..TypeStyle::new(TextRole::Body)
                };
                let paragraph = Paragraph(
                    style,
                    vec![
                        (Ink::Text(SpanStyle::Plain), "Run ".into()),
                        (Ink::Text(SpanStyle::Code), "cargo test".into()),
                        (Ink::Text(SpanStyle::Plain), " then inspect ".into()),
                        (Ink::Text(SpanStyle::Code), "幅の広いコード".into()),
                    ],
                );
                let (_, runs) = paragraph.runs(cx);
                let code_runs: Vec<_> = runs
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i == 1 || *i == 3)
                    .map(|(_, r)| r)
                    .collect();
                assert_eq!(code_runs.len(), 2);
                for run in code_runs {
                    assert_eq!(run.font.family, mono, "{theme}: inline code must be mono");
                    assert_eq!(
                        run.color, c.secondary,
                        "{theme}: inline code must use secondary ink"
                    );
                    assert_eq!(
                        run.background_color,
                        Some(subtle),
                        "{theme}: inline code must use subtle fill"
                    );
                    for base in [
                        c.bg,
                        c.bg_sunken,
                        c.surface,
                        c.surface.blend(crate::target::focus_fill(c)),
                    ] {
                        let rendered_bg = base.blend(subtle);
                        let (a, b) = (luminance(run.color), luminance(rendered_bg));
                        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                        assert!(
                            ratio >= 4.5,
                            "{theme}: secondary on subtle fill over {base:?} measured {ratio}"
                        );
                    }
                }
            }
        });
    }
}

#[derive(IntoElement)]
struct FontReport(TypeStyle, String);
impl RenderOnce for FontReport {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let family = self.0.family(cx);
        let face = self.0.face(cx);
        let primary = cx.text_system().resolve_font(&face);
        let line = self.0.shape(&self.1, window, cx);
        let mut other = Vec::new();
        let mut missing = 0;
        for run in &line.runs {
            if run.font_id != primary {
                let label = cx.text_system().get_font_for_id(run.font_id).map_or_else(
                    || format!("face #{}", run.font_id.0),
                    |f| f.family.to_string(),
                );
                if !other.contains(&label) {
                    other.push(label);
                }
            }
            missing += run.glyphs.iter().filter(|glyph| glyph.id.0 == 0).count();
        }
        let fallback = if other.is_empty() {
            "none".to_owned()
        } else {
            other.join(", ")
        };
        let mut report =
            format!("Requested {family}   ·   Fallback {fallback}   ·   Missing glyphs {missing}");
        if self.0.role == TextRole::Code {
            let width = |text| logical(self.0.shape(text, window, cx).width());
            report.push_str(&format!(
                "   ·   iiii {:.1} px   /   WWWW {:.1} px",
                width("iiii"),
                width("WWWW")
            ));
        }
        selection::plain(TypeStyle::new(TextRole::Caption).container(cx), report)
    }
}

impl TypeStyle {
    fn shape(self, sample: &str, window: &Window, cx: &App) -> gpui::ShapedLine {
        let text = sample.replace(['\r', '\n'], " ");
        let run = TextRun {
            len: text.len(),
            font: self.face(cx),
            color: self.color(cx),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text.into(), px(self.metrics().0), &[run], None)
    }

    /// Inspect the faces used by the shaper, including unnamed per-glyph fallback.
    pub fn font_report(self, sample: &str) -> SableElement {
        SableElement::from_any(FontReport(self, sample.into()).into_any_element())
    }
}
