use gpui::{Bounds, Pixels, Window};

// Only Android can do it so far.
pub fn blur_below(_: &mut Window, _: Bounds<Pixels>, _: Pixels) -> bool {
    false
}
