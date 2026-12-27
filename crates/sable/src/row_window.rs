//! Lay out only the rows near the view. The others are gaps, as tall as rows
//! measured before suggest.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

use gpui::ScrollHandle;
use sable_core::shell::ScrollAlign;

use crate::scale::{logical, px};

/// A table this short is laid out whole.
const DRAW_ALL: usize = 64;
const FIRST_GUESS: f32 = 28.;
const LOWEST_ROW: f32 = 18.;

#[cfg(any(test, feature = "testkit"))]
thread_local! {
    pub(crate) static DRAWS_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Rows whose text the reader needs. A place is where the text was painted.
#[derive(Clone)]
pub(crate) enum TextRows {
    /// The caret can move away from here by a page.
    Around(Range<f32>),
    At(Range<f32>),
    First,
    Last,
    /// Every row from one place to the other.
    Between(Range<f32>),
}

/// Fits a height to the length of a row's text, because a longer text wraps
/// onto more lines.
#[derive(Default)]
struct Heights {
    known: HashMap<String, (f64, f32)>,
    lowest: Option<f32>,
    length: f64,
    height: f64,
    length_squared: f64,
    product: f64,
}

impl Heights {
    fn add(&mut self, (length, height): (f64, f32), sign: f64) {
        let height = height as f64;
        self.length += sign * length;
        self.height += sign * height;
        self.length_squared += sign * length * length;
        self.product += sign * length * height;
    }

    /// True when the row has another height than before.
    fn measure(&mut self, key: &str, length: usize, height: f32) -> bool {
        let sample = (length as f64, height);
        let old = self.known.insert(key.to_owned(), sample);
        if let Some(old) = old {
            self.add(old, -1.);
        }
        self.add(sample, 1.);
        self.lowest = Some(self.lowest.map_or(height, |lowest| lowest.min(height)));
        old.is_none_or(|(_, old)| (old - height).abs() > 0.5)
    }

    fn guess(&self) -> impl Fn(usize) -> f32 + use<> {
        let count = self.known.len() as f64;
        let lowest = self.lowest.unwrap_or(LOWEST_ROW);
        let (mean_length, mean_height) = (self.length / count, self.height / count);
        let spread = self.length_squared / count - mean_length * mean_length;
        let slope = if spread > 1e-6 {
            ((self.product / count - mean_length * mean_height) / spread).max(0.)
        } else {
            0.
        };
        move |length| {
            if count == 0. {
                return FIRST_GUESS;
            }
            let height = mean_height + slope * (length as f64 - mean_length);
            (height as f32).max(lowest)
        }
    }
}

pub(crate) enum Child {
    Row(usize),
    Gap(f32),
}

impl Child {
    pub(crate) fn row(&self) -> Option<usize> {
        match self {
            Self::Row(row) => Some(*row),
            Self::Gap(_) => None,
        }
    }
}

/// A row to keep at its place in the view while others around it change.
#[derive(Clone, Copy)]
pub(crate) struct Held {
    pub(crate) was: usize,
    pub(crate) now: usize,
    pub(crate) top: f32,
}

/// A row that the app shows without moving the focus to it.
struct Reveal {
    key: String,
    align: ScrollAlign,
    /// A change that is not ours means that the reader scrolled.
    offset: f32,
    is_mounted: bool,
    was_placed: bool,
    /// No view has shown the row yet.
    is_new: bool,
}

/// The room between a row and the edge of the view it is aligned to. With the
/// pixel around each row it is what `zt` leaves.
const ROW_INSET: f32 = 5.;

/// How far below the top of the view a row of this height starts.
pub(crate) fn aligned_top(align: ScrollAlign, page: f32, height: f32) -> f32 {
    match align {
        ScrollAlign::Top => ROW_INSET,
        ScrollAlign::Center => (page - height) / 2.,
        ScrollAlign::Bottom => page - ROW_INSET - height,
    }
}

pub(crate) struct View<'a> {
    pub(crate) handle: &'a ScrollHandle,
    /// The height to assume before the first layout.
    pub(crate) page: f32,
    pub(crate) cursor: Option<usize>,
    /// Hold the row under the cursor rather than the first one in view.
    pub(crate) holds_cursor: bool,
    pub(crate) from_top: bool,
    /// Set while the reader moves a caret through the text of the table.
    pub(crate) reading: Option<&'a [TextRows]>,
    /// Rows to lay out wherever they are.
    pub(crate) keep: Vec<usize>,
    /// New rows above the first one leave the view where it is, and rows that
    /// went away and came back are where they were.
    pub(crate) keeps_place: bool,
    pub(crate) at_end: bool,
}

pub(crate) struct Plan {
    pub(crate) children: Vec<Child>,
    pub(crate) held: Option<Held>,
    pub(crate) reveals: Option<(usize, ScrollAlign)>,
    /// Nothing moved, even if the scroll area got another height.
    pub(crate) steady: bool,
}

#[derive(Default)]
pub(crate) struct RowWindow {
    keys: Rc<[String]>,
    lengths: Vec<usize>,
    measured: Vec<Option<f32>>,
    children: Vec<Option<usize>>,
    cursor: Option<String>,
    /// A row in view and its top, from before all rows went away.
    resting: Option<(String, f32)>,
    heights: Heights,
    width: f32,
    painted: f32,
    total: f32,
    /// Frames in a row that showed a gap and measured nothing new.
    retries: u8,
    /// The table has the same rows as in the frame before.
    pub(crate) steady: bool,
    /// The focus went to a row that had no place yet.
    pub(crate) found_cursor: bool,
    reveal: Option<Reveal>,
    /// The row that the app showed last, until the reader scrolls or enters
    /// the table.
    pub(crate) entry: Option<String>,
}

struct Ruler {
    /// Where every row starts, and after the last one the height of all.
    tops: Vec<f32>,
    /// What each row takes at least.
    least: Vec<f32>,
    page: f32,
    margin: f32,
}

impl Ruler {
    fn total(&self) -> f32 {
        self.tops[self.least.len()]
    }

    fn row_at(&self, y: f32) -> usize {
        self.tops[..self.least.len()]
            .partition_point(|top| *top <= y)
            .saturating_sub(1)
    }

    /// Enough rows to fill the view from this place on, and some around it,
    /// even when the guesses are too high.
    fn rows_near(&self, start: f32) -> Range<usize> {
        let around = |row: usize| {
            let from = self.tops[row] - start;
            let mut above = from + self.margin;
            let mut first = row;
            while first > 0 && above > 0. {
                first -= 1;
                above -= self.least[first];
            }
            let mut below = self.page - from + self.margin;
            let mut end = row;
            while end < self.least.len() && below > 0. {
                below -= self.least[end];
                end += 1;
            }
            first..end
        };
        let top = around(self.row_at(start));
        let bottom = around(self.row_at(start + self.page));
        top.start.min(bottom.start)..top.end.max(bottom.end)
    }
}

impl RowWindow {
    fn forget(&mut self) {
        self.heights = Heights::default();
        self.measured.fill(None);
    }

    pub(crate) fn is_partial(&self) -> bool {
        #[cfg(any(test, feature = "testkit"))]
        if DRAWS_ALL.get() {
            return false;
        }
        self.keys.len() > DRAW_ALL
    }

    pub(crate) fn key(&self, row: usize) -> &str {
        &self.keys[row]
    }

    /// Whether some row from one to the other is not laid out. Without a row
    /// the text goes on past that end of the table.
    pub(crate) fn leaves_out(&self, first: Option<&str>, last: Option<&str>) -> bool {
        let index = |key| self.keys.iter().position(|own| own == key);
        let first = first.map_or(Some(0), index);
        let last = last.map_or(self.keys.len().checked_sub(1), index);
        let (Some(first), Some(last)) = (first, last) else {
            return false;
        };
        let drawn = self.children.iter().flatten();
        drawn.filter(|row| (first..=last).contains(*row)).count() < (first..=last).count()
    }

    /// The child of the scroll area that holds a row.
    pub(crate) fn child_of(&self, row: usize) -> Option<usize> {
        self.children.iter().position(|c| *c == Some(row))
    }

    fn place(&self, handle: &ScrollHandle, child: usize) -> Option<(f32, f32)> {
        let bounds = handle.bounds_for_item(child)?;
        let from = logical(handle.offset().y) - logical(handle.bounds().top());
        Some((
            logical(bounds.top()) + from,
            logical(bounds.bottom()) + from,
        ))
    }

    fn rows_between(&self, handle: &ScrollHandle, y: &Range<f32>) -> Vec<usize> {
        self.children
            .iter()
            .enumerate()
            .filter_map(|(child, row)| {
                let (top, bottom) = self.place(handle, child)?;
                (bottom > y.start && top < y.end).then_some(*row)?
            })
            .collect()
    }

    /// Rows that arrive or leave above the view would slide the table under
    /// the pointer. So would a row up there that changes height. A new order
    /// has no row to hold.
    fn row_to_hold(&self, keys: &[String], view: &View<'_>) -> Option<Held> {
        let handle = view.handle;
        let height = logical(handle.bounds().size.height);
        let same = *self.keys == *keys;
        let now: HashMap<&String, usize> = if same {
            HashMap::new()
        } else {
            keys.iter().enumerate().map(|(i, key)| (key, i)).collect()
        };
        let place = |was: usize| {
            if same {
                Some(was)
            } else {
                now.get(&self.keys[was]).copied()
            }
        };
        if !same && !(0..self.keys.len()).filter_map(place).is_sorted() {
            return None;
        }
        if (view.holds_cursor || self.is_bare(handle))
            && let Some(cursor) = view.cursor
            && let Some(was) = self.keys.iter().position(|key| *key == keys[cursor])
            && let Some((top, bottom)) = self.child_of(was).and_then(|c| self.place(handle, c))
            && bottom > 0.
            && top < height
        {
            return Some(Held {
                was,
                now: cursor,
                top,
            });
        }
        let below = self.children.iter().enumerate().skip(handle.top_item());
        below.into_iter().find_map(|(child, row)| {
            let was = (*row)?;
            let (now, (top, _)) = (place(was)?, self.place(handle, child)?);
            Some(Held { was, now, top })
        })
    }

    fn row_at_rest(&self, handle: &ScrollHandle) -> Option<(String, f32)> {
        let height = logical(handle.bounds().size.height);
        let place = |child: usize| {
            let row = self.children[child]?;
            let (top, bottom) = self.place(handle, child)?;
            (bottom > 0. && top < height).then(|| (self.keys[row].clone(), top))
        };
        let cursor = self.cursor.as_ref();
        let cursor = cursor.and_then(|cursor| self.keys.iter().position(|key| key == cursor));
        cursor
            .and_then(|row| place(self.child_of(row)?))
            .or_else(|| (0..self.children.len()).find_map(place))
    }

    pub(crate) fn is_scrolled(&self, handle: &ScrollHandle) -> bool {
        (logical(handle.offset().y) - self.painted).abs() > 0.5
    }

    pub(crate) fn ask_for(&mut self, key: String, align: ScrollAlign, handle: &ScrollHandle) {
        self.reveal = Some(Reveal {
            key,
            align,
            offset: logical(handle.offset().y),
            is_mounted: false,
            was_placed: false,
            is_new: true,
        });
    }

    pub(crate) fn end_reveal(&mut self) {
        self.reveal = None;
    }

    pub(crate) fn revealed_row(&self) -> Option<&str> {
        self.reveal.as_ref().map(|reveal| reveal.key.as_str())
    }

    pub(crate) fn is_revealing(&self) -> bool {
        self.reveal.is_some()
    }

    /// The row to show among these, unless the reader scrolled since.
    pub(crate) fn row_to_reveal(
        &mut self,
        keys: &[String],
        handle: &ScrollHandle,
    ) -> Option<usize> {
        let offset = logical(handle.offset().y);
        self.reveal
            .take_if(|reveal| (reveal.offset - offset).abs() > 0.5);
        let reveal = self.reveal.as_mut()?;
        let row = keys.iter().position(|key| *key == reveal.key);
        reveal.is_mounted = row.is_some();
        row
    }

    /// Drop the request for a row that the view did not mount, else name the
    /// row.
    pub(crate) fn settle_reveal(&mut self) -> Option<&str> {
        self.reveal.take_if(|reveal| !reveal.is_mounted);
        self.reveal.as_mut().map(|reveal| {
            reveal.is_mounted = false;
            reveal.key.as_str()
        })
    }

    /// The row of a request that this view is the first to show.
    pub(crate) fn take_new(&mut self) -> Option<String> {
        let reveal = self.reveal.as_mut()?;
        std::mem::take(&mut reveal.is_new).then(|| reveal.key.clone())
    }

    fn ruler(&self, page: f32) -> Ruler {
        let guess = self.heights.guess();
        let lowest = self.heights.lowest.unwrap_or(LOWEST_ROW);
        let mut tops = vec![0.];
        let mut least = Vec::with_capacity(self.keys.len());
        let mut total = 0.;
        for (known, length) in self.measured.iter().zip(&self.lengths) {
            total += known.unwrap_or_else(|| guess(*length));
            tops.push(total);
            least.push(known.unwrap_or(lowest));
        }
        let margin = (page / 2.).max(200.);
        Ruler {
            tops,
            least,
            page,
            margin,
        }
    }

    /// The top of the view shows no row.
    fn is_bare(&self, handle: &ScrollHandle) -> bool {
        matches!(self.children.get(handle.top_item()), Some(None))
    }

    /// Where a drag of the scroll bar or a long throw of the wheel ends, on
    /// rows that nobody has measured, or at an end that isn't drawn.
    fn jump(&self, handle: &ScrollHandle, last: f32, sees_held: bool) -> Option<f32> {
        let max = logical(handle.max_offset().y).abs();
        let part = (max > 0.).then(|| -logical(handle.offset().y) / max)?;
        let draws_last = matches!(self.children.last(), Some(Some(_)));
        if (part < 1. || draws_last) && (sees_held || !self.is_bare(handle)) {
            return None;
        }
        let start = last * part.clamp(0., 1.);
        if part >= 1. {
            handle.scroll_to_bottom();
        } else {
            handle.set_offset(gpui::point(handle.offset().x, px(-start)));
        }
        Some(start)
    }

    pub(crate) fn plan(
        &mut self,
        keys: Rc<[String]>,
        lengths: Vec<usize>,
        view: &View<'_>,
    ) -> Plan {
        let handle = view.handle;
        let revealed = self.row_to_reveal(&keys, handle);
        let reveals = revealed
            .filter(|_| !view.at_end)
            .zip(self.reveal.as_ref().map(|reveal| reveal.align));
        let left = view.from_top
            || self.is_scrolled(handle)
            || view.at_end && self.entry.as_ref() != keys.last();
        if let Some(row) = revealed.filter(|_| view.cursor.is_none()) {
            self.entry = Some(keys[row].clone());
        } else if view.cursor.is_some() || left {
            self.entry = None;
        }
        let target = view
            .cursor
            .filter(|row| self.cursor.as_ref() != Some(&keys[*row]));
        self.found_cursor = target.is_some_and(|row| {
            let mut drawn = self.children.iter().flatten();
            !drawn.any(|was| self.keys.get(*was) == Some(&keys[row]))
        });
        // Several moves in one frame can scroll past the rows that are drawn.
        // The row is brought into view from where the reader last saw it.
        if self.found_cursor && !view.from_top && self.is_bare(handle) {
            handle.set_offset(gpui::point(handle.offset().x, px(self.painted)));
        }
        let offset = logical(handle.offset().y);
        let moved = offset - self.painted;
        let scrolled = moved.abs() > 0.5;
        let follows_cursor = view.holds_cursor && view.cursor.is_some();
        let at_top =
            view.from_top || !view.keeps_place && offset >= 0. && (scrolled || !follows_cursor);
        let mut held = (!at_top && !view.at_end)
            .then(|| self.row_to_hold(&keys, view))
            .flatten();
        if view.keeps_place {
            if keys.is_empty() && !self.keys.is_empty() {
                self.resting = self.row_at_rest(handle);
            } else if !keys.is_empty()
                && let Some((key, top)) = self.resting.take()
                && !view.at_end
                && let Some(now) = keys.iter().position(|own| *own == key)
            {
                held = Some(Held { was: now, now, top });
            }
        }
        if view.at_end {
            handle.scroll_to_bottom();
        }
        if reveals.is_some() {
            held = None;
        }
        let shift = moved - logical(handle.bounds().top());
        let read: Vec<(&TextRows, Vec<String>)> = (view.reading.unwrap_or_default().iter())
            .map(|part| {
                let rows = match part {
                    TextRows::Around(y) | TextRows::At(y) | TextRows::Between(y) => {
                        self.rows_between(handle, &(y.start + shift..y.end + shift))
                    }
                    TextRows::First | TextRows::Last => Vec::new(),
                };
                (
                    part,
                    rows.iter().map(|row| self.keys[*row].clone()).collect(),
                )
            })
            .collect();

        let old = std::mem::replace(&mut self.keys, keys);
        self.lengths = lengths;
        self.cursor = view.cursor.map(|row| self.keys[row].clone());
        let rows = self.keys.len();
        if !self.is_partial() {
            self.children = (0..rows).map(Some).collect();
            let children = (0..rows).map(Child::Row).collect();
            return Plan {
                children,
                held,
                reveals,
                steady: false,
            };
        }

        let steady = old == self.keys;
        self.steady = steady;
        if !steady || self.measured.len() != rows {
            let known = |key| self.heights.known.get(key).map(|(_, height)| *height);
            self.measured = self.keys.iter().map(known).collect();
        }
        let height = logical(handle.bounds().size.height);
        let mut ruler = self.ruler(if height > 0. { height } else { view.page });
        if view.reading.is_some() {
            // The caret can move by a page.
            ruler.margin = ruler.page * 1.5;
        }
        self.total = ruler.total();
        let last = (ruler.total() - ruler.page).max(0.);
        let sees_held = held.is_some_and(|held| held.top < ruler.page);
        let jump = (scrolled && !at_top && !view.at_end && reveals.is_none())
            .then(|| self.jump(handle, last, sees_held))
            .flatten();
        let start = if let Some((row, align)) = reveals {
            let height = ruler.tops[row + 1] - ruler.tops[row];
            ruler.tops[row] - aligned_top(align, ruler.page, height)
        } else if let Some(start) = jump {
            held = None;
            start
        } else if view.at_end {
            last
        } else if at_top {
            0.
        } else if let Some(held) = held {
            ruler.tops[held.now] - held.top
        } else {
            -offset
        };

        let mut drawn: BTreeSet<usize> = ruler.rows_near(start).collect();
        let shown = start.clamp(0., last);
        drawn.extend(ruler.rows_near(shown));
        if let Some(row) = target {
            let (top, bottom) = (ruler.tops[row], ruler.tops[row + 1]);
            if top < shown {
                drawn.extend(ruler.rows_near(top));
            } else if bottom > shown + ruler.page {
                drawn.extend(ruler.rows_near(bottom - ruler.page));
            }
        }
        for (part, keys) in read {
            let keys: HashSet<&String> = keys.iter().collect();
            let found: Vec<_> = (0..rows)
                .filter(|row| keys.contains(&self.keys[*row]))
                .collect();
            match part {
                TextRows::Around(_) => {
                    for row in &found {
                        drawn.extend(ruler.rows_near(ruler.tops[*row] - ruler.page / 2.));
                    }
                }
                TextRows::At(_) => {}
                TextRows::First => drawn.extend(ruler.rows_near(0.)),
                TextRows::Last => drawn.extend(ruler.rows_near(last)),
                TextRows::Between(y) => {
                    let first = if y.start.is_finite() {
                        found.first().copied()
                    } else {
                        Some(0)
                    };
                    let end = if y.end.is_finite() {
                        found.last().map(|row| row + 1)
                    } else {
                        Some(rows)
                    };
                    drawn.extend(first.unwrap_or(0)..end.unwrap_or(rows));
                }
            }
            drawn.extend(found);
        }
        drawn.extend(view.cursor);
        drawn.extend(reveals.map(|(row, _)| row));
        drawn.extend(&view.keep);

        let mut children = Vec::with_capacity(drawn.len() + 4);
        let mut end = 0;
        for row in drawn {
            if row > end {
                children.push(Child::Gap(ruler.tops[row] - ruler.tops[end]));
            }
            children.push(Child::Row(row));
            end = row + 1;
        }
        if end < rows {
            children.push(Child::Gap(ruler.total() - ruler.tops[end]));
        }
        self.children = children.iter().map(Child::row).collect();
        Plan {
            children,
            held,
            reveals,
            steady,
        }
    }

    /// Take a finished layout. True when the next frame can do better.
    pub(crate) fn settle(&mut self, handle: &ScrollHandle) -> bool {
        self.painted = logical(handle.offset().y);
        let unsettled = self.measure(handle);
        let painted = self.painted;
        // A view that was just mounted can get its width in the frame after.
        self.reveal.take_if(|reveal| {
            reveal.offset = painted;
            std::mem::replace(&mut reveal.was_placed, true) && !unsettled
        });
        unsettled || self.is_revealing()
    }

    /// True when the layout shows a gap, or a scroll bar for heights that
    /// turned out to be wrong.
    fn measure(&mut self, handle: &ScrollHandle) -> bool {
        if !self.is_partial() {
            return false;
        }
        let bounds = handle.bounds();
        let (width, page) = (logical(bounds.size.width), logical(bounds.size.height));
        if (width - self.width).abs() > 0.5 {
            self.forget();
            self.width = width;
        }
        if self.heights.known.len() > self.keys.len() * 2 {
            self.forget();
        }
        let (mut bare, mut learned) = (false, false);
        for (child, row) in self.children.iter().enumerate() {
            let Some((top, bottom)) = self.place(handle, child) else {
                continue;
            };
            match row {
                Some(row) => {
                    let (key, length) = (&self.keys[*row], self.lengths[*row]);
                    learned |= self.heights.measure(key, length, bottom - top);
                    self.measured[*row] = Some(bottom - top);
                }
                None => bare |= bottom > 0.5 && top < page - 0.5,
            }
        }
        let total = self.ruler(page).total();
        let wrong = (total - self.total).abs() > self.total * 0.02;
        if learned || !bare && !wrong {
            self.retries = 0;
            return bare || wrong;
        }
        self.retries += 1;
        self.retries < 8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scroll_before_the_next_frame_ends_a_reveal() {
        let keys = ["a".to_owned(), "b".to_owned()];
        let (mut rows, handle) = (RowWindow::default(), ScrollHandle::new());
        rows.ask_for("b".into(), ScrollAlign::Top, &handle);
        assert_eq!(rows.row_to_reveal(&keys, &handle), Some(1));
        handle.set_offset(gpui::point(px(0.), px(-40.)));
        assert_eq!(rows.row_to_reveal(&keys, &handle), None);
        assert!(!rows.is_revealing());
    }
}
