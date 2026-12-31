// In a grid.
pub const HOVER_MARGIN: f32 = 12.0;
// Where the next card is closer than that.
pub const NEAR_MARGIN: f32 = 6.0;
// What the background leaves free up to the next card, and around the button at its edge.
const CLEAR: f32 = 2.0;
// With this, the three dots end right where the picture does.
const MORE_REACH: f32 = 10.0;

// How far a card's hover background reaches past the card.
#[derive(Clone, Copy)]
pub struct Margin {
    pub around: f32,
    pub top: f32,
    // On the side where a line of text ends.
    pub end: f32,
    // How far the button with the three dots reaches past the card there. That part belongs to the card.
    pub reach: f32,
}

impl Margin {
    pub const ROW: Self = Self::even(HOVER_MARGIN);
    pub const NEAR: Self = Self::even(NEAR_MARGIN);
    // With a button of the page right beside it.
    pub const BESIDE_BUTTON: Self = Self { end: CLEAR, ..Self::ROW };

    pub const fn even(around: f32) -> Self {
        Self { around, top: around, end: around, reach: 0.0 }
    }

    // For cards side by side, with their button under the picture.
    pub fn in_grid(gap: f32) -> Self {
        let around = (gap - CLEAR).min(HOVER_MARGIN);
        Self { reach: (around - CLEAR).min(MORE_REACH), ..Self::even(around) }
    }

    // For a card with only this much room up to what is above it.
    pub fn below(self, room: f32) -> Self {
        Self { top: (room - CLEAR).clamp(0.0, self.top), ..self }
    }
}
