//! The factor between the sizes that code names and the pixels on screen.
//!
//! Every size and position in Sable is an `f32` in logical pixels. It becomes
//! [`Pixels`] through [`px`] when it reaches GPUI, and comes back through
//! [`logical`] when GPUI reports a measurement or a pointer position.
use std::cell::Cell;

use gpui::Pixels;

/// The zoom goes from 50% to 200% in steps of 10 points.
pub(crate) const ZOOM_MIN: u16 = 50;
pub(crate) const ZOOM_MAX: u16 = 200;
pub(crate) const ZOOM_STEP: u16 = 10;

thread_local! {
    // GPUI draws every window on one thread, so one factor covers the app.
    static ZOOM: Cell<u16> = const { Cell::new(100) };
    static BASE: Cell<f32> = const { Cell::new(1.) };
}

pub(crate) fn factor() -> f32 {
    f32::from(ZOOM.get()) / 100. * BASE.get()
}

pub(crate) fn zoom_percent() -> u16 {
    ZOOM.get()
}

/// Returns how many times larger everything is drawn than before.
pub(crate) fn set_zoom_percent(percent: u16) -> f32 {
    let before = factor();
    ZOOM.set(percent.clamp(ZOOM_MIN, ZOOM_MAX));
    factor() / before
}

/// Draw everything at `base` times the size that the zoom asks for.
#[cfg(any(test, feature = "testkit"))]
pub(crate) fn reset(base: f32) {
    ZOOM.set(100);
    BASE.set(base);
}

pub(crate) fn px(size: f32) -> Pixels {
    gpui::px(size * factor())
}

/// The width of a line, which stays visible however small the factor.
pub(crate) fn stroke(size: f32) -> Pixels {
    px(size).max(gpui::px(1.))
}

pub(crate) fn logical(size: Pixels) -> f32 {
    f32::from(size) / factor()
}
