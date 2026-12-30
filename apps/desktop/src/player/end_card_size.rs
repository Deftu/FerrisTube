use gpui::{Div, Styled, px};

#[derive(Clone, Copy)]
pub struct Type {
    pub size: f32,
    pub line: f32,
}

// How large the parts of an end card are. The website has a set of sizes for each width of the player.
#[derive(Clone, Copy)]
pub struct CardSize {
    pub text: f32,
    pub title: Type,
    pub title_lines: usize,
    pub title_side: f32,
    pub title_top: f32,
    pub length_inset: f32,
    pub details: Type,
    pub link: f32,
    // Of the text beside a channel or a link, and its margins towards the card and away from it.
    pub panel: f32,
    pub near: f32,
    pub far: f32,
    // How far the panel's background reaches past the text and the card.
    pub spread: f32,
    pub icon: f32,
    pub icon_inset: f32,
    pub glyph: f32,
    pub count_height: f32,
    pub count_top: f32,
    pub count_left: f32,
    pub count_text: f32,
}

const SMALLEST: CardSize = CardSize {
    text: 12.0,
    title: Type { size: 12.0, line: 14.0 },
    title_lines: 1,
    title_side: 8.0,
    title_top: 6.0,
    length_inset: 4.0,
    details: Type { size: 12.0, line: 14.0 },
    link: 12.0,
    panel: 115.0,
    near: 8.0,
    far: 0.0,
    spread: 8.0,
    icon: 24.0,
    icon_inset: 2.0,
    glyph: 20.0,
    count_height: 24.0,
    count_top: 2.0,
    count_left: 8.0,
    count_text: 32.0,
};
const AT_426: CardSize = CardSize { near: 12.0, far: 4.0, icon_inset: 4.0, ..SMALLEST };
const AT_470: CardSize = CardSize { title_lines: 2, panel: 136.0, ..AT_426 };
const AT_640: CardSize =
    CardSize { title: Type { size: 13.0, line: 15.0 }, near: 16.0, far: 8.0, icon_inset: 8.0, ..AT_470 };
const AT_853: CardSize = CardSize {
    text: 14.0,
    title: Type { size: 15.0, line: 18.0 },
    title_side: 12.0,
    title_top: 10.0,
    length_inset: 6.0,
    details: Type { size: 15.0, line: 18.0 },
    panel: 176.0,
    icon: 32.0,
    glyph: 24.0,
    count_height: 32.0,
    count_top: 4.0,
    count_text: 40.0,
    ..AT_640
};
const AT_1280: CardSize = CardSize {
    text: 18.0,
    title: Type { size: 21.0, line: 24.0 },
    title_lines: 2,
    title_side: 20.0,
    title_top: 18.0,
    length_inset: 12.0,
    details: Type { size: 18.0, line: 21.0 },
    link: 18.0,
    panel: 264.0,
    near: 32.0,
    far: 16.0,
    spread: 16.0,
    icon: 40.0,
    icon_inset: 10.0,
    glyph: 32.0,
    count_height: 40.0,
    count_top: 8.0,
    count_left: 10.0,
    count_text: 46.0,
};
const AT_1920: CardSize = CardSize {
    text: 28.0,
    title: Type { size: 32.0, line: 38.0 },
    length_inset: 20.0,
    details: Type { size: 28.0, line: 34.0 },
    link: 28.0,
    panel: 392.0,
    near: 48.0,
    far: 24.0,
    spread: 24.0,
    icon: 62.0,
    icon_inset: 20.0,
    glyph: 56.0,
    count_height: 56.0,
    count_top: 12.0,
    count_left: 12.0,
    count_text: 56.0,
    ..AT_1280
};
const SIZES: [(f32, &CardSize); 6] =
    [(1920.0, &AT_1920), (1280.0, &AT_1280), (853.0, &AT_853), (640.0, &AT_640), (470.0, &AT_470), (426.0, &AT_426)];

impl Type {
    pub fn set(self, text: Div) -> Div {
        text.text_size(px(self.size)).line_height(px(self.line))
    }
}

impl CardSize {
    pub fn at(player_width: f32) -> &'static Self {
        SIZES.iter().find(|(from, _)| player_width >= *from).map_or(&SMALLEST, |(_, size)| size)
    }
}
