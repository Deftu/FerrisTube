use gpui::{App, Global, Hsla, Rgba, SharedString, WindowAppearance, rgb, rgba};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    #[default]
    Device,
    Dark,
    Black,
    Light,
}

impl Appearance {
    pub const ALL: [Self; 4] = [Self::Device, Self::Dark, Self::Black, Self::Light];

    pub fn name(self) -> &'static str {
        match self {
            Self::Device => "Use device theme",
            Self::Dark => "Dark theme",
            Self::Black => "Black theme",
            Self::Light => "Light theme",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Device => "Device theme",
            Self::Dark => "Dark",
            Self::Black => "Black",
            Self::Light => "Light",
        }
    }
}

// youtube.com's colours.
#[derive(Clone)]
pub struct Theme {
    pub font: SharedString,
    pub background: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
    pub chip: Rgba,
    pub chip_hover: Rgba,
    pub outline: Rgba,
    pub menu: Rgba,
    pub inverse: Rgba,
    pub inverse_text: Rgba,
    pub link: Rgba,
}

impl Global for Theme {}

pub const BRAND: u32 = 0xff0033;
pub const BRAND_END: u32 = 0xff2791;
pub const AD_PROGRESS: u32 = 0xffcc00;

impl Theme {
    // The one that was chosen, on a device that looks like `device`.
    pub fn chosen(appearance: Appearance, device: WindowAppearance, cx: &App) -> Self {
        match appearance {
            Appearance::Device => Self::new(device, cx),
            Appearance::Dark => Self::new(WindowAppearance::Dark, cx),
            Appearance::Black => Self::black(cx),
            Appearance::Light => Self::new(WindowAppearance::Light, cx),
        }
    }

    // Not one of YouTube's. An OLED screen turns black pixels off.
    fn black(cx: &App) -> Self {
        Self { background: rgb(0x000000), menu: rgb(0x212121), ..Self::new(WindowAppearance::Dark, cx) }
    }

    pub fn new(appearance: WindowAppearance, cx: &App) -> Self {
        let installed = cx.text_system().all_font_names();
        let font = ["Roboto", "Arial"].into_iter().find(|name| installed.iter().any(|font| font == name));
        let font = font.unwrap_or(".SystemUIFont").into();
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                font,
                background: rgb(0x0f0f0f),
                text: rgb(0xf1f1f1),
                text_secondary: rgb(0xaaaaaa),
                chip: rgba(0xffffff1a),
                chip_hover: rgba(0xffffff33),
                outline: rgba(0xffffff33),
                menu: rgb(0x282828),
                inverse: rgb(0xf1f1f1),
                inverse_text: rgb(0x0f0f0f),
                link: rgb(0x3ea6ff),
            },
            _ => Self {
                font,
                background: rgb(0xffffff),
                text: rgb(0x0f0f0f),
                text_secondary: rgb(0x606060),
                chip: rgba(0x0000000d),
                chip_hover: rgba(0x0000001a),
                outline: rgba(0x00000033),
                menu: rgb(0xffffff),
                inverse: rgb(0x0f0f0f),
                inverse_text: rgb(0xffffff),
                link: rgb(0x065fd4),
            },
        }
    }
}

pub fn white(opacity: f32) -> Hsla {
    gpui::white().opacity(opacity)
}

pub fn black(opacity: f32) -> Hsla {
    gpui::black().opacity(opacity)
}
