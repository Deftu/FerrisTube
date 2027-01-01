use ferristube_look::theme::Theme;
use ferristube_setup_sys::{Contrast, Desk};
use gpui::{App, Hsla, Rgba, WindowAppearance, rgb};

// The logo's own.
const LOGO: u32 = 0xf4511e;

// The app's colours, or those of Windows' contrast theme.
pub struct Colors {
    pub theme: Theme,
    pub contrast: Option<Contrast>,
}

impl Colors {
    pub fn new(desk: &Desk, cx: &App) -> Self {
        let contrast = desk.contrast;
        let theme = Theme::new(if desk.is_dark { WindowAppearance::Dark } else { WindowAppearance::Light }, cx);
        let theme = match contrast {
            None => theme,
            Some(contrast) => Theme {
                background: rgb(contrast.background),
                text: rgb(contrast.text),
                text_secondary: rgb(contrast.text),
                chip: rgb(contrast.button),
                chip_hover: rgb(contrast.button),
                outline: rgb(contrast.text),
                menu: rgb(contrast.background),
                inverse: rgb(contrast.chosen),
                inverse_text: rgb(contrast.chosen_text),
                link: rgb(contrast.link),
                ..theme
            },
        };
        Self { theme, contrast }
    }

    pub fn logo(&self, is_gone: bool) -> Hsla {
        match self.contrast {
            Some(contrast) => rgb(if is_gone { contrast.quiet_text } else { contrast.text }).into(),
            None if is_gone => over(self.theme.chip_hover, self.theme.background).into(),
            None => rgb(LOGO).into(),
        }
    }
}

// The logo is made of shapes that lie over each other, so its colour can't be see-through.
fn over(color: Rgba, background: Rgba) -> Rgba {
    background.blend(color)
}
