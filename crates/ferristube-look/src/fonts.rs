use std::borrow::Cow;

use gpui::{App, FontWeight, Styled};

const HEADLINE: &str = "Roboto Condensed";
// Has only `PICTURE`, which is empty and wide enough for an emoji with a little room on both sides.
pub const PICTURES: &str = "FerrisTube Pictures";
pub const PICTURE: &str = "\u{fffc}";

macro_rules! font {
    ($file:literal) => {
        Cow::Borrowed(include_bytes!(concat!("../assets/fonts/", $file)).as_slice())
    };
}

pub fn load(cx: &App) {
    let fonts = vec![
        font!("Roboto-Regular.ttf"),
        font!("Roboto-Medium.ttf"),
        font!("Roboto-Bold.ttf"),
        font!("RobotoCondensed-SemiBold.ttf"),
        font!("FerrisTubePictures.ttf"),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::warn!("couldn't load the fonts: {error:#}");
    }
}

pub trait Headline: Styled + Sized {
    fn headline(self) -> Self {
        self.font_family(HEADLINE).font_weight(FontWeight::SEMIBOLD)
    }
}

impl<T: Styled> Headline for T {}
