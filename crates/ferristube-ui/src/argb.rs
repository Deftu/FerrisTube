use gpui::{Rgba, rgba};

// How YouTube writes the colours of what people paid for: 0xAARRGGBB.
pub fn color(argb: u32) -> Rgba {
    rgba(argb.rotate_left(8))
}

// Black or white, for text that comes without a colour of its own.
pub fn readable_on(argb: u32) -> u32 {
    let [_, red, green, blue] = argb.to_be_bytes().map(u32::from);
    let light = (red * 299 + green * 587 + blue * 114) / 1000;
    if light > 150 { 0xff00_0000 } else { 0xffff_ffff }
}
