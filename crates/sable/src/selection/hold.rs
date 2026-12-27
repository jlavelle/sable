//! Keep what the user was reading at the top of each scroll area while a
//! change of zoom wraps the text around it again.
use super::*;

/// The first line in view, as text rather than as an offset in pixels.
struct Hold {
    pane: PaneId,
    area: Rc<str>,
    /// The place of the block in its area, and how many blocks there were.
    nth: usize,
    of: usize,
    source: String,
    byte: usize,
    inset: f32,
    scroll: ScrollHandle,
    /// The offset that kept the line in place. Another one means that the
    /// user, a worker or the focus has moved the area since.
    set: Pixels,
}

#[derive(Default)]
pub(crate) struct ZoomHold {
    lines: Vec<Hold>,
    settled: bool,
}

/// The first caret stop of the line held, in the text of this frame.
fn find(doc: &Document, hold: &Hold) -> Option<Rect2D> {
    let blocks: Vec<_> = doc.area_blocks(&hold.area).collect();
    let same = |block: &&&document::Block| doc.source(block) == hold.source;
    let block = blocks
        .get(hold.nth)
        .filter(|block| blocks.len() == hold.of || same(block))
        .or_else(|| blocks.iter().find(same))?;
    Some(doc.at_byte(block, hold.byte))
}

impl ZoomHold {
    /// Take the lines to hold from the last frame, before the zoom changes.
    /// A line that is still where the last zoom put it stays the one to hold,
    /// so that zooming in and out again returns to it.
    fn take(&mut self, book: &TextBook) {
        self.settled = false;
        self.lines.retain(|line| line.scroll.offset().y == line.set);
        for pane in book.panes() {
            let doc = book.document(pane);
            for block in &doc.blocks {
                let (Some(area), Some(scroll)) = (&block.area, &block.scroll) else {
                    continue;
                };
                let info = ContentScrollInfo::measure(scroll);
                if info.offset_px <= SCROLL_EDGE_EPS_PX
                    || info.max_offset_px - info.offset_px <= SCROLL_EDGE_EPS_PX
                    || self
                        .lines
                        .iter()
                        .any(|line| line.pane == pane && line.area == *area)
                {
                    continue;
                }
                let top = logical(scroll.bounds().top());
                let Some((nth, byte, rect)) = doc.first_line_below(area, top - 0.5) else {
                    continue;
                };
                let blocks: Vec<_> = doc.area_blocks(area).collect();
                self.lines.push(Hold {
                    pane,
                    area: area.clone(),
                    nth,
                    of: blocks.len(),
                    source: doc.source(blocks[nth]).to_owned(),
                    byte,
                    inset: rect.y - top,
                    scroll: scroll.clone(),
                    set: scroll.offset().y,
                });
            }
        }
    }

    /// The user went to an edge of the area, even if it was there already.
    pub(crate) fn forget(&mut self, area: &str) {
        self.lines.retain(|line| &*line.area != area);
    }

    /// Put each line back where it was, except in an area that has been
    /// scrolled since. A key can do that between the frame and this call.
    /// Returns whether anything moved.
    fn restore(&mut self, book: &TextBook) -> bool {
        let mut moved = false;
        self.lines.retain_mut(|line| {
            let offset = line.scroll.offset();
            let max = ContentScrollInfo::measure(&line.scroll).max_offset_px;
            // The layout clamps an offset past the end.
            let left = logical(line.set).max(-max);
            if (logical(offset.y) - left).abs() > 0.5 {
                return false;
            }
            let doc = book.document(line.pane);
            let Some(rect) = find(&doc, line) else {
                return false;
            };
            let top = logical(line.scroll.bounds().top());
            let next = (logical(offset.y) - (rect.y - top - line.inset)).clamp(-max, 0.);
            if (next - logical(offset.y)).abs() > 0.5 {
                line.scroll.set_offset(point(offset.x, px(next)));
                moved = true;
            }
            line.set = line.scroll.offset().y;
            true
        });
        moved
    }
}

impl<A: ModalApp> ModalShell<A> {
    pub(crate) fn zoom_by(&mut self, cmd: ShellCmd, cx: &mut Context<Self>) {
        let now = scale::zoom_percent();
        let next = match cmd {
            ShellCmd::ZoomIn => (now + scale::ZOOM_STEP).min(scale::ZOOM_MAX),
            ShellCmd::ZoomOut => now.saturating_sub(scale::ZOOM_STEP).max(scale::ZOOM_MIN),
            _ => 100,
        };
        self.zoom_to(next, cx);
        self.set_status(match cmd {
            ShellCmd::ZoomIn if next == now => format!("Zoom {next}% is the largest"),
            ShellCmd::ZoomOut if next == now => format!("Zoom {next}% is the smallest"),
            _ => format!("Zoom {next}%"),
        });
        self.zoom_status = true;
        cx.notify();
    }

    pub(crate) fn zoom_to(&mut self, percent: u16, cx: &mut Context<Self>) {
        if percent == scale::zoom_percent() {
            return;
        }
        self.zoom_hold.take(&self.bounds_book.text);
        let at_end: Vec<String> = self
            .content_scrolls
            .iter()
            .filter(|(_, handle)| {
                let scroll = ContentScrollInfo::measure(handle);
                scroll.overflows() && scroll.max_offset_px - scroll.offset_px < SCROLL_EDGE_EPS_PX
            })
            .map(|(id, _)| id.clone())
            .collect();
        let ratio = scale::set_zoom_percent(percent);
        // Offsets are in pixels on screen. A log or table finds its own row
        // again from the frame that the offset belongs to.
        for (id, handle) in &self.content_scrolls {
            if self.logs.contains_key(id) {
                continue;
            }
            let held = self.zoom_hold.lines.iter().any(|line| *line.area == **id);
            if at_end.contains(id) && !held {
                handle.scroll_to_bottom();
            }
            handle.set_offset(handle.offset() * ratio);
        }
        for line in &mut self.zoom_hold.lines {
            line.set = line.scroll.offset().y;
        }
        // A button can move from under a pointer that is already down.
        self.press_target = PressTarget::Expired;
        cx.refresh_windows();
        cx.notify();
    }

    /// Text can wrap once more when a scroll bar appears, so look again on
    /// the frame after each move.
    pub(crate) fn hold_zoomed_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.zoom_hold.settled || self.zoom_hold.lines.is_empty() {
            return;
        }
        let entity = cx.entity().downgrade();
        window.defer(cx, move |_, cx| {
            let _ = entity.update(cx, |shell, cx| {
                if shell.zoom_hold.restore(&shell.bounds_book.text) {
                    cx.notify();
                } else {
                    shell.zoom_hold.settled = true;
                }
            });
        });
    }
}
