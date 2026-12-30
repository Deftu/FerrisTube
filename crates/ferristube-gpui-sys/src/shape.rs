// A window that is a picture of one shape with a strip above it, in the units of what is inside of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    // The picture's width divided by its height.
    pub ratio: f32,
    pub strip: f32,
    // Of the picture.
    pub smallest_width: f32,
}

// How wide something beside the picture can be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widths {
    pub smallest: f32,
    pub wanted: f32,
    pub largest: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

// What a window with a shape of its own is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Free,
    // Somebody moves or resizes it right now.
    Held,
    // The system decides its size: maximized, snapped, minimized, or not in its place yet.
    Fixed,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}
