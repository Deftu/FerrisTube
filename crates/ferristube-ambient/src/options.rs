use ferristube_extension::Options;

use crate::INFO;

// The options in the form the app reads them. 1 is 100%.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambient {
    pub spread: f32,
    pub blur: f32,
    pub edge: f32,
    pub fade_start: f32,
    pub fade_curve: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    // In seconds.
    pub fade_time: f32,
    pub fills_bars: bool,
    pub in_default_view: bool,
    pub in_theater: bool,
    pub in_full_screen: bool,
    pub in_light_theme: bool,
    pub text_shade: f32,
}

impl Ambient {
    pub fn read(options: &Options) -> Self {
        let is_on = |id| options.is_on(&INFO, id);
        let part = |id| (options.number(&INFO, id) / 100.0) as f32;
        Self {
            spread: part("spread"),
            blur: part("blur"),
            edge: part("edge"),
            fade_start: part("fade-start"),
            fade_curve: part("fade-curve"),
            brightness: part("brightness"),
            contrast: part("contrast"),
            saturation: part("saturation"),
            fade_time: options.number(&INFO, "fade-time") as f32,
            fills_bars: is_on("fill-bars"),
            in_default_view: is_on("default-view"),
            in_theater: is_on("theater"),
            in_full_screen: is_on("full-screen"),
            in_light_theme: is_on("light-theme"),
            text_shade: part("text-shade"),
        }
    }
}
