//! The sideways position of a source that does not wrap.
use super::*;
use gpui::point;

#[derive(Clone, Default)]
pub(super) struct Pan {
    pub handle: ScrollHandle,
    request: Option<(usize, Pixels)>,
}

impl Pan {
    pub fn request(&mut self, column: usize, advance: Pixels) {
        let x = match self.request {
            Some((last, width)) if last == column => {
                if width == advance {
                    return;
                }
                self.handle.offset().x * (advance / width)
            }
            _ => -advance * column as f32,
        };
        self.handle.set_offset(point(x, px(0.)));
        self.request = Some((column, advance));
    }
}
