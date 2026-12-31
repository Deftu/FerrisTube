use ferristube_phone_sys::{Haptic, haptic};
use ferristube_ui::theme::Theme;
use gpui::{App, Hsla, PressLook, StatefulInteractiveElement, Styled, Window};

const STRENGTH: f32 = 0.1;

// What the finger is on lights up, as Android has it.
// A mouse shows a hand there.
pub trait Touchable: StatefulInteractiveElement + Styled {
    // For a row or a card: a light grows from the finger.
    fn ripples(self, theme: &Theme) -> Self {
        self.cursor_pointer().pressed(PressLook { color: Hsla::from(theme.text).opacity(STRENGTH), grows: true })
    }

    // For something round or small, which lights up in its shape.
    fn lights_up(self, theme: &Theme) -> Self {
        self.lights_up_in(theme.text)
    }

    // For a finger that rests on it. The phone lets that be felt.
    fn holds(self, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_long_press(move |_, window, cx| {
            haptic(Haptic::LongPress);
            act(window, cx);
        })
    }

    // With the color of what is written on it, for a button that has the theme's other colors, or lies on a picture.
    fn lights_up_in(self, text: impl Into<Hsla>) -> Self {
        let color: Hsla = text.into();
        self.cursor_pointer().pressed(PressLook { color: color.opacity(STRENGTH * 1.5), grows: false })
    }
}

impl<T: StatefulInteractiveElement + Styled> Touchable for T {}
