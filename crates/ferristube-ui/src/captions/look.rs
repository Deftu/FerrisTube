use ferristube_innertube::{CaptionEdge, CaptionFont, CaptionStyle};
use gpui::{Hsla, rgb};
use serde::{Deserialize, Serialize};

const NO_EDGE: u32 = 0;
const SHADOW: u32 = 0x222222;

// What the settings file holds about captions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedCaptions {
    // Nothing until the person has switched them, so that YouTube's advice for the video applies.
    pub is_on: Option<bool>,
    // The code of the last one that was picked.
    pub language: Option<String>,
    pub is_translated: bool,
    // Whether captions that YouTube made by itself also start with the video.
    pub includes_auto_generated: bool,
    pub look: CaptionLook,
}

impl Default for SavedCaptions {
    fn default() -> Self {
        Self {
            is_on: None,
            language: None,
            is_translated: false,
            includes_auto_generated: true,
            look: CaptionLook::default(),
        }
    }
}

// The options on the website, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookOption {
    Font,
    Color,
    Size,
    Background,
    BackgroundOpacity,
    Window,
    WindowOpacity,
    Edge,
    Opacity,
}

// Sizes and opacities are in percent, colors are 0xRRGGBB, fonts and edges have the website's numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionLook {
    font: u32,
    color: u32,
    size: u32,
    background: u32,
    background_opacity: u32,
    window: u32,
    window_opacity: u32,
    edge: u32,
    opacity: u32,
    // The ones that the captions' own style can't change.
    pub fixed: Vec<LookOption>,
}

impl Default for CaptionLook {
    fn default() -> Self {
        Self {
            font: 4,
            color: 0xffffff,
            size: 100,
            background: 0x080808,
            background_opacity: 75,
            window: 0x080808,
            window_opacity: 0,
            edge: NO_EDGE,
            opacity: 100,
            fixed: Vec::new(),
        }
    }
}

const FONTS: &[(u32, &str)] = &[
    (1, "Monospaced Serif"),
    (2, "Proportional Serif"),
    (3, "Monospaced Sans-Serif"),
    (4, "Proportional Sans-Serif"),
    (5, "Casual"),
    (6, "Cursive"),
    (7, "Small Capitals"),
];
const COLORS: &[(u32, &str)] = &[
    (0xffffff, "White"),
    (0xffff00, "Yellow"),
    (0x00ff00, "Green"),
    (0x00ffff, "Cyan"),
    (0x0000ff, "Blue"),
    (0xff00ff, "Magenta"),
    (0xff0000, "Red"),
    (0x080808, "Black"),
];
const SIZES: &[(u32, &str)] =
    &[(50, "50%"), (75, "75%"), (100, "100%"), (150, "150%"), (200, "200%"), (300, "300%"), (400, "400%")];
const OPACITIES: &[(u32, &str)] = &[(0, "0%"), (25, "25%"), (50, "50%"), (75, "75%"), (100, "100%")];
const EDGES: &[(u32, &str)] = &[(NO_EDGE, "None"), (4, "Drop Shadow"), (1, "Raised"), (2, "Depressed"), (3, "Outline")];

impl LookOption {
    pub const ALL: [Self; 9] = [
        Self::Font,
        Self::Color,
        Self::Size,
        Self::Background,
        Self::BackgroundOpacity,
        Self::Window,
        Self::WindowOpacity,
        Self::Edge,
        Self::Opacity,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Font => "Font family",
            Self::Color => "Font color",
            Self::Size => "Font size",
            Self::Background => "Background color",
            Self::BackgroundOpacity => "Background opacity",
            Self::Window => "Window color",
            Self::WindowOpacity => "Window opacity",
            Self::Edge => "Character edge style",
            Self::Opacity => "Font opacity",
        }
    }

    pub fn choices(self) -> &'static [(u32, &'static str)] {
        match self {
            Self::Font => FONTS,
            Self::Color | Self::Background | Self::Window => COLORS,
            Self::Size => SIZES,
            Self::BackgroundOpacity | Self::WindowOpacity => OPACITIES,
            // Text that can't be seen isn't offered.
            Self::Opacity => &OPACITIES[1..],
            Self::Edge => EDGES,
        }
    }
}

// How one piece of text is drawn, once the captions and the person have both been asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub font: CaptionFont,
    // 1 is the normal size.
    pub size: f32,
    pub color: Hsla,
    pub background: Hsla,
    pub edge: Option<CaptionEdge>,
    pub edge_color: Hsla,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
}

impl CaptionLook {
    fn value(&self, option: LookOption) -> u32 {
        match option {
            LookOption::Font => self.font,
            LookOption::Color => self.color,
            LookOption::Size => self.size,
            LookOption::Background => self.background,
            LookOption::BackgroundOpacity => self.background_opacity,
            LookOption::Window => self.window,
            LookOption::WindowOpacity => self.window_opacity,
            LookOption::Edge => self.edge,
            LookOption::Opacity => self.opacity,
        }
    }

    pub fn set(&mut self, option: LookOption, value: u32) {
        *match option {
            LookOption::Font => &mut self.font,
            LookOption::Color => &mut self.color,
            LookOption::Size => &mut self.size,
            LookOption::Background => &mut self.background,
            LookOption::BackgroundOpacity => &mut self.background_opacity,
            LookOption::Window => &mut self.window,
            LookOption::WindowOpacity => &mut self.window_opacity,
            LookOption::Edge => &mut self.edge,
            LookOption::Opacity => &mut self.opacity,
        } = value;
    }

    // The settings file can hold a value that isn't one of the choices.
    pub fn chosen(&self, option: LookOption) -> (u32, &'static str) {
        let find = |value| option.choices().iter().find(|(known, _)| *known == value).copied();
        find(self.value(option)).or_else(|| find(Self::default().value(option))).unwrap_or(option.choices()[0])
    }

    // Moves on to the next choice. Past the last one it starts over, or stays where it is.
    pub fn step(&mut self, option: LookOption, is_up: bool, starts_over: bool) {
        let (choices, chosen) = (option.choices(), self.chosen(option).0);
        let index = choices.iter().position(|(value, _)| *value == chosen).unwrap_or(0);
        let next = if is_up { index + 1 } else { index.wrapping_sub(1) };
        let next = choices.get(next).or_else(|| choices.first().filter(|_| starts_over));
        if let Some((value, _)) = next {
            self.set(option, *value);
        }
    }

    pub fn is_fixed(&self, option: LookOption) -> bool {
        self.fixed.contains(&option)
    }

    pub fn fix(&mut self, option: LookOption, is_fixed: bool) {
        self.fixed.retain(|known| *known != option);
        if is_fixed {
            self.fixed.push(option);
        }
    }

    pub fn window(&self) -> Hsla {
        self.color_of(LookOption::Window, None).opacity(self.share_of(LookOption::WindowOpacity, None))
    }

    pub fn ink(&self, style: &CaptionStyle) -> Ink {
        let opacity = self.share_of(LookOption::Opacity, style.opacity);
        let own_edge = style.edge.filter(|_| !self.is_fixed(LookOption::Edge));
        let own_size = if self.is_fixed(LookOption::Size) { 1.0 } else { style.size };
        let own_font = style.font.filter(|_| !self.is_fixed(LookOption::Font));
        Ink {
            font: own_font.unwrap_or(match self.chosen(LookOption::Font).0 {
                1 => CaptionFont::MonospacedSerif,
                2 => CaptionFont::ProportionalSerif,
                3 => CaptionFont::MonospacedSansSerif,
                5 => CaptionFont::Casual,
                6 => CaptionFont::Cursive,
                7 => CaptionFont::SmallCapitals,
                _ => CaptionFont::ProportionalSansSerif,
            }),
            // Each step on the website is a quarter of the normal size, whatever its label says.
            size: own_size
                * match self.chosen(LookOption::Size).0 {
                    50 => 0.5,
                    75 => 0.75,
                    150 => 1.25,
                    200 => 1.5,
                    300 => 1.75,
                    400 => 2.0,
                    _ => 1.0,
                },
            color: self.color_of(LookOption::Color, style.color).opacity(opacity),
            background: self
                .color_of(LookOption::Background, style.background)
                .opacity(self.share_of(LookOption::BackgroundOpacity, style.background_opacity)),
            edge: own_edge.or(match self.chosen(LookOption::Edge).0 {
                1 => Some(CaptionEdge::HardShadow),
                2 => Some(CaptionEdge::Bevel),
                3 => Some(CaptionEdge::Outline),
                4 => Some(CaptionEdge::SoftShadow),
                _ => None,
            }),
            edge_color: Hsla::from(rgb(style.edge_color.filter(|_| own_edge.is_some()).unwrap_or(SHADOW)))
                .opacity(opacity),
            is_bold: style.is_bold,
            is_italic: style.is_italic,
            is_underlined: style.is_underlined,
        }
    }

    fn color_of(&self, option: LookOption, own: Option<u32>) -> Hsla {
        rgb(own.filter(|_| !self.is_fixed(option)).unwrap_or(self.chosen(option).0)).into()
    }

    fn share_of(&self, option: LookOption, own: Option<f32>) -> f32 {
        own.filter(|_| !self.is_fixed(option)).unwrap_or(self.chosen(option).0 as f32 / 100.0)
    }
}
