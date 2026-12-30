use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{App, Corners, Edges, Point, Style, TextAlign, Window};

/// The side that lines, rows and columns start on.
///
/// Everything inside an element that is laid out from right to left is the mirror image of what it
/// would be otherwise: children, margins, padding, borders, corners, insets and gradients. `left`
/// then means the side where things start. Pictures, videos and what a `canvas` paints stay as
/// they are, and so do positions of the mouse.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Direction {
    /// As in English.
    #[default]
    LeftToRight,
    /// As in Arabic and Hebrew.
    RightToLeft,
}

impl Direction {
    /// Whether things start on the right.
    pub fn is_rtl(self) -> bool {
        self == Self::RightToLeft
    }

    pub(crate) fn align(self, align: TextAlign) -> TextAlign {
        match align {
            TextAlign::Left if self.is_rtl() => TextAlign::Right,
            TextAlign::Right if self.is_rtl() => TextAlign::Left,
            align => align,
        }
    }

    pub(crate) fn edges<T: Clone + Default + std::fmt::Debug + PartialEq>(
        self,
        edges: Edges<T>,
    ) -> Edges<T> {
        if !self.is_rtl() {
            return edges;
        }
        Edges {
            left: edges.right,
            right: edges.left,
            ..edges
        }
    }

    pub(crate) fn corners<T: Clone + Default + std::fmt::Debug + PartialEq>(
        self,
        corners: Corners<T>,
    ) -> Corners<T> {
        if !self.is_rtl() {
            return corners;
        }
        Corners {
            top_left: corners.top_right,
            top_right: corners.top_left,
            bottom_right: corners.bottom_left,
            bottom_left: corners.bottom_right,
        }
    }

    /// Turns a distance that counts from the start into one on the screen, and back.
    pub fn distance<
        T: Clone + Default + std::fmt::Debug + PartialEq + std::ops::Neg<Output = T>,
    >(
        self,
        distance: Point<T>,
    ) -> Point<T> {
        if !self.is_rtl() {
            return distance;
        }
        Point {
            x: -distance.x,
            y: distance.y,
        }
    }
}

impl App {
    /// The direction of everything that doesn't have its own.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Sets the direction of all windows, except for elements that have their own.
    pub fn set_direction(&mut self, direction: Direction) {
        if self.direction != direction {
            self.direction = direction;
            self.refresh_windows();
        }
    }
}

impl Window {
    /// The direction of the element that is being laid out or painted.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Whether that element starts on the right.
    pub fn is_rtl(&self) -> bool {
        self.direction.is_rtl()
    }

    pub(crate) fn direction_of(&self, style: &Style) -> Direction {
        style.text.direction.unwrap_or(self.direction)
    }
}
