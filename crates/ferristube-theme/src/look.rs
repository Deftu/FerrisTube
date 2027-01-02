use std::array::from_fn;
use std::sync::Arc;

use crate::color::Color;
use crate::fault::Wanted;
use crate::limits::{
    BLUR, CONTROL, CORNER, DOT, GAP, LAYERS, LETTERS, LETTERS_LINE, LINE, MARGIN, OFF, PILL, SHADOW_WAY, SHADOWS,
    SHARE, SMALL_CONTROL, SMALLEST_LETTERS, SPACING, SPREAD, STATE, SWITCH_WIDTH, TIME, TRACK, WEIGHT,
};
use crate::reader::{FULL, Reader};
use crate::tree::{Node, Value};

// Every value of a theme, worked out for one variant and one kind of device. Lengths are in points, and a corner of
// `FULL` is as round as it can be. A colour that isn't there is clear.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub colors: Colors,
    pub states: States,
    pub letters: Letters,
    pub space: Space,
    pub motion: Motion,
    pub parts: Parts,
    pub(crate) shadows: [Vec<Shadow>; SHADOWS],
}

impl Look {
    pub const FULL: f32 = FULL;

    // By the number that a part has in `shadow`.
    pub fn shadow(&self, level: u8) -> &[Shadow] {
        self.shadows.get(usize::from(level)).map_or(&[], Vec::as_slice)
    }
}

// Writes a struct together with how it's read, so that no name can be in only one of them.
macro_rules! tables {
    ($($(#[$meta:meta])* $name:ident { $($(#[$about:meta])* $field:ident: $type:ty = $read:expr),* $(,)? })*) => {$(
        $(#[$meta])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name { $($(#[$about])* pub $field: $type),* }

        impl $name {
            pub(crate) const NAMES: &[&str] = &[$(stringify!($field)),*];

            pub(crate) fn read<'a>(reader: &mut Reader<'_, 'a>, node: &'a Node) -> Self {
                reader.check_names(node, Self::NAMES);
                Self { $($field: reader.field(node, stringify!($field), $read)),* }
            }
        }
    )*};
}

// The same for colours, which also have to be found by their name.
macro_rules! colors {
    ($($field:ident),* $(,)?) => {
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Colors { $(pub $field: Color),* }

        impl Colors {
            pub(crate) const NAMES: &[&str] = &[$(stringify!($field)),*];

            pub(crate) fn read<'a>(reader: &mut Reader<'_, 'a>, node: &'a Node) -> Self {
                Self { $($field: reader.field(node, stringify!($field), Reader::color)),* }
            }

            pub(crate) fn named(&self) -> Vec<(&'static str, Color)> {
                vec![$((stringify!($field), self.$field)),*]
            }
        }
    };
}

colors! {
    page, bar, rail, box_, box_strong, menu, field, text, quiet, link, line, line_strong, main, on_main, soft,
    soft_strong, on_soft, chosen, on_chosen, control, on_control, mark, on_mark, error, on_error, notice, on_notice,
    played, played_end, focus, shade, phone_ground, phone_card,
}

macro_rules! within {
    ($range:expr) => {
        |reader: &mut Reader, node| reader.number(node, &$range)
    };
}

fn corner(reader: &mut Reader, node: &Node) -> f32 {
    reader.corner(node, &CORNER)
}

fn level(reader: &mut Reader, node: &Node) -> u8 {
    let level = node.number().filter(|level| level.fract() == 0.0 && (0.0..SHADOWS as f64).contains(level));
    level.map_or_else(
        || {
            reader.wanted(node, Wanted::Level);
            0
        },
        |level| level as u8,
    )
}

tables! {
    // How much of the text's colour lies over something. `off` is how much is left of what can't be used.
    States {
        hover: f32 = within!(STATE),
        press: f32 = within!(STATE),
        focus: f32 = within!(STATE),
        drag: f32 = within!(STATE),
        off: f32 = within!(OFF),
    }
    Space {
        page_margin: f32 = within!(MARGIN),
        card_gap: f32 = within!(MARGIN),
        line_gap: f32 = within!(MARGIN),
        box_padding: f32 = within!(MARGIN),
        entry_gap: f32 = within!(MARGIN),
        chip_gap: f32 = within!(MARGIN),
        button_gap: f32 = within!(MARGIN),
    }
    Motion {
        // In milliseconds.
        quick: f32 = within!(TIME),
        usual: f32 = within!(TIME),
        slow: f32 = within!(TIME),
        // The two points of a `cubic-bezier`.
        curve: [f32; 4] = curve,
        leave_curve: [f32; 4] = curve,
        press: Press = Press::read,
    }
    Parts {
        button: Button = Button::read,
        icon_button: IconButton = IconButton::read,
        chip: Chip = Chip::read,
        switch: Switch = Switch::read,
        slider: Slider = Slider::read,
        tick: Tick = Tick::read,
        player_bar: PlayerBar = PlayerBar::read,
        picture: Picture = Picture::read,
        card: Card = Card::read,
        box_: BoxPart = BoxPart::read,
        menu: Menu = Menu::read,
        dialog: Dialog = Dialog::read,
        field: Field = Field::read,
        entry: Entry = Entry::read,
        tabs: Tabs = Tabs::read,
        phone_tabs: PhoneTabs = PhoneTabs::read,
        phone_card: PhoneCard = PhoneCard::read,
        phone_bar: PhoneBar = PhoneBar::read,
        notice: Notice = Notice::read,
        label: Label = Label::read,
        focus: Focus = Focus::read,
    }
    Button {
        height: f32 = within!(CONTROL),
        padding: f32 = within!(MARGIN),
        gap: f32 = within!(GAP),
        corner: f32 = corner,
        press_corner: f32 = corner,
        line_width: f32 = within!(LINE),
        shadow: u8 = level,
        // Lies over the upper edge of `main` and fades to the lower one.
        shine: Color = Reader::color,
        main: Fill = Fill::read,
        soft: Fill = Fill::read,
        plain: Fill = Fill::read,
        outlined: Fill = Fill::read,
        // Below a question.
        dialog: Fill = Fill::read,
    }
    IconButton {
        size: f32 = within!(CONTROL),
        corner: f32 = corner,
        plain: Fill = Fill::read,
    }
    Chip {
        height: f32 = within!(CONTROL),
        padding: f32 = within!(MARGIN),
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        tick: bool = Reader::flag,
        off: Fill = Fill::read,
        on: Fill = Fill::read,
    }
    Switch {
        width: f32 = within!(SWITCH_WIDTH),
        height: f32 = within!(SMALL_CONTROL),
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        thumb_off: f32 = within!(TRACK),
        thumb_on: f32 = within!(TRACK),
        thumb_press: f32 = within!(TRACK),
        thumb_corner: f32 = corner,
        thumb_shadow: u8 = level,
        // A sign in the thumb while it's on.
        tick: bool = Reader::flag,
        off: Track = Track::read,
        on: Track = Track::read,
    }
    Track {
        fill: Color = Reader::color,
        hover: Color = Reader::color,
        thumb: Color = Reader::color,
        line: Color = Reader::color,
    }
    Slider {
        track: f32 = within!(TRACK),
        gap: f32 = within!(GAP),
        corner: f32 = corner,
        thumb_width: f32 = within!(TRACK),
        thumb_height: f32 = within!(TRACK),
        thumb_corner: f32 = corner,
        // The dot at the end.
        stop: f32 = within!(DOT),
        off: Color = Reader::color,
        on: Color = Reader::color,
        thumb: Color = Reader::color,
    }
    Tick {
        size: f32 = within!(TRACK),
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        off: Color = Reader::color,
        on: Color = Reader::color,
        sign: Color = Reader::color,
    }
    // Its colours are `played` and `played_end`. The rest of it lies on the video and is the same in every theme.
    PlayerBar {
        track: f32 = within!(TRACK),
        // While somebody uses it.
        used_track: f32 = within!(TRACK),
        gap: f32 = within!(GAP),
        corner: f32 = corner,
        thumb_width: f32 = within!(TRACK),
        thumb_height: f32 = within!(TRACK),
        thumb_corner: f32 = corner,
        wave: bool = Reader::flag,
    }
    Picture {
        corner: f32 = corner,
        small_corner: f32 = corner,
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
    }
    Card {
        fill: Color = Reader::color,
        hover: Color = Reader::color,
        padding: f32 = within!(MARGIN),
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
        shadow: u8 = level,
    }
    BoxPart {
        fill: Color = Reader::color,
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
        shadow: u8 = level,
    }
    Menu {
        fill: Color = Reader::color,
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
        shadow: u8 = level,
        entry_height: f32 = within!(CONTROL),
        entry_corner: f32 = corner,
        // Between an entry and the edge of the menu.
        side: f32 = within!(GAP),
        entry: Fill = Fill::read,
    }
    Dialog {
        fill: Color = Reader::color,
        corner: f32 = corner,
        sheet_corner: f32 = corner,
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
        shadow: u8 = level,
        padding: f32 = within!(MARGIN),
        button_height: f32 = within!(CONTROL),
    }
    Field {
        fill: Color = Reader::color,
        height: f32 = within!(CONTROL),
        corner: f32 = corner,
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
        focus_line: Color = Reader::color,
        // Behind the button at its end.
        button: Color = Reader::color,
    }
    // A row of the guide. These are the colours of the open page, and the others only have `hover`.
    Entry {
        height: f32 = within!(CONTROL),
        corner: f32 = corner,
        fill: Color = Reader::color,
        text: Color = Reader::color,
        line: Color = Reader::color,
        hover: Color = Reader::color,
        filled_icon: bool = Reader::flag,
    }
    Tabs {
        height: f32 = within!(CONTROL),
        corner: f32 = corner,
        // Of the open one.
        fill: Color = Reader::color,
        text: Color = Reader::color,
        // Of the others.
        off: Color = Reader::color,
        line_height: f32 = within!(LINE),
        line: Color = Reader::color,
    }
    // The feeds above Home. Colours are those of the open one.
    PhoneTabs {
        height: f32 = within!(CONTROL),
        corner: f32 = corner,
        fill: Color = Reader::color,
        // Comes from the upper edge.
        tint: Color = Reader::color,
        text: Color = Reader::color,
        line: Color = Reader::color,
    }
    // A video on Home. Its words are below its picture, and it can be a card with both.
    PhoneCard {
        ground: Color = Reader::color,
        fill: Color = Reader::color,
        // To the edge of the screen.
        side: f32 = within!(MARGIN),
        corner: f32 = corner,
        end_corner: f32 = corner,
        // Beside the words.
        inside: f32 = within!(MARGIN),
        line_width: f32 = within!(LINE),
        line: Color = Reader::color,
        shadow: u8 = level,
    }
    PhoneBar {
        height: f32 = within!(PILL),
        ground: Color = Reader::color,
        top_line_width: f32 = within!(LINE),
        top_line: Color = Reader::color,
        names: bool = Reader::flag,
        // Behind the open icon.
        pill_width: f32 = within!(PILL),
        pill_height: f32 = within!(PILL),
        fill: Color = Reader::color,
        text: Color = Reader::color,
    }
    Notice {
        corner: f32 = corner,
        shadow: u8 = level,
    }
    Label {
        corner: f32 = corner,
    }
    // What the keyboard is on.
    Focus {
        width: f32 = within!(LINE),
        gap: f32 = within!(LINE),
    }
}

// The colours of something that can be pressed, all of them finished.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fill {
    pub fill: Color,
    pub text: Color,
    pub line: Color,
    pub hover: Color,
    pub press: Color,
    pub focus: Color,
}

impl Fill {
    const NAMES: &[&str] = &["fill", "text", "line", "hover", "press", "focus"];

    fn read<'a>(reader: &mut Reader<'_, 'a>, node: &'a Node) -> Self {
        reader.check_names(node, Self::NAMES);
        let fill = reader.field(node, "fill", Reader::color);
        let text = reader.field(node, "text", Reader::color);
        let (hover, press) = reader.state_shares();
        let over = |share| text.with_share(share).over(fill);
        Self {
            fill,
            text,
            line: reader.field(node, "line", Reader::color),
            hover: reader.field(node, "hover", Reader::state_color).unwrap_or_else(|| over(hover)),
            press: reader.field(node, "press", Reader::state_color).unwrap_or_else(|| over(press)),
            focus: reader.field(node, "focus", Reader::color),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Press {
    #[default]
    Fade,
    Ripple,
    Shrink,
    None,
}

impl Press {
    fn read(reader: &mut Reader, node: &Node) -> Self {
        match node.text() {
            Some("fade") => Self::Fade,
            Some("ripple") => Self::Ripple,
            Some("shrink") => Self::Shrink,
            Some("none") => Self::None,
            _ => {
                reader.wanted(node, Wanted::Press);
                Self::None
            }
        }
    }
}

fn curve(reader: &mut Reader, node: &Node) -> [f32; 4] {
    let numbers = match &node.value {
        Value::List(list) => list.iter().map(|node| node.number().filter(|number| SHARE.contains(number))).collect(),
        _ => None,
    };
    let numbers = numbers.and_then(|numbers: Vec<f64>| <[f64; 4]>::try_from(numbers).ok());
    numbers.map_or_else(
        || {
            reader.wanted(node, Wanted::Curve);
            [0.0; 4]
        },
        |numbers| numbers.map(|number| number as f32),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

impl Shadow {
    const NAMES: &[&str] = &["x", "y", "blur", "spread", "color"];

    fn read<'a>(reader: &mut Reader<'_, 'a>, node: &'a Node) -> Self {
        reader.check_names(node, Self::NAMES);
        Self {
            x: reader.field(node, "x", within!(SHADOW_WAY)),
            y: reader.field(node, "y", within!(SHADOW_WAY)),
            blur: reader.field(node, "blur", within!(BLUR)),
            spread: reader.field(node, "spread", within!(SPREAD)),
            color: reader.field(node, "color", Reader::color),
        }
    }

    pub(crate) fn read_levels<'a>(reader: &mut Reader<'_, 'a>, node: &'a Node) -> [Vec<Self>; SHADOWS] {
        let levels = match &node.value {
            Value::List(levels) if levels.len() <= SHADOWS => levels.as_slice(),
            _ => {
                reader.wanted(node, Wanted::Shadows);
                &[]
            }
        };
        from_fn(|index| match levels.get(index).map(|level| (level, &level.value)) {
            None => Vec::new(),
            Some((_, Value::List(layers))) if layers.len() <= LAYERS => {
                layers.iter().map(|layer| Self::read(reader, layer)).collect()
            }
            Some((level, _)) => {
                reader.wanted(level, Wanted::Shadows);
                Vec::new()
            }
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Family {
    #[default]
    Roboto,
    RobotoCondensed,
    System,
    Serif,
    Mono,
    // From the theme's package. This is the name inside of the font that `Theme::fonts` has.
    Own(Arc<str>),
}

impl Family {
    // The weights that our own two have.
    fn weights(&self) -> &[u16] {
        match self {
            Self::Roboto => &[400, 500, 700],
            Self::RobotoCondensed => &[600],
            _ => &[],
        }
    }
}

// What a theme's package adds to the families.
#[derive(Clone, Debug)]
pub(crate) struct OwnFamily {
    pub name: Box<str>,
    pub family: Arc<str>,
    pub weights: Vec<u16>,
}

// One kind of text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letter {
    pub family: Family,
    pub size: f32,
    pub line: f32,
    // One that the family has, if that's known.
    pub weight: u16,
    pub spacing: f32,
}

macro_rules! letters {
    ($($(#[$about:meta])* $field:ident),* $(,)?) => {
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Letters { $($(#[$about])* pub $field: Letter),* }

        impl Letters {
            const NAMES: &[&str] = &["text_font", "display_font", $(stringify!($field)),*];

            // `usual` is what they are in our own look, on both kinds of devices. One size has to do for both.
            pub(crate) fn read<'a>(
                reader: &mut Reader<'_, 'a>, node: &'a Node, usual: [&Node; 2], own: &[OwnFamily],
            ) -> Self {
                reader.check_names(node, Self::NAMES);
                let text = reader.field(node, "text_font", |reader, node| read_family(reader, node, own));
                let display = reader.field(node, "display_font", |reader, node| read_family(reader, node, own));
                Self { $($field: reader.field(node, stringify!($field), |reader, node| {
                    let name = stringify!($field).replace('_', "-");
                    let size = |usual: &Node| usual.get(&name)?.get("size")?.number();
                    let usual = usual.map(|usual| size(usual).unwrap_or_default());
                    Letter::read(reader, node, usual, [&text, &display], own)
                })),* }
            }
        }
    };
}

letters! {
    // The name of a page.
    page_title,
    headline,
    heading,
    // The name of the open video.
    video,
    title,
    body,
    small,
    // On buttons and chips.
    label,
    // Times and counts.
    mark,
}

impl Letter {
    const NAMES: &[&str] = &["font", "size", "line", "weight", "spacing"];

    fn read<'a>(
        reader: &mut Reader<'_, 'a>,
        node: &'a Node,
        [one, other]: [f64; 2],
        [text, display]: [&(Family, Vec<u16>); 2],
        own: &[OwnFamily],
    ) -> Self {
        reader.check_names(node, Self::NAMES);
        let sizes = (one.min(other) * LETTERS.start()).max(SMALLEST_LETTERS)..=one.max(other) * LETTERS.end();
        let size = reader.field(node, "size", within!(sizes));
        let lines = f64::from(size) * LETTERS_LINE.start()..=f64::from(size) * LETTERS_LINE.end();
        let (family, weights) = reader.field(node, "font", |reader, node| match node.text() {
            Some("text") => text.clone(),
            Some("display") => display.clone(),
            _ => read_family(reader, node, own),
        });
        Self {
            family,
            size,
            // Without a size, every line would be wrong too.
            line: if size > 0.0 { reader.field(node, "line", within!(lines)) } else { 0.0 },
            weight: nearest_weight(reader.field(node, "weight", within!(WEIGHT)) as u16, &weights),
            spacing: reader.field(node, "spacing", within!(SPACING)),
        }
    }
}

fn read_family(reader: &mut Reader, node: &Node, own: &[OwnFamily]) -> (Family, Vec<u16>) {
    let family = match node.text() {
        Some("roboto") => Family::Roboto,
        Some("roboto-condensed") => Family::RobotoCondensed,
        Some("system") => Family::System,
        Some("serif") => Family::Serif,
        Some("mono") => Family::Mono,
        name => match own.iter().find(|own| Some(&*own.name) == name) {
            Some(own) => return (Family::Own(own.family.clone()), own.weights.clone()),
            None => {
                reader.wanted(node, Wanted::Font);
                Family::Roboto
            }
        },
    };
    let weights = family.weights().to_vec();
    (family, weights)
}

// As browsers choose: for up to 500 a thinner one first, and above that a thicker one.
fn nearest_weight(wanted: u16, weights: &[u16]) -> u16 {
    let rank = |weight: &u16| {
        let (weight, wanted) = (i32::from(*weight), i32::from(wanted));
        let is_second = match wanted {
            400..=500 if (wanted..=500).contains(&weight) => false,
            ..=500 => weight > wanted,
            _ => weight < wanted,
        };
        (is_second, (weight - wanted).abs())
    };
    weights.iter().copied().min_by_key(rank).unwrap_or(wanted)
}
