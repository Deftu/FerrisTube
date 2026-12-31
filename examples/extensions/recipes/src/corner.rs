use crate::ferristube::extension::picture::{Cause, CutOut, WatchedArea};
use crate::ferristube::extension::types::Area;
use crate::ferristube::extension::{log, picture};

const CORNER: u32 = 1;

// The upper left corner, a tenth of the picture each way.
pub fn watch() {
    let corner = WatchedArea {
        id: CORNER,
        area: Area { x: 0.0, y: 0.0, width: 0.1, height: 0.1 },
        columns: 16,
        rows: 9,
        threshold: 24.0,
        pause: 1.0,
        again: None,
    };
    if let Err(refusal) = picture::watch(&[corner]) {
        log::write(&format!("The corner can't be watched: {refusal:?}"));
    }
}

pub fn see(cut_out: CutOut, pixels: &[u8]) {
    if cut_out.id != CORNER || cut_out.cause == Cause::First {
        return;
    }
    // Red, green and blue of each pixel, one after the other.
    let sum: usize = pixels.iter().copied().map(usize::from).sum();
    let brightness = sum / pixels.len().max(1);
    log::write(&format!("At {:.1} s, the corner changed. Its brightness is {brightness} of 255.", cut_out.time));
}
