use crate::{Shape, Side, Widths};

// What a window keeps to while its size changes. All of it is in the units that the system gives windows.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    ratio: f64,
    strip: f64,
    smallest: f64,
    // The least and the most of what is beside the picture. Nothing is there with zero.
    beside: (f64, f64),
}

// What a change of the size starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    Width,
    Height,
    Both,
}

// How a window's width is shared out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub picture: f64,
    pub beside: f64,
}

impl Shape {
    pub fn scaled(self, scale: f32) -> Self {
        Self { ratio: self.ratio, strip: self.strip * scale, smallest_width: self.smallest_width * scale }
    }
}

impl Widths {
    pub fn scaled(self, scale: f32) -> Self {
        Self { smallest: self.smallest * scale, wanted: self.wanted * scale, largest: self.largest * scale }
    }
}

impl Sizes {
    pub fn new(shape: Shape, beside: Option<Widths>) -> Self {
        Self {
            ratio: shape.ratio.into(),
            strip: f64::from(shape.strip).round(),
            smallest: shape.smallest_width.into(),
            beside: beside.map_or((0.0, 0.0), |widths| (widths.smallest.into(), widths.largest.into())),
        }
    }

    pub fn parts(self, width: f64, height: f64) -> Parts {
        if self.beside.1 == 0.0 {
            return Parts { picture: width, beside: 0.0 };
        }
        let picture = ((height - self.strip) * self.ratio).round().clamp(0.0, width);
        Parts { picture, beside: width - picture }
    }

    // `old` is what the window had when its size began to change, and `room` is the most it can take.
    pub fn resized(self, follow: Follow, (width, height): (f64, f64), old: Parts, room: (f64, f64)) -> Parts {
        let (least, most) = self.beside;
        let by_height = (height - self.strip) * self.ratio;
        let picture = match follow {
            Follow::Height => by_height,
            Follow::Both if most > 0.0 => by_height,
            Follow::Both => by_height.max(width),
            // What is beside the picture takes the change, as far as it can.
            Follow::Width => old.picture.max(width - most).min(width - least),
        };
        let largest = (room.0 - least).min((room.1 - self.strip) * self.ratio);
        let picture = picture.max(self.smallest).min(largest).round();
        let beside = if follow == Follow::Height { old.beside } else { width - picture };
        Parts { picture, beside: beside.min(room.0 - picture).min(most).max(least).round() }
    }

    pub fn size(self, parts: Parts) -> (f64, f64) {
        (parts.picture + parts.beside, (parts.picture / self.ratio).round() + self.strip)
    }

    pub fn smallest(self, room: (f64, f64)) -> (f64, f64) {
        self.size(self.resized(Follow::Width, (0.0, 0.0), Parts { picture: 0.0, beside: 0.0 }, room))
    }
}

// Where a window that goes from `start` to `end` gets room for something beside it: on the side that is asked for, else
// on the other one, both times without moving the picture. If neither has enough, the window grows on both.
pub fn widened(
    (start, end): (f64, f64),
    screen: (f64, f64),
    widths: Widths,
    first: Side,
) -> Option<(Side, (f64, f64))> {
    let (smallest, wanted) = (f64::from(widths.smallest).round(), f64::from(widths.wanted).round());
    let room = |side| match side {
        Side::Left => (start - screen.0).max(0.0),
        Side::Right => (screen.1 - end).max(0.0),
    };
    let grown = |side, by: f64, rest: f64| match side {
        Side::Left => (start - by, end + rest),
        Side::Right => (start - rest, end + by),
    };
    let other = first.other();
    if let Some(side) = [first, other].into_iter().find(|&side| room(side) >= wanted) {
        return Some((side, grown(side, wanted, 0.0)));
    }
    let roomier = if room(other) > room(first) { other } else { first };
    if room(roomier) >= smallest {
        return Some((roomier, grown(roomier, room(roomier), 0.0)));
    }
    let beside = (room(first) + room(other)).min(wanted);
    let by = room(first).min(beside);
    (beside >= smallest).then(|| (first, grown(first, by, beside - by)))
}
