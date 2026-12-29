//! Associate native layouts with their pane and scroll handles at prepaint.
use super::{Document, distance};
use crate::scale::{logical, px};
use crate::{target::BoundsBook, theme::ThemeExt as _};
use gpui::{
    App, DecorationRun, Div, GlobalElementId, ParentElement, ScrollHandle, SharedString, Styled,
    StyledText, TextAlign, TextLayout, Window, canvas, point, prelude::FluentBuilder as _,
};
use sable_core::{core::Rect2D, shell::PaneId};
use std::{cell::RefCell, ops::Range, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct TextBook(Rc<RefCell<BookState>>);

#[derive(Default)]
struct BookState {
    parts: Vec<Fragment>,
    cards: Vec<(PaneId, Rect2D)>,
    bars: Vec<SidewaysBar>,
    focused_bar: Option<SharedString>,
    #[cfg(any(test, feature = "testkit"))]
    regions: std::collections::HashMap<String, Range<usize>>,
    // Paint, invariant checks and the next key can share a measured document.
    current: Option<(PaneId, Rc<Document>)>,
}

// A soft row has its own GPUI layout, but still points into a single source
// block. Only expanded tabs need special handling.
#[derive(Clone, Default)]
pub(crate) struct RowMap {
    pub start: usize,
    pub tabs: Vec<Range<usize>>,
}

impl RowMap {
    pub(crate) fn source_range(&self, rendered: Range<usize>) -> Range<usize> {
        let mut extra = 0;
        for tab in &self.tabs {
            if tab.contains(&rendered.start) {
                let i = self.start + tab.start - extra;
                return i..i + 1;
            }
            if tab.start > rendered.start {
                break;
            }
            extra += tab.len() - 1;
        }
        self.start + rendered.start - extra..self.start + rendered.end - extra
    }
}

#[derive(Clone)]
pub(crate) struct Horizontal {
    pub id: SharedString,
    pub scroll: ScrollHandle,
}

/// A bar painted under a source that is wider than its place.
#[derive(Clone)]
pub(crate) struct SidewaysBar {
    pub id: SharedString,
    pub pane: PaneId,
    /// The scroll area around it.
    pub area: Option<Rc<str>>,
    scroll: ScrollHandle,
    advance: f32,
}

pub(crate) fn sideways_target(id: &str) -> String {
    format!("scroll-x:{id}")
}

/// Record a bar where it was laid out. Returns whether it has the focus.
pub(crate) fn sideways_bar(
    id: &SharedString,
    scroll: &ScrollHandle,
    advance: f32,
    bounds: gpui::Bounds<gpui::Pixels>,
    window: &mut Window,
) -> bool {
    let mask = window.content_mask().bounds;
    let mut focused = false;
    with_scopes(window, |stack| {
        let Some(scope) = stack.last() else { return };
        let clip = scope.area.as_deref().map(crate::framework::content_clip_id);
        let target = sideways_target(id);
        scope
            .book
            .record_masked(&target, bounds, clip.as_deref(), mask);
        let mut book = scope.book.text.0.borrow_mut();
        focused = book.focused_bar.as_ref() == Some(id);
        book.bars.push(SidewaysBar {
            id: id.clone(),
            pane: scope.pane,
            area: scope.area.clone(),
            scroll: scroll.clone(),
            advance,
        });
    });
    focused
}

#[derive(Clone, Default)]
pub(super) struct Mapping {
    pub(super) row: Option<(SharedString, RowMap)>,
    pub(super) ink: Rc<[DecorationRun]>,
    pub(super) pan: Option<Horizontal>,
}

pub(super) struct Fragment {
    pub(super) layout: TextLayout,
    pub(super) align: TextAlign,
    pub(super) clip: Rect2D,
    pane: PaneId,
    pub(super) area: Option<Rc<str>>,
    pub(super) region: Option<Rc<str>>,
    pub(super) row: Option<Rc<str>>,
    pub(super) scroll: Option<ScrollHandle>,
    pub(super) continues: bool,
    pub(super) draggable: bool,
    pub(super) mapping: Mapping,
}

struct Scope {
    book: BoundsBook,
    pane: PaneId,
    area: Option<Rc<str>>,
    scroll: Option<ScrollHandle>,
}

#[derive(Default)]
struct Scopes(Vec<Scope>);

// Prepaint visits a pane's children in order. Scope the recorder to this
// window and subtree, including nested scroll areas. The elements keep their
// own layout and never need a control ID or a separate hitbox.
fn with_scopes(window: &mut Window, f: impl FnOnce(&mut Vec<Scope>)) {
    window.with_element_state(&GlobalElementId::default(), |s: Option<Scopes>, _| {
        let mut scopes = s.unwrap_or_default();
        f(&mut scopes.0);
        ((), scopes)
    });
}

pub(crate) fn scope(
    div: Div,
    book: &BoundsBook,
    pane: PaneId,
    scroll: Option<(&str, ScrollHandle)>,
) -> Div {
    let book = book.clone();
    let (area, scroll) = scroll.map(|(id, handle)| (Rc::from(id), handle)).unzip();
    div.child(
        canvas(
            move |_, window, _| {
                with_scopes(window, |stack| {
                    stack.push(Scope {
                        book: book.clone(),
                        pane,
                        area: area.clone(),
                        scroll: scroll.clone(),
                    })
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
    .on_children_prepainted(|_, window, _| {
        with_scopes(window, |stack| {
            stack.pop();
        });
    })
}

/// Record a card so that `{` and `}` can treat it as a section.
pub(crate) fn card(container: Div) -> Div {
    container.relative().child(
        canvas(
            |bounds, window, _| {
                with_scopes(window, |stack| {
                    if let Some(scope) = stack.last() {
                        let rect = Rect2D::new(
                            logical(bounds.origin.x),
                            logical(bounds.origin.y),
                            logical(bounds.size.width),
                            logical(bounds.size.height),
                        );
                        scope
                            .book
                            .text
                            .0
                            .borrow_mut()
                            .cards
                            .push((scope.pane, rect));
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

pub(crate) fn plain(container: Div, text: impl Into<SharedString>) -> Div {
    styled(container, StyledText::new(text), false)
}

pub(crate) fn styled(container: Div, text: StyledText, continues: bool) -> Div {
    record(container, text.layout().clone(), continues, true).child(text)
}

pub(crate) fn passive(container: Div, text: impl Into<SharedString>) -> Div {
    let text = StyledText::new(text);
    record(container, text.layout().clone(), false, false).child(text)
}

pub(crate) fn row(
    container: Div,
    text: StyledText,
    source: SharedString,
    map: RowMap,
    continues: bool,
    pan: Option<Horizontal>,
) -> Div {
    let mapping = Mapping {
        row: Some((source, map)),
        pan,
        ..Default::default()
    };
    record_with(container, text.layout().clone(), continues, true, mapping).child(text)
}

/// Retain the original underlines and strikethroughs when selected text
/// is painted in the theme's high-contrast foreground.
pub(crate) fn rich(container: Div, layout: TextLayout, runs: &[gpui::TextRun], cx: &App) -> Div {
    let ink = runs
        .iter()
        .map(|run| DecorationRun {
            len: run.len as u32,
            color: cx.theme().colors.fg_on_accent,
            background_color: None,
            underline: run.underline,
            strikethrough: run.strikethrough,
        })
        .collect();
    record_with(
        container,
        layout,
        false,
        true,
        Mapping {
            ink,
            ..Default::default()
        },
    )
}

/// The box around each line of a byte range, after the text has a position.
pub(crate) fn line_boxes(
    layout: &TextLayout,
    align: TextAlign,
    bytes: Range<usize>,
) -> Vec<Rect2D> {
    let mut doc = Document::default();
    doc.append(&Fragment {
        layout: layout.clone(),
        align,
        clip: Rect2D::default(),
        pane: PaneId::Main,
        area: None,
        region: None,
        row: None,
        scroll: None,
        continues: false,
        draggable: false,
        mapping: Mapping::default(),
    });
    doc.line_boxes(bytes)
}

fn record(container: Div, layout: TextLayout, continues: bool, draggable: bool) -> Div {
    record_with(container, layout, continues, draggable, Mapping::default())
}

fn record_with(
    container: Div,
    layout: TextLayout,
    continues: bool,
    draggable: bool,
    mapping: Mapping,
) -> Div {
    container
        .when(draggable, |el| el.cursor_text())
        .on_children_prepainted(move |_, window, _| {
            let align = window.text_style().text_align;
            let mask = window.content_mask().bounds;
            let clip = Rect2D::new(
                logical(mask.left()),
                logical(mask.top()),
                logical(mask.size.width),
                logical(mask.size.height),
            );
            with_scopes(window, |stack| {
                if let Some(scope) = stack.last() {
                    let mut book = scope.book.text.0.borrow_mut();
                    book.current = None;
                    book.parts.push(Fragment {
                        layout: layout.clone(),
                        align,
                        clip,
                        pane: scope.pane,
                        area: scope.area.clone(),
                        region: None,
                        row: None,
                        scroll: scope.scroll.clone(),
                        continues,
                        draggable,
                        mapping: mapping.clone(),
                    });
                }
            });
        })
}

impl SidewaysBar {
    /// Step from the current offset, which a wheel, a drag or the caret can
    /// all have moved since the last key.
    pub(crate) fn step(&self, columns: f32) {
        let offset = self.scroll.offset();
        let x = offset.x - px(columns * self.advance);
        let x = x.clamp(-self.scroll.max_offset().x.abs(), px(0.));
        self.scroll.set_offset(point(x, offset.y));
    }

    pub(crate) fn text_top(&self) -> f32 {
        logical(self.scroll.bounds().top())
    }

    pub(crate) fn go_to_end(&self, last: bool) {
        let max = self.scroll.max_offset().x.abs();
        let x = if last { -max } else { px(0.) };
        self.scroll.set_offset(point(x, self.scroll.offset().y));
    }
}

impl TextBook {
    // The innermost named region supplies stable ownership across reflow.
    // Only tests can retrieve the text of the entire region.
    pub(crate) fn track_region(&self, container: Div, name: &str) -> Div {
        let name: Rc<str> = name.into();
        self.track(container, move |book, range| {
            for part in &mut book.parts[range.clone()] {
                part.region.get_or_insert_with(|| name.clone());
            }
            #[cfg(any(test, feature = "testkit"))]
            book.regions.insert(name.to_string(), range);
        })
    }

    /// Other rows can take the place of these while the text is read.
    pub(crate) fn track_row(&self, container: Div, key: &str) -> Div {
        let key: Rc<str> = key.into();
        self.track(container, move |book, range| {
            for part in &mut book.parts[range] {
                part.row = Some(key.clone());
            }
        })
    }

    fn track(&self, container: Div, mark: impl Fn(&mut BookState, Range<usize>) + 'static) -> Div {
        let begin = self.clone();
        let end = self.clone();
        let start = Rc::new(std::cell::Cell::new(0));
        let read_start = start.clone();
        container
            .child(
                canvas(
                    move |_, _, _| start.set(begin.0.borrow().parts.len()),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_children_prepainted(move |_, _, _| {
                let mut book = end.0.borrow_mut();
                let range = read_start.get()..book.parts.len();
                mark(&mut book, range);
            })
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn region_text(&self, name: &str) -> Option<String> {
        let book = self.0.borrow();
        let mut doc = Document::default();
        for part in &book.parts[book.regions.get(name)?.clone()] {
            doc.append(part);
        }
        Some(doc.text)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn top_line(&self, area: &str) -> Option<Range<usize>> {
        let pane = {
            let book = self.0.borrow();
            let part = book.parts.iter().find(|p| p.area.as_deref() == Some(area));
            part?.pane
        };
        let doc = self.document(pane);
        let block = doc.area_blocks(area).next()?;
        let top = logical(block.scroll.as_ref()?.bounds().top());
        let (_, _, first) = doc.first_line_below(area, top - 1.)?;
        let line = doc
            .cells
            .iter()
            .filter(|c| doc.blocks[c.block].area.as_deref() == Some(area) && c.rect.y == first.y);
        Some(line.clone().map(|c| c.start).min()?..line.map(|c| c.end).max()?)
    }

    pub(crate) fn screen_text(&self) -> String {
        self.whole().text
    }

    /// The text that shows in this area of a dialog or of the page, a line for each line on screen.
    pub(crate) fn text_in(&self, in_dialog: bool, area: Rect2D) -> String {
        let mut doc = Document::default();
        let mut text = String::new();
        let mut last: Option<(usize, f32)> = None;
        let book = self.0.borrow();
        let is_there = |part: &&Fragment| (part.pane == PaneId::Overlay) == in_dialog;
        for part in book.parts.iter().filter(is_there) {
            let start = doc.cells.len();
            doc.append(part);
            for cell in &doc.cells[start..] {
                let (x, y) = cell.rect.center();
                if distance(area, x, y) != 0. || distance(part.clip, x, y) != 0. {
                    continue;
                }
                let line = (cell.block, cell.rect.y);
                if last.is_some_and(|last| last != line) {
                    text.push('\n');
                }
                text.push_str(&doc.text[cell.start..cell.end]);
                last = Some(line);
            }
        }
        text
    }

    fn whole(&self) -> Document {
        let mut doc = Document::default();
        for part in &self.0.borrow().parts {
            doc.append(part);
        }
        doc
    }

    pub(crate) fn cards(&self, pane: PaneId) -> Vec<Rect2D> {
        let book = self.0.borrow();
        let cards = book.cards.iter().filter(|(owner, _)| *owner == pane);
        cards.map(|(_, rect)| *rect).collect()
    }

    pub(crate) fn bars(&self) -> Vec<SidewaysBar> {
        self.0.borrow().bars.clone()
    }

    pub(crate) fn focus_bar(&self, id: Option<&str>) {
        self.0.borrow_mut().focused_bar = id.map(|id| SharedString::from(id.to_owned()));
    }

    pub(crate) fn horizontal_scroll(
        &self,
    ) -> std::collections::BTreeMap<String, crate::framework::ContentScrollInfo> {
        self.0
            .borrow()
            .parts
            .iter()
            .filter_map(|part| {
                let pan = part.mapping.pan.as_ref()?;
                Some((
                    pan.id.to_string(),
                    crate::framework::ContentScrollInfo {
                        offset_px: (-logical(pan.scroll.offset().x)).max(0.),
                        max_offset_px: logical(pan.scroll.max_offset().x).abs(),
                    },
                ))
            })
            .collect()
    }

    pub(crate) fn clear(&self) {
        let mut book = self.0.borrow_mut();
        book.parts.clear();
        book.cards.clear();
        book.bars.clear();
        #[cfg(any(test, feature = "testkit"))]
        book.regions.clear();
        book.current = None;
    }

    // A click on a control should not build a document. Also allow a drag
    // to start in a different pane without giving that pane keyboard focus.
    pub(super) fn pane_at(&self, x: f32, y: f32) -> Option<PaneId> {
        self.0.borrow().parts.iter().rev().find_map(|part| {
            if !part.draggable || distance(part.clip, x, y) != 0. {
                return None;
            }
            part.layout
                .bounds()
                .contains(&point(px(x), px(y)))
                .then_some(part.pane)
        })
    }

    pub(super) fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        for part in &self.0.borrow().parts {
            if !panes.contains(&part.pane) {
                panes.push(part.pane);
            }
        }
        panes
    }

    pub(super) fn document(&self, pane: PaneId) -> Rc<Document> {
        let mut book = self.0.borrow_mut();
        if let Some((p, doc)) = &book.current
            && *p == pane
        {
            return doc.clone();
        }
        let mut doc = Document::default();
        for part in book.parts.iter().filter(|p| p.pane == pane) {
            doc.append(part);
        }
        let doc = Rc::new(doc);
        book.current = Some((pane, doc.clone()));
        doc
    }
}
