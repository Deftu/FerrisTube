use std::f32::consts::PI;

use anyhow::Result;
use ferristube_enhancer::Still;
use ferristube_gpui_sys::Seen;

use crate::screen::Screen;

// Degrees along the longer side, as on the website.
pub const FIELDS: [f32; 2] = [30.0, 120.0];
const STEEPEST: f32 = 90.0;
// How long a view that was let go takes for most of the way that is left, in seconds.
pub const GLIDE_TIME: f32 = 0.28;
// In degrees per second.
pub const SLOWEST: f32 = 1.0;
pub const FASTEST: f32 = 900.0;
// Of a picture of what shows.
const LONGEST_VIEW: f32 = 3840.0;

// Looking around in a video that goes all around the person.
impl Screen {
    // To the right, up and wider, in degrees.
    pub fn turn_view(&self, [right, up, wider]: [f32; 3]) {
        self.change_view(|view| {
            view.yaw = (view.yaw + right + 180.0).rem_euclid(360.0) - 180.0;
            view.pitch = (view.pitch + up).clamp(-STEEPEST, STEEPEST);
            view.field = (view.field + wider).clamp(FIELDS[0], FIELDS[1]);
        });
    }

    // How many degrees belong to a pixel, for whatever drags the view: what is in the middle stays under it. `longer` is
    // the longer side of the picture in the same pixels.
    pub fn view_scale(&self, longer: f32) -> f32 {
        (2.0 * self.view().reach() / longer.max(1.0)).to_degrees()
    }
}

// What the person sees, as large as on screen, or as sharp as the video is there if that's more. `rows` is how many
// pixels tall it is on screen.
pub fn as_seen(still: &Still, seen: &Seen, shown: [f32; 2], rows: f32) -> Result<Still> {
    let shown = shown.map(|side| side * rows / shown[1].max(1.0));
    let longer = shown[0].max(shown[1]).max(2.0);
    let around = seen.sphere.eye[2] * still.width as f32;
    let scale = (seen.view.reach() * around / PI).clamp(longer, LONGEST_VIEW.max(longer)) / longer;
    let [width, height] = shown.map(|side| ((side * scale / 2.0).round() as u32).max(1) * 2);
    let places = seen.sphere.trace(seen.view, [width as usize, height as usize]);
    still.rearranged(width, height, &places)
}
