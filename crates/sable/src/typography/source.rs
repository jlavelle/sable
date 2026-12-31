//! Numbered code, diffs and plain source share layout, copy and panning.
use super::syntax::{Ink, Token};
use super::*;
use crate::scroll_bar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceView {
    Wrap,
    Pan(usize),
}

/// Soft wraps start at the text margin. Only source bytes supply indentation.
type Rows = Vec<(String, selection::RowMap)>;

fn line_ranges(source: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0;
    source
        .split_inclusive('\n')
        .chain(source.is_empty().then_some(""))
        .map(move |raw| {
            let text = raw
                .strip_suffix("\r\n")
                .or_else(|| raw.strip_suffix('\n'))
                .unwrap_or(raw);
            let range = start..start + text.len();
            start += raw.len();
            range
        })
}

fn source_rows(source: &str, cells: usize) -> Rows {
    let cells = cells.max(8);
    let mut lines = Vec::new();
    for range in line_ranges(source) {
        let base = range.start;
        let line = &source[range];
        let mut rendered = String::new();
        let mut map = selection::RowMap {
            start: base,
            ..Default::default()
        };
        let mut leading = true;
        let mut col = 0;
        let mut clusters = line.grapheme_indices(true);
        let mut word_start = true;
        while let Some((index, cluster)) = clusters.next() {
            let whitespace = matches!(cluster, " " | "\t");
            let mut width = if cluster == "\t" {
                4 - col % 4
            } else {
                cluster.width()
            };
            // Prefer a break before a token, falling back to graphemes for long tokens.
            let fits_next = !leading && word_start && !whitespace && {
                let token = width
                    + clusters
                        .clone()
                        .take_while(|(_, s)| !matches!(*s, " " | "\t"))
                        .map(|(_, s)| s.width())
                        .sum::<usize>();
                col + token > cells && token <= cells
            };
            if col + width > cells || fits_next {
                if whitespace && !leading {
                    // The skipped separator stays in the backing text. Start a fresh
                    // mapping with the next word, even if the separator was a tab.
                    col = cells;
                    word_start = true;
                    continue;
                }
                if !leading {
                    while rendered.ends_with(' ') {
                        rendered.pop();
                    }
                    map.tabs.retain(|tab| tab.end <= rendered.len());
                }
                lines.push((rendered, map));
                rendered = String::new();
                map = selection::RowMap {
                    start: base + index,
                    tabs: vec![],
                };
                col = 0;
                if cluster == "\t" {
                    width = 4;
                }
            }
            if cluster == "\t" {
                map.tabs.push(rendered.len()..rendered.len() + width);
                rendered.extend(std::iter::repeat_n(' ', width));
            } else {
                rendered.push_str(cluster);
            }
            leading &= whitespace;
            word_start = whitespace;
            col += width;
        }
        lines.push((rendered, map));
    }
    lines
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceOptions {
    pub view: SourceView,
    pub syntax: SourceSyntax,
    pub scale: f32,
    /// Number the logical lines and keep the gutter fixed during horizontal scrolling.
    pub numbered: Option<CodeBlockOptions>,
}

impl Default for SourceOptions {
    fn default() -> Self {
        Self {
            view: SourceView::Wrap,
            syntax: SourceSyntax::Plain,
            scale: 1.,
            numbered: None,
        }
    }
}

/// Source tokenized once for rendering individual logical lines in a virtual list.
/// Line indices are zero-based. Lines wrap and use the usual text selection targets.
/// Line separators belong to the caller when lines are rendered separately.
#[derive(Clone, Debug)]
pub struct SourceDocument {
    source: String,
    lines: Vec<Range<usize>>,
    tokens: Vec<Token>,
}

impl SourceDocument {
    pub fn new(source: impl Into<String>, syntax: SourceSyntax) -> Self {
        let source = source.into();
        let tokens = syntax.tokens(&source);
        let lines = line_ranges(&source).collect();
        Self {
            source,
            lines,
            tokens,
        }
    }

    /// An empty document occupies one blank row.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, index: usize) -> Option<&str> {
        self.lines
            .get(index)
            .map(|range| &self.source[range.clone()])
    }

    /// Render one logical line with the same tokenization as the full source.
    pub fn render_line(&self, index: usize, style: TypeStyle) -> Option<SableElement> {
        let range = self.lines.get(index)?.clone();
        let first = self
            .tokens
            .partition_point(|(token, _)| token.end <= range.start);
        let tokens = self.tokens[first..]
            .iter()
            .take_while(|(token, _)| token.start < range.end)
            .filter_map(|(token, ink)| {
                let start = token.start.max(range.start);
                let end = token.end.min(range.end);
                (start < end).then(|| (start - range.start..end - range.start, *ink))
            })
            .collect();
        Some(SableElement::from_any(
            Source {
                id: "".into(),
                content: self.source[range].to_owned().into(),
                view: SourceView::Wrap,
                numbered: None,
                tokens,
                style,
            }
            .into_any_element(),
        ))
    }
}

struct Panned {
    state: pan::Pan,
    id: SharedString,
    rows: Rows,
    width: Pixels,
}

pub(super) struct Layout {
    pan: Option<Panned>,
    style: TypeStyle,
    advance: f32,
    gutter: f32,
    numbered: Option<CodeBlockOptions>,
    tokens: Vec<Token>,
}

impl Layout {
    // Reserve the track in the first measurement. Adding it on the next
    // frame would push an already revealed target below the viewport.
    fn track_height(&self, width: Pixels) -> Pixels {
        if self
            .pan
            .as_ref()
            .is_some_and(|p| p.width + px(self.gutter) > width + px(0.5))
        {
            px(scroll_bar::SIDEWAYS_HEIGHT)
        } else {
            px(0.)
        }
    }

    pub(super) fn height(&self, source: &str, width: Pixels) -> Pixels {
        let rows = self
            .pan
            .as_ref()
            .map_or_else(|| self.wrap(source, width).len(), |p| p.rows.len());
        px(self.style.metrics().1 * rows as f32) + self.track_height(width)
    }

    fn wrap(&self, source: &str, width: Pixels) -> Rows {
        let columns = ((logical(width) - self.gutter - 2.) / self.advance).floor() as usize;
        source_rows(source, columns)
    }

    fn styled(&self, text: String, map: &selection::RowMap, cx: &App) -> StyledText {
        if text.is_empty() || self.tokens.is_empty() {
            return StyledText::new(text);
        }
        let face = self.style.face(cx);
        let runs = syntax::runs(&self.tokens, map, text.len())
            .into_iter()
            .map(|(len, ink)| TextRun {
                len,
                font: face.clone(),
                color: ink.color(&cx.theme().colors),
                background_color: None,
                underline: None,
                strikethrough: None,
            })
            .collect();
        StyledText::new(text).with_runs(runs)
    }

    pub(super) fn column(&self, source: &SharedString, width: Pixels, cx: &App) -> gpui::Div {
        let colors = &cx.theme().colors;
        let height = px(self.style.metrics().1);
        let mut gutter = div().w(px(self.gutter)).flex_shrink_0().flex().flex_col();
        let mut body = div().w_full().min_w_0().flex().flex_col();
        let horizontal = self.pan.as_ref().map(|p| selection::Horizontal {
            id: p.id.clone(),
            scroll: p.state.handle.clone(),
        });
        let rows = if let Some(p) = &self.pan {
            body = body.flex_shrink_0().min_w(p.width);
            p.rows.clone()
        } else {
            self.wrap(source, width)
        };
        let mut continues = false;
        let mut logical_line = 0usize;
        let mut tint = None;
        for (text, map) in rows {
            let first = map.start == 0 || source.as_bytes()[map.start - 1] == b'\n';
            if first {
                logical_line += 1;
                let index = self.tokens.partition_point(|(r, _)| r.end <= map.start);
                tint = match self.tokens.get(index) {
                    Some((r, ink @ (Ink::Addition | Ink::Removal))) if r.start == map.start => {
                        Some(ink.color(colors).alpha(0.1))
                    }
                    _ => None,
                };
            }
            if let Some(options) = &self.numbered {
                let number = options.first_line.max(1).saturating_add(logical_line - 1);
                let marked = is_line_marked(number, &options.marked_lines);
                let mut label = div()
                    .w_full()
                    .h(height)
                    .flex_shrink_0()
                    .pr(px(self.advance * 1.5))
                    .text_right()
                    .text_color(if marked {
                        colors.accent
                    } else {
                        colors.fg_muted
                    });
                if marked {
                    tint = Some(colors.accent.alpha(0.1));
                }
                if first {
                    label = label.child(if marked {
                        format!("› {number}")
                    } else {
                        number.to_string()
                    });
                }
                if let Some(fill) = tint {
                    label = label.bg(fill);
                }
                gutter = gutter.child(label);
            }
            let mut row = div().w_full().h(height).flex_shrink_0();
            if let Some(fill) = tint {
                row = row.bg(fill);
            }
            let visible = !text.is_empty();
            body = body.child(selection::row(
                row,
                self.styled(text, &map, cx),
                source.clone(),
                map,
                continues,
                horizontal.clone(),
            ));
            continues |= visible;
        }
        let mut root = self
            .style
            .container(cx)
            .w_full()
            .whitespace_nowrap()
            .flex()
            .flex_row();
        if self.numbered.is_some() {
            root = root.child(gutter);
        }
        let mut content = div().flex_1().min_w_0();
        if let Some(p) = &self.pan {
            let code = div()
                .id(SharedString::from(format!("source:{}", p.id)))
                .w_full()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&p.state.handle)
                .child(body);
            let mut column = div().w_full().min_w_0().flex().flex_col().child(code);
            if self.track_height(width) > px(0.) {
                let handle = p.state.handle.clone();
                column = column.child(scroll_bar::ScrollBar::sideways(
                    p.id.clone(),
                    handle,
                    self.advance,
                ));
            }
            content = content.child(column);
        } else {
            content = content.child(body);
        }
        root.child(content)
    }
}

#[derive(IntoElement)]
struct Source {
    id: SharedString,
    content: SharedString,
    view: SourceView,
    numbered: Option<CodeBlockOptions>,
    tokens: Vec<Token>,
    style: TypeStyle,
}

impl RenderOnce for Source {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self.style;
        let size = px(style.metrics().0);
        let face = window.text_system().resolve_font(&style.face(cx));
        let column = window
            .text_system()
            .layout_width(face, size, '0')
            .max(px(1.));
        let advance = logical(column);
        let gutter = self.numbered.as_ref().map_or(0., |options| {
            let digits = code_gutter_digits(options.first_line, self.content.lines().count());
            let marker = if options.marked_lines.is_empty() {
                0.
            } else {
                1.
            };
            advance * (digits as f32 + marker + 1.5)
        });
        let pan = match self.view {
            SourceView::Wrap => None,
            SourceView::Pan(first) => {
                let key = SharedString::from(format!("source:{}", self.id));
                let state = window.use_keyed_state(key, cx, |_, _| pan::Pan::default());
                let pan = state.update(cx, |pan, _| {
                    pan.request(first, column);
                    pan.clone()
                });
                let rows = source_rows(&self.content, usize::MAX);
                let longest = rows.iter().map(|(text, _)| text.width()).max().unwrap_or(0);
                Some(Panned {
                    id: self.id,
                    state: pan,
                    rows,
                    width: px(longest as f32 * advance + 2.),
                })
            }
        };
        let layout = Layout {
            pan,
            style,
            advance,
            gutter,
            numbered: self.numbered,
            tokens: self.tokens,
        };
        div().w_full().overflow_hidden().child(WrappedBlock {
            text: self.content,
            method: Wrapping::Source(Rc::new(layout)),
            style,
        })
    }
}

impl SableElement {
    /// The Pan argument is the first requested column. Wheel scrolling also works.
    pub fn source(id: &str, content: impl Into<String>, view: SourceView, scale: f32) -> Self {
        Self::source_with_options(
            id,
            content,
            SourceOptions {
                view,
                scale,
                ..Default::default()
            },
        )
    }

    /// Render source without a surrounding panel. Use `SurfaceRole::Deep` for a code surface.
    /// Copy preserves the original line breaks and omits the gutter.
    pub fn source_with_options(
        id: &str,
        content: impl Into<String>,
        mut options: SourceOptions,
    ) -> Self {
        let title = options.numbered.as_mut().and_then(|n| n.title.take());
        let content = content.into();
        let body = Self::from_any(
            Source {
                id: id.to_owned().into(),
                tokens: options.syntax.tokens(&content),
                content: content.into(),
                numbered: options.numbered,
                view: options.view,
                style: TypeStyle {
                    scale: options.scale,
                    ..TypeStyle::new(TextRole::Code)
                },
            }
            .into_any_element(),
        );
        match title {
            Some(title) => {
                Self::spaced_stack(6., vec![Self::typeset(TextRole::Caption, title), body])
            }
            None => body,
        }
    }

    pub fn diff(patch: &str) -> Self {
        let options = SourceOptions {
            syntax: SourceSyntax::Diff,
            scale: 11. / 14.,
            ..Default::default()
        };
        Self::surface(
            SurfaceRole::Deep,
            Self::padded(Self::source_with_options("diff", patch, options)),
        )
    }

    pub fn code_block(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::code_block_with_options(id, content, CodeBlockOptions::default())
    }

    pub fn code_block_titled(title: impl Into<String>, content: impl Into<String>) -> Self {
        Self::code_block_with_options("code", content, CodeBlockOptions::new().title(title))
    }

    pub fn code_block_with_options(
        id: impl Into<String>,
        content: impl Into<String>,
        options: CodeBlockOptions,
    ) -> Self {
        let opts = SourceOptions {
            scale: 11. / 14.,
            numbered: Some(options),
            ..Default::default()
        };
        Self::surface(
            SurfaceRole::Deep,
            Self::padded(Self::source_with_options(&id.into(), content, opts)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_and_selection_agree_after_tab_expansion_and_soft_breaks() {
        let source =
            "{\r\n\t\"駅\":\t\"e\u{301} 👩🏽‍💻 Basel SBB\",\r\n\t\"count\":\t-42,\t\"ok\":true\r\n}\n";
        let tokens = SourceSyntax::Json.tokens(source);
        for cells in 8..=48 {
            let mut seen = String::new();
            for (text, map) in source_rows(source, cells) {
                let mut start = 0;
                for (len, ink) in syntax::runs(&tokens, &map, text.len()) {
                    let run = &text[start..start + len];
                    for (i, g) in run.grapheme_indices(true) {
                        let pos = start + i;
                        let range = map.source_range(pos..pos + g.len());
                        let raw = &source[range.clone()];
                        if raw == "\t" {
                            assert_eq!(g, " ");
                        } else {
                            assert_eq!(g, raw);
                            if !g.trim().is_empty() {
                                seen.push_str(g);
                            }
                        }
                        let expected = tokens
                            .iter()
                            .find(|(r, _)| r.contains(&range.start))
                            .map_or(Ink::Text, |(_, style)| *style);
                        assert_eq!(ink, expected, "{cells} columns, {text:?}, {g:?}");
                    }
                    start += len;
                }
                assert_eq!(start, text.len());
            }
            assert_eq!(seen, source.split_whitespace().collect::<String>());
        }
    }

    #[test]
    fn document_keeps_multiline_tokens_and_original_lines() {
        let doc = SourceDocument::new("let x = \"one\ntwo\";\r\nlast", SourceSyntax::Rust);
        assert_eq!(doc.line_count(), 3);
        let empty = SourceDocument::new("", SourceSyntax::Plain);
        assert_eq!(empty.line_count(), 1);
        assert_eq!(empty.line(0), Some(""));
        assert_eq!(source_rows("", 8).len(), 1);
        assert_eq!(doc.line(1), Some("two\";"));
        assert!(doc.render_line(1, TypeStyle::new(TextRole::Code)).is_some());
        assert!(doc.render_line(3, TypeStyle::new(TextRole::Code)).is_none());
        let start = doc.lines[1].start;
        assert!(
            doc.tokens
                .iter()
                .any(|(range, ink)| range.contains(&start) && *ink == Ink::String)
        );
    }

    #[test]
    fn soft_wrap_adds_no_indentation_and_preserves_clusters() {
        let wrap_source = |s: &str, width| {
            source_rows(s, width)
                .into_iter()
                .map(|(text, _)| text)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(wrap_source("    a12345678\nx", 10), "    a12345\n678\nx");
        assert_eq!(
            wrap_source("let total = minutes % 1440;", 25),
            "let total = minutes %\n1440;"
        );
        assert_eq!(wrap_source("    let next = 42;", 12), "    let next\n= 42;");
        assert_eq!(wrap_source("        line", 8), "        \nline");
        assert_eq!(wrap_source("abcdefg\tx", 9), "abcdefg x");
        assert_eq!(wrap_source("abcdefgh👩🏽‍💻", 8), "abcdefgh\n👩🏽‍💻");
    }
}
