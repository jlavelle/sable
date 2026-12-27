//! Map logical source offsets to visual grapheme positions. Only built on
//! demand, using the same shaped glyphs as the original view.
use super::{engine::Cursor, record::Fragment};
use crate::scale::{logical, px};
use crate::theme::ThemeExt as _;
use gpui::{
    App, Bounds, ContentMask, DecorationRun, LineLayout, Pixels, Point, ScrollHandle, TextAlign,
    Window, fill, point, size,
};
use sable_core::core::{DEFAULT_HINT_KEYS, Dir2D, HintAction, HintSession, Rect2D};
use std::{collections::HashMap, ops::Range, rc::Rc, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) rect: Rect2D,
    rtl: bool,
    row: usize,
    pub(super) block: usize,
}

pub(super) struct Block {
    pub(super) area: Option<Rc<str>>,
    region: Option<Rc<str>>,
    row: Option<Rc<str>>,
    bytes: Range<usize>,
    pub(super) cells: Range<usize>,
    pub(super) clip: Rect2D,
    pub(super) scroll: Option<ScrollHandle>,
    pub(super) draggable: bool,
    pub(super) pan: Option<ScrollHandle>,
}

impl Block {
    pub(super) fn same_owner(&self, other: &Self) -> bool {
        self.area == other.area && self.region == other.region
    }
}

struct Row {
    layout: Arc<LineLayout>,
    ink: Rc<[DecorationRun]>,
    origin: Point<Pixels>,
    height: Pixels,
}

#[derive(Default)]
pub(super) struct Document {
    rows: Vec<Row>,
    pub(super) text: String,
    pub(super) cells: Vec<Cell>,
    pub(super) blocks: Vec<Block>,
}

pub(super) fn distance(r: Rect2D, x: f32, y: f32) -> f32 {
    let dx = x - x.clamp(r.x, r.right());
    let dy = y - y.clamp(r.y, r.bottom());
    dx * dx + 4. * dy * dy
}

impl Document {
    // Build this map on demand. Glyphs are in visual order, byte indices and
    // copying in logical order. Combining marks stay with their base.
    pub(super) fn append(&mut self, part: &Fragment) {
        let text = part.layout.text();
        if text.is_empty() {
            return;
        }
        let bounds = part.layout.bounds();
        let height = logical(part.layout.line_height());
        let mut y = logical(bounds.top());
        let mut offset = 0;
        let continuing = part.continues && !self.blocks.is_empty();
        let block = self.blocks.len() - usize::from(continuing);
        let start = self.cells.len();
        let previous_len = self.text.len();
        if !continuing && !self.text.is_empty() {
            self.text.push('\n');
        }
        let row = part.mapping.row.as_ref();
        let base = if continuing && row.is_some() {
            self.blocks[block].bytes.start
        } else {
            let base = self.text.len();
            self.text
                .push_str(row.map_or(text.as_str(), |(source, _)| source.as_ref()));
            base
        };
        for line in part.layout.line_layouts() {
            let end = offset + line.len();
            let Some(slice) = text.get(offset..end) else {
                break;
            };
            let bidi = (!slice.is_ascii()).then(|| unicode_bidi::BidiInfo::new(slice, None));
            let starts: Vec<_> = slice.grapheme_indices(true).map(|(i, _)| i).collect();
            let mut rects = vec![None::<(Rect2D, usize)>; starts.len()];
            let mut breaks = line.wrap_boundaries().iter().peekable();
            let mut glyphs = line
                .runs()
                .iter()
                .enumerate()
                .flat_map(|(r, run)| {
                    run.glyphs
                        .iter()
                        .enumerate()
                        .map(move |(g, glyph)| (r, g, glyph))
                })
                .peekable();
            let mut row_start = px(0.);
            let mut next_row = true;
            while let Some((r, g, glyph)) = glyphs.next() {
                if breaks
                    .next_if(|b| b.run_ix == r && b.glyph_ix == g)
                    .is_some()
                {
                    y += height;
                    row_start = glyph.position.x;
                    next_row = true;
                }
                let row_end = breaks.peek().map_or(line.unwrapped_layout.width, |b| {
                    line.runs()[b.run_ix].glyphs[b.glyph_ix].position.x
                });
                let extra = bounds.size.width - (row_end - row_start);
                let shift = match part.align {
                    TextAlign::Left => px(0.),
                    TextAlign::Center => extra / 2.,
                    TextAlign::Right => extra,
                };
                let x_origin = bounds.left() + shift - row_start;
                if next_row {
                    self.rows.push(Row {
                        layout: line.unwrapped_layout.clone(),
                        ink: part.mapping.ink.clone(),
                        origin: point(x_origin, px(y)),
                        height: px(height),
                    });
                    next_row = false;
                }
                let x = x_origin + glyph.position.x;
                let right = glyphs
                    .peek()
                    .map_or(line.unwrapped_layout.width, |(_, _, next)| next.position.x);
                let w = logical(right - glyph.position.x).max(0.);
                let at = starts
                    .partition_point(|&b| b <= glyph.index)
                    .saturating_sub(1);
                if let Some(slot) = rects.get_mut(at) {
                    let (r, _) = slot.get_or_insert((
                        Rect2D::new(logical(x), y, w, height),
                        self.rows.len() - 1,
                    ));
                    r.w = r.right().max(logical(x) + w) - r.x;
                }
            }
            // A ligature can cover several separately selectable graphemes.
            let mut i = 0;
            while i < rects.len() {
                let mut j = i + 1;
                while j < rects.len() && rects[j].is_none() {
                    j += 1;
                }
                if let Some((rect, row_id)) = rects[i] {
                    let width = (rect.w / (j - i) as f32).max(1.);
                    for k in i..j {
                        let start = offset + starts[k];
                        let end = offset + starts.get(k + 1).copied().unwrap_or(slice.len());
                        let bytes = if let Some((_, map)) = row {
                            map.source_range(start..end)
                        } else {
                            start..end
                        };
                        let rect =
                            Rect2D::new(rect.x + width * (k - i) as f32, rect.y, width, height);
                        // Expanded spaces representing one tab share one caret stop.
                        if let Some(prev) = self.cells.last_mut()
                            && prev.block == block
                            && prev.start == base + bytes.start
                        {
                            prev.rect.w = rect.right() - prev.rect.x;
                        } else {
                            self.cells.push(Cell {
                                start: base + bytes.start,
                                end: base + bytes.end,
                                block,
                                row: row_id,
                                rtl: bidi
                                    .as_ref()
                                    .is_some_and(|info| info.levels[starts[k]].is_rtl()),
                                rect,
                            });
                        }
                    }
                }
                i = j;
            }
            y += height;
            offset = end + 1;
        }
        if self.cells.len() == start {
            self.text.truncate(previous_len);
        } else if continuing {
            self.blocks[block].cells.end = self.cells.len();
            self.blocks[block].bytes.end = self.text.len();
        } else {
            // Keep separate stops for columns, but retain their row structure
            // when a selection spans several columns.
            if start > 0 && self.continues_line(start - 1, start, &part.area, part.clip) {
                self.text.replace_range(previous_len..base, "\t");
            }
            self.blocks.push(Block {
                area: part.area.clone(),
                region: part.region.clone(),
                row: part.row.clone(),
                bytes: base..self.text.len(),
                cells: start..self.cells.len(),
                clip: part.clip,
                scroll: part.scroll.clone(),
                draggable: part.draggable,
                pan: part.mapping.pan.as_ref().map(|pan| pan.scroll.clone()),
            });
        }
    }

    pub(super) fn area_blocks(&self, area: &str) -> impl Iterator<Item = &Block> {
        self.blocks
            .iter()
            .filter(move |b| b.area.as_deref() == Some(area))
    }

    pub(super) fn source(&self, block: &Block) -> &str {
        &self.text[block.bytes.clone()]
    }

    /// The caret stop that holds a byte of the block's source.
    pub(super) fn at_byte(&self, block: &Block, byte: usize) -> Rect2D {
        let cells = &self.cells[block.cells.clone()];
        let after = cells.partition_point(|c| c.start <= block.bytes.start + byte);
        cells[after.saturating_sub(1)].rect
    }

    /// The first line of an area that starts at `top` or below it, as the
    /// place of its block in the area, a byte of that block and a caret stop.
    pub(super) fn first_line_below(&self, area: &str, top: f32) -> Option<(usize, usize, Rect2D)> {
        self.area_blocks(area)
            .enumerate()
            .filter_map(|(nth, block)| {
                let cell = self.cells[block.cells.clone()]
                    .iter()
                    .find(|c| c.rect.y >= top)?;
                Some((nth, cell.start - block.bytes.start, cell.rect))
            })
            .min_by(|a, b| a.2.y.total_cmp(&b.2.y))
    }

    /// Map a link paragraph's exclusive byte range to inclusive caret stops.
    pub(super) fn line_boxes(&self, bytes: Range<usize>) -> Vec<Rect2D> {
        if bytes.is_empty() || bytes.end > self.text.len() || self.cells.is_empty() {
            return Vec::new();
        }
        let mut lines: Vec<Rect2D> = Vec::new();
        for cell in &self.cells[self.cell_at(bytes.start)..=self.cell_at(bytes.end - 1)] {
            let rect = cell.rect;
            match lines.last_mut() {
                Some(line) if (line.y - rect.y).abs() < 0.5 => {
                    let x = line.x.min(rect.x);
                    line.w = line.right().max(rect.right()) - x;
                    line.x = x;
                }
                _ => lines.push(rect),
            }
        }
        lines
    }

    pub(super) fn visible(&self, i: usize) -> Option<Rect2D> {
        let c = self.cells.get(i)?;
        c.rect.intersection(self.blocks[c.block].clip)
    }

    // A wheel gesture can leave the selection in place while reading another
    // part of the page. Keep a small indicator on the edge nearest the caret.
    pub(super) fn reading_area(&self, i: usize) -> Option<Rect2D> {
        let block = &self.blocks[self.cells.get(i)?.block];
        if let Some(scroll) = &block.scroll {
            let b = scroll.bounds();
            return Some(Rect2D::new(
                logical(b.left()),
                logical(b.top()),
                logical(b.size.width),
                logical(b.size.height),
            ));
        }
        Some(block.clip)
    }

    pub(super) fn caret_edge(&self, i: usize) -> Option<(Dir2D, Rect2D)> {
        let cell = self.cells.get(i)?;
        let block = &self.blocks[cell.block];
        if self.visible(i).is_some() || (block.scroll.is_none() && block.pan.is_none()) {
            return None;
        }
        let area = self.reading_area(i)?;
        let clip = area.intersection(block.clip).unwrap_or(area);
        if clip.w < 16. || clip.h < 16. {
            return None;
        }
        let (x, y) = cell.rect.center();
        let across = x.clamp(clip.x + 8., clip.right() - 8.) - 8.;
        let down = y.clamp(clip.y + 8., clip.bottom() - 8.) - 8.;
        Some(if y < clip.y {
            (Dir2D::Up, Rect2D::new(across, clip.y, 16., 3.))
        } else if y >= clip.bottom() {
            (
                Dir2D::Down,
                Rect2D::new(across, clip.bottom() - 3., 16., 3.),
            )
        } else if x < clip.x {
            (Dir2D::Left, Rect2D::new(clip.x, down, 3., 16.))
        } else {
            (Dir2D::Right, Rect2D::new(clip.right() - 3., down, 3., 16.))
        })
    }

    pub(super) fn nearest(&self, x: f32, y: f32) -> Option<usize> {
        self.cells
            .iter()
            .enumerate()
            .filter_map(|(i, _)| self.visible(i).map(|r| (i, distance(r, x, y))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    // Extending a drag through the margin should stop at the last grapheme
    // on this line, even if another line has ink closer to the pointer.
    pub(super) fn drag_target(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.cells.len())
            .filter_map(|i| {
                let r = self.visible(i)?;
                let dy = (y - y.clamp(r.y, r.bottom())).abs();
                let dx = (x - x.clamp(r.x, r.right())).abs();
                Some((i, dy, y == r.bottom(), dx))
            })
            .min_by(|a, b| {
                a.1.total_cmp(&b.1)
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| a.3.total_cmp(&b.3))
            })
            .map(|(i, ..)| i)
    }

    pub(super) fn hints(&self, viewport: Rect2D) -> Option<HintSession<String>> {
        let targets: Vec<_> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(n, b)| {
                b.cells
                    .clone()
                    .find_map(|i| self.visible(i))
                    .map(|r| (format!("text:{n}"), r))
            })
            .collect();
        if targets.is_empty() {
            return None;
        }
        let mut session =
            HintSession::new(&targets, viewport, DEFAULT_HINT_KEYS, HintAction::Focus);
        // Keep tags beside the text whenever there is space. In a dense row
        // (or at the left edge), choose the position with least ink under it.
        let mut occupied: Vec<_> = (0..self.cells.len())
            .filter_map(|i| self.visible(i))
            .collect();
        for item in &mut session.items {
            let rect = item.rect;
            let width = 9. + 6.2 * item.label.len() as f32;
            let height = 15.;
            let x = rect.x - width - 3.;
            let y = rect.center().1 - height * 0.5;
            let candidates = [
                (x, y),
                (rect.x, rect.y - height - 1.),
                (rect.x, rect.bottom() + 1.),
                (rect.x - 3., rect.y - 7.),
            ];
            let mut best = f32::INFINITY;
            for (x, y) in candidates {
                let x = x.clamp(1., viewport.right() - width - 1.);
                let y = y.clamp(1., viewport.bottom() - height - 1.);
                let label = Rect2D::new(x, y, width, height);
                let overlap: f32 = occupied
                    .iter()
                    .filter_map(|&r| r.intersection(label))
                    .map(|r| r.w * r.h)
                    .sum();
                if overlap < best {
                    item.rect = label;
                    best = overlap;
                    if overlap == 0. {
                        break;
                    }
                }
            }
            occupied.push(item.rect);
        }
        Some(session)
    }

    pub(super) fn same_line(&self, a: usize, b: usize) -> bool {
        let a = self.cells[a].rect;
        let b = self.cells[b].rect;
        (a.center().1 - b.center().1).abs() < a.h.min(b.h) * 0.55
    }

    // A scrolled row keeps its layout position above the viewport, level
    // with unrelated text there. Compare only what each area shows.
    fn continues_line(&self, a: usize, b: usize, area: &Option<Rc<str>>, clip: Rect2D) -> bool {
        let before = &self.blocks[self.cells[a].block];
        if before.area == *area {
            return self.same_line(a, b);
        }
        self.cells[a]
            .rect
            .intersection(before.clip)
            .zip(self.cells[b].rect.intersection(clip))
            .is_some_and(|(a, b)| (a.center().1 - b.center().1).abs() < a.h.min(b.h) * 0.55)
    }

    pub(super) fn edge(&self, at: usize, end: bool) -> usize {
        let range = self.blocks[self.cells[at].block].cells.clone();
        if end {
            range.rev().find(|&i| self.same_line(i, at))
        } else {
            range.into_iter().find(|&i| self.same_line(i, at))
        }
        .unwrap_or(at)
    }

    pub(super) fn vertical(&self, at: usize, x: f32, down: bool) -> usize {
        let (_, y) = self.cells[at].rect.center();
        // Choose the next line before applying the preferred column. A
        // short intervening line must still be reachable from a long one.
        let next = (0..self.cells.len())
            .filter(|&i| !self.same_line(i, at) && (self.cells[i].rect.center().1 > y) == down)
            .min_by(|&a, &b| {
                let dy = |i: usize| (self.cells[i].rect.center().1 - y).abs();
                dy(a).total_cmp(&dy(b))
            });
        let Some(line) = next else { return at };
        (0..self.cells.len())
            .filter(|&i| self.same_line(i, line))
            .min_by(|&a, &b| {
                let dx = |i: usize| (self.cells[i].rect.center().0 - x).abs();
                dx(a).total_cmp(&dx(b))
            })
            .unwrap_or(at)
    }

    pub(super) fn page(&self, at: usize, fraction: f32) -> usize {
        let cell = self.cells[at];
        let block = &self.blocks[cell.block];
        let (x, y) = cell.rect.center();
        let height = block
            .scroll
            .as_ref()
            .map_or(block.clip.h, |sh| logical(sh.bounds().size.height));
        let target = y + (height - cell.rect.h).max(cell.rect.h) * fraction;
        self.cells
            .iter()
            .enumerate()
            .filter(|(_, c)| (c.rect.center().1 - y) * fraction > 0.)
            .min_by(|(_, a), (_, b)| {
                let score = |r: Rect2D| ((r.center().1 - target).abs(), (r.center().0 - x).abs());
                let (ay, ax) = score(a.rect);
                let (by, bx) = score(b.rect);
                ay.total_cmp(&by).then(ax.total_cmp(&bx))
            })
            .map_or(at, |(i, _)| i)
    }

    // Equal text can belong to a different record after a refresh.
    pub(super) fn same_source(&self, other: &Self) -> bool {
        self.cells.len() == other.cells.len()
            && self.text == other.text
            && self.blocks.len() == other.blocks.len()
            && self
                .blocks
                .iter()
                .zip(&other.blocks)
                .all(|(a, b)| a.same_owner(b) && a.cells == b.cells && a.bytes == b.bytes)
    }

    pub(super) fn blocks_for(&self, range: Range<usize>) -> &[Block] {
        &self.blocks[self.cells[range.start].block..=self.cells[range.end - 1].block]
    }

    /// The rows of an area at the ends of a range, if it holds any text of the
    /// area. None is an end outside the area.
    pub(super) fn rows_in(
        &self,
        area: &str,
        cells: &Range<usize>,
    ) -> Option<(Option<&str>, Option<&str>)> {
        let inside = |b: &Block| b.area.as_deref() == Some(area) && b.row.is_some();
        let first = self.blocks.iter().position(inside)?;
        let last = self.blocks.iter().rposition(inside)?;
        let from = self.cells[cells.start].block;
        let to = self.cells[cells.end - 1].block;
        if to < first || from > last {
            return None;
        }
        let rows = |i: usize| self.blocks[i].row.as_deref();
        let start = (from >= first)
            .then(|| (from..=last).find_map(rows))
            .flatten();
        let end = (to <= last)
            .then(|| (first..=to).rev().find_map(rows))
            .flatten();
        Some((start, end))
    }

    /// Whether these blocks still say the same. Rows of a long table come and
    /// go as it scrolls, so one that is not laid out counts as unchanged.
    pub(super) fn keeps_rows(&self, before: &Document, blocks: &[Block]) -> bool {
        type Texts<'a> = HashMap<(Option<&'a str>, &'a str), Vec<&'a str>>;
        fn texts<'a>(doc: &'a Document, blocks: &'a [Block]) -> Texts<'a> {
            let mut rows = Texts::new();
            for block in blocks {
                if let Some(row) = &block.row {
                    let texts = rows.entry((block.area.as_deref(), &**row)).or_default();
                    texts.push(&doc.text[block.bytes.clone()]);
                }
            }
            rows
        }
        let (was, now) = (texts(before, &before.blocks), texts(self, &self.blocks));
        blocks.iter().all(|block| match &block.row {
            Some(row) => {
                let row = (block.area.as_deref(), &**row);
                now.get(&row)
                    .is_none_or(|texts| was.get(&row) == Some(texts))
            }
            None => {
                let text = &before.text[block.bytes.clone()];
                let same = |b: &Block| b.same_owner(block) && self.text[b.bytes.clone()] == *text;
                self.blocks.iter().any(same)
            }
        })
    }

    fn blocks_like(&self, block: &Block) -> Vec<&Block> {
        self.blocks.iter().filter(|b| b.same_owner(block)).collect()
    }

    // Line wrapping may move a grapheme to a different row or suppress
    // trailing spaces. Map the position through the original UTF-8 offset.
    pub(super) fn remap(&self, old: &Document, i: usize) -> Option<usize> {
        let cell = old.cells.get(i)?;
        let before = &old.blocks[cell.block];
        let text = &old.text[before.bytes.clone()];
        let land = |after: &Block| {
            let byte = after.bytes.start + (cell.start - before.bytes.start);
            let offset = self.cells[after.cells.clone()].partition_point(|c| c.start <= byte);
            (*text == self.text[after.bytes.clone()])
                .then(|| after.cells.start + offset.saturating_sub(1))
        };
        let same_row = |b: &&Block| b.same_owner(before) && b.row == before.row;
        if before.row.is_some()
            && let Some(nth) =
                (old.blocks.iter().filter(same_row)).position(|b| std::ptr::eq(b, before))
            && let Some(cell) = self.blocks.iter().filter(same_row).nth(nth).and_then(land)
        {
            return Some(cell);
        }
        let mine = old.blocks_like(before);
        let now = self.blocks_like(before);
        let index = mine.iter().position(|b| std::ptr::eq(*b, before))?;
        let same = |a: &[&Block], b: &[&Block]| {
            a.iter()
                .zip(b)
                .all(|(a, b)| old.text[a.bytes.clone()] == self.text[b.bytes.clone()])
        };
        let copies = |doc: &Document, blocks: &[&Block]| {
            blocks
                .iter()
                .filter(|b| doc.text[b.bytes.clone()] == *text)
                .count()
        };
        // Text can move when a caption appears, history loads or a log in
        // the same pane grows. A unique passage is easy to follow. Repeated
        // text needs its neighbors, because the wrong copy would silently
        // extend the selection over different text.
        let to = if copies(old, &mine) == 1 && copies(self, &now) == 1 {
            now.iter()
                .position(|b| self.text[b.bytes.clone()] == *text)?
        } else if mine.len() == now.len() {
            index
        } else {
            let added = now.len().checked_sub(mine.len())?;
            match (same(&mine, &now), same(&mine, &now[added..])) {
                (true, false) => index,
                (false, true) => index + added,
                _ => return None,
            }
        };
        land(now[to])
    }

    // Source line endings and suppressed spaces share a stop with the
    // nearest displayed cell in their own block.
    pub(super) fn cell_at(&self, byte: usize) -> usize {
        let index = self.blocks.partition_point(|b| b.bytes.end < byte);
        let block = &self.blocks[index.min(self.blocks.len() - 1)];
        let offset = self.cells[block.cells.clone()].partition_point(|c| c.start <= byte);
        block.cells.start + offset.saturating_sub(1)
    }

    pub(super) fn slice(&self, cells: Range<usize>) -> &str {
        &self.text[self.bytes(cells)]
    }

    pub(super) fn bytes(&self, cells: Range<usize>) -> Range<usize> {
        let first = self.cells[cells.start];
        let last = self.cells[cells.end - 1];
        let a = &self.blocks[first.block];
        let b = &self.blocks[last.block];
        let start = if cells.start == a.cells.start {
            a.bytes.start
        } else {
            first.start
        };
        let end = if cells.end == b.cells.end {
            b.bytes.end
        } else {
            last.end
        };
        start..end
    }
}

impl Document {
    pub(super) fn boundary(&self, i: usize, x: f32) -> usize {
        let cell = self.cells[i];
        i + usize::from((x > cell.rect.center().0) != cell.rtl)
    }

    pub(super) fn paint(&self, reading: &Cursor, window: &mut Window, cx: &mut App) {
        if !reading.matches(self) {
            return;
        }
        let colors = cx.theme().colors.clone();
        let bounds = |r: Rect2D| Bounds::new(point(px(r.x), px(r.y)), size(px(r.w), px(r.h)));
        // Reuse the exact glyphs from layout. Tinting the finished pane also
        // tints the ink, dropping small selected text below readable contrast.
        let mut highlight = |index: usize, rect: Rect2D| {
            let row = &self.rows[index];
            let mask = ContentMask {
                bounds: bounds(rect),
            };
            window.paint_quad(fill(mask.bounds, colors.accent));
            let plain = [DecorationRun {
                len: row.layout.len as u32,
                color: colors.fg_on_accent,
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
            let ink = if row.ink.is_empty() {
                &plain[..]
            } else {
                &row.ink
            };
            window.with_content_mask(Some(mask), |window| {
                let _ = row.layout.paint(
                    row.origin,
                    row.height,
                    TextAlign::Left,
                    None,
                    ink,
                    window,
                    cx,
                );
            });
        };
        if let Some(range) = reading.range() {
            let mut span: Option<(usize, Rect2D)> = None;
            for i in range {
                let Some(rect) = self.visible(i) else {
                    continue;
                };
                let row = self.cells[i].row;
                if let Some((index, previous)) = &mut span
                    && *index == row
                    && previous.right() + 0.5 >= rect.x
                    && rect.right() + 0.5 >= previous.x
                {
                    let right = previous.right().max(rect.right());
                    previous.x = previous.x.min(rect.x);
                    previous.w = right - previous.x;
                } else if let Some((id, r)) = span.replace((row, rect)) {
                    highlight(id, r);
                }
            }
            if let Some((id, r)) = span {
                highlight(id, r);
            }
        }
        if let Some(mut caret) = self.visible(reading.caret) {
            let forward = reading.anchor.is_some_and(|a| reading.caret >= a);
            if forward != self.cells[reading.caret].rtl {
                caret.x = caret.right() - 1.;
            } else {
                caret.x -= 1.;
            }
            caret.w = 2.;
            if reading.anchor.is_some() {
                // Extend above and below the selection to mark the moving end.
                caret.y -= 2.;
                caret.h += 4.;
            }
            if let Some(caret) =
                caret.intersection(self.blocks[self.cells[reading.caret].block].clip)
            {
                window.paint_quad(fill(bounds(caret), colors.focus));
            }
        } else if let Some((_, marker)) = self.caret_edge(reading.caret) {
            window.paint_quad(fill(bounds(marker), colors.focus));
        }
    }
}
