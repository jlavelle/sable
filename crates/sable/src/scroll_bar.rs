//! The thumb of a scrolling area, along either axis. It reads the scroll
//! handle after layout, so a wheel, the caret and the keys all move it.
use std::{cell::Cell, rc::Rc};

use crate::scale::{logical, px};
use gpui::{
    App, Bounds, DispatchPhase, Hsla, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent,
    Pixels, RenderOnce, ScrollHandle, SharedString, Window, canvas, div, fill, point, prelude::*,
    size,
};

use crate::{modal_shell::selection, theme::ThemeExt as _};

/// Room for a sideways bar below its text.
pub(crate) const SIDEWAYS_HEIGHT: f32 = 14.;
const VERTICAL_WIDTH: f32 = 6.;
/// How far a press may miss a vertical bar on its inner side.
const REACH: f32 = 4.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Across,
    Down,
}

#[derive(IntoElement)]
pub(crate) struct ScrollBar {
    id: SharedString,
    handle: ScrollHandle,
    axis: Axis,
    focused: bool,
    /// Color of the thumb at rest.
    color: Option<Hsla>,
    /// The size of one column of the text it moves.
    advance: f32,
}

impl ScrollBar {
    pub(crate) fn sideways(id: SharedString, handle: ScrollHandle, advance: f32) -> Self {
        Self {
            id,
            handle,
            axis: Axis::Across,
            focused: false,
            color: None,
            advance,
        }
    }

    pub(crate) fn vertical(id: &str, handle: ScrollHandle) -> Self {
        Self {
            id: SharedString::from(id.to_owned()),
            handle,
            axis: Axis::Down,
            focused: false,
            color: None,
            advance: 0.,
        }
    }

    pub(crate) fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub(crate) fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

#[derive(Clone)]
struct Drag {
    handle: ScrollHandle,
    axis: Axis,
    /// Where on the thumb the pointer holds it.
    grab: Rc<Cell<Option<f32>>>,
}

impl Drag {
    fn thumb(&self) -> Option<Thumb> {
        let (view, max, offset) = match self.axis {
            Axis::Across => (
                self.handle.bounds().size.width,
                self.handle.max_offset().x,
                self.handle.offset().x,
            ),
            Axis::Down => (
                self.handle.bounds().size.height,
                self.handle.max_offset().y,
                self.handle.offset().y,
            ),
        };
        Thumb::new(logical(view), logical(max).abs(), -logical(offset))
    }

    fn along(&self, at: gpui::Point<Pixels>) -> f32 {
        let area = self.handle.bounds();
        logical(match self.axis {
            Axis::Across => at.x - area.left(),
            Axis::Down => at.y - area.top(),
        })
    }

    fn press(&self, at: gpui::Point<Pixels>, window: &mut Window) -> bool {
        let Some(thumb) = self.thumb() else {
            return false;
        };
        let along = self.along(at);
        let grab = if (thumb.start..=thumb.start + thumb.length).contains(&along) {
            along - thumb.start
        } else {
            thumb.length / 2.
        };
        self.grab.set(Some(grab));
        self.follow(at, grab, window);
        true
    }

    fn follow(&self, at: gpui::Point<Pixels>, grab: f32, window: &mut Window) {
        let Some(thumb) = self.thumb() else { return };
        let to = px(-thumb.offset(self.along(at) - grab));
        let now = self.handle.offset();
        self.handle.set_offset(match self.axis {
            Axis::Across => point(to, now.y),
            Axis::Down => point(now.x, to),
        });
        window.refresh();
    }

    // Capture moves until release even if the pointer leaves the narrow track.
    fn listen(self, window: &mut Window) {
        let drag = self.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && let Some(grab) = drag.grab.get()
            {
                if event.pressed_button == Some(MouseButton::Left) {
                    drag.follow(event.position, grab, window);
                    cx.stop_propagation();
                } else {
                    drag.grab.set(None);
                    window.refresh();
                }
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && let Some(grab) = self.grab.take()
            {
                self.follow(event.position, grab, window);
                cx.stop_propagation();
            }
        });
    }
}

struct Look {
    track: Hsla,
    thumb: Hsla,
    axis: Axis,
    wide: bool,
    grip: bool,
}

impl Look {
    fn paint(&self, bounds: Bounds<Pixels>, thumb: Option<Thumb>, window: &mut Window) {
        let (length, across) = match self.axis {
            Axis::Across => (bounds.size.width, bounds.center().y + px(2.)),
            Axis::Down => (bounds.size.height, bounds.right() - px(VERTICAL_WIDTH / 2.)),
        };
        let draw = |start: f32, length: f32, width: f32, color| {
            let rect = match self.axis {
                Axis::Across => Bounds::new(
                    point(bounds.left() + px(start), across - px(width / 2.)),
                    size(px(length), px(width)),
                ),
                Axis::Down => Bounds::new(
                    point(across - px(width / 2.), bounds.top() + px(start)),
                    size(px(width), px(length)),
                ),
            };
            fill(rect, color).corner_radii(px(width.min(length) / 2.))
        };
        let track = if self.axis == Axis::Down { 6. } else { 4. };
        window.paint_quad(draw(0., logical(length), track, self.track));
        let Some(thumb) = thumb else { return };
        let width = if self.wide { 6. } else { 4. };
        window.paint_quad(draw(thumb.start, thumb.length, width, self.thumb));
        if self.grip && thumb.length >= 8. {
            for step in [-2., 1.] {
                let start = thumb.start + thumb.length / 2. + step;
                window.paint_quad(draw(start, 1., 4., self.track));
            }
        }
    }
}

impl RenderOnce for ScrollBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("scroll-bar:{}", self.id));
        let grab = window.use_keyed_state(key, cx, |_, _| Rc::new(Cell::new(None)));
        let drag = Drag {
            handle: self.handle.clone(),
            axis: self.axis,
            grab: grab.read(cx).clone(),
        };
        let pressed = drag.clone();
        let body =
            div()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    if pressed.press(event.position, window) {
                        cx.stop_propagation();
                    }
                });
        let (body, axis) = (body, self.axis);
        let bar = canvas(
            move |bounds, window, _| match axis {
                Axis::Across => {
                    selection::sideways_bar(&self.id, &self.handle, self.advance, bounds, window)
                }
                Axis::Down => self.focused,
            },
            move |bounds, focused, window, cx| {
                let colors = &cx.theme().colors;
                let held = drag.grab.get().is_some();
                let look = Look {
                    track: colors.bg_sunken,
                    thumb: if focused {
                        colors.focus
                    } else {
                        self.color.unwrap_or(colors.accent)
                    },
                    axis,
                    wide: focused || held,
                    grip: focused,
                };
                look.paint(bounds, drag.thumb(), window);
                drag.listen(window);
            },
        )
        .absolute()
        .inset_0();
        match axis {
            Axis::Across => body
                .w_full()
                .h(px(SIDEWAYS_HEIGHT))
                .flex_shrink_0()
                .relative()
                .child(bar),
            Axis::Down => div()
                .w(px(VERTICAL_WIDTH))
                .h_full()
                .flex_shrink_0()
                .relative()
                .child(
                    body.absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .left(px(-REACH))
                        .child(bar),
                ),
        }
    }
}

struct Thumb {
    length: f32,
    start: f32,
    travel: f32,
    max: f32,
}

impl Thumb {
    fn new(view: f32, max: f32, offset: f32) -> Option<Self> {
        if view <= 1. || max <= 0.5 {
            return None;
        }
        let length = (view * view / (view + max)).max(24.).min(view - 1.);
        let travel = view - length;
        Some(Self {
            length,
            start: travel * (offset / max).clamp(0., 1.),
            travel,
            max,
        })
    }

    fn offset(&self, start: f32) -> f32 {
        (start / self.travel).clamp(0., 1.) * self.max
    }
}

#[cfg(test)]
mod tests {
    use super::Thumb;

    #[test]
    fn track_represents_the_visible_fraction_and_reaches_both_ends() {
        assert!(Thumb::new(600., 0., 0.).is_none());
        for (view, max) in [(600., 200.), (80., 4000.), (16., 400.)] {
            let thumb = Thumb::new(view, max, max * 0.5).unwrap();
            assert!((thumb.offset(thumb.start) - max * 0.5).abs() < 0.01);
            assert_eq!(thumb.offset(-10.), 0.);
            assert_eq!(thumb.offset(view), max);
            let end = Thumb::new(view, max, max + 900.).unwrap();
            assert_eq!(end.start + end.length, view);
        }
        let mid = Thumb::new(600., 200., 100.).unwrap();
        assert_eq!((mid.length, mid.start), (450., 75.));
    }
}
