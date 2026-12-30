use std::time::Duration;

// The light that the edges of a picture throw around it. 1 is 100%, and changes nothing for the last three.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    // Twice as much of the picture's longer side as the light goes beyond it on each side.
    pub spread: f32,
    // The part of the longer side that the light is made of.
    pub edge: f32,
    // Counted from the picture to the end of the spread.
    pub fade_start: f32,
    pub fade_curve: f32,
    pub blur: f32,
    pub fade_time: Duration,
    pub covers_black_bars: bool,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    // Can change with every frame, unlike the others.
    pub opacity: f32,
}
