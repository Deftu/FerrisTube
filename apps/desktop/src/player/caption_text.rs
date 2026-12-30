use std::f32::consts::FRAC_PI_4;

use ferristube_innertube::{CaptionAlign, CaptionEdge, CaptionFont, CaptionLine, CaptionSpan, CaptionStyle, Cue};
use gpui::{
    App, Bounds, Font, FontStyle, FontWeight, Hsla, IndentAdjustment, LineFragment, Pixels, Point, ShapedLine,
    SharedString, TextAlign, TextRun, UnderlineStyle, Window, fill, font, point, px, rgb, size,
};

use super::caption_look::{CaptionLook, Ink};
use crate::theme::Theme;

// Of the letters' size, beside each line.
const PADDING: f32 = 0.25;
const SMALL_CAPITAL: f32 = 0.8;
const BRIGHT_EDGE: u32 = 0xcccccc;
// Without them, the words around a Latin one in an Arabic line would trade places.
const RIGHT_TO_LEFT: char = '\u{202b}';
const END_OF_DIRECTION: char = '\u{202c}';

// The website's fonts, as far as this computer has them.
pub struct Fonts {
    normal: SharedString,
    monospaced_serif: SharedString,
    serif: SharedString,
    monospaced: SharedString,
    casual: SharedString,
    cursive: SharedString,
}

impl Fonts {
    pub fn find(cx: &App) -> Self {
        let installed = cx.text_system().all_font_names();
        let normal = cx.global::<Theme>().font.clone();
        let find = |names: &[&'static str]| {
            let found = names.iter().find(|name| installed.iter().any(|font| font == *name));
            found.map_or_else(|| normal.clone(), |name| SharedString::from(*name))
        };
        Self {
            monospaced_serif: find(&["Courier New", "Courier", "Nimbus Mono L", "Cutive Mono", "Liberation Mono"]),
            serif: find(&["Times New Roman", "Times", "Georgia", "Cambria", "Liberation Serif", "DejaVu Serif"]),
            monospaced: find(&["DejaVu Sans Mono", "Lucida Console", "Monaco", "Consolas"]),
            casual: find(&["Comic Sans MS", "Comic Neue", "Impact"]),
            cursive: find(&["Monotype Corsiva", "Segoe Script", "Apple Chancery", "Z003", "Comic Sans MS"]),
            normal,
        }
    }

    fn font(&self, ink: &Ink) -> Font {
        let family = match ink.font {
            CaptionFont::MonospacedSerif => &self.monospaced_serif,
            CaptionFont::ProportionalSerif => &self.serif,
            CaptionFont::MonospacedSansSerif => &self.monospaced,
            CaptionFont::Casual => &self.casual,
            CaptionFont::Cursive => &self.cursive,
            CaptionFont::ProportionalSansSerif | CaptionFont::SmallCapitals => &self.normal,
        };
        Font {
            weight: if ink.is_bold { FontWeight::BOLD } else { FontWeight::NORMAL },
            style: if ink.is_italic { FontStyle::Italic } else { FontStyle::Normal },
            ..font(family.clone())
        }
    }
}

#[derive(Clone)]
struct Piece {
    text: String,
    ink: Ink,
}

pub struct Row {
    // When its cue started, which tells the rows of a rolling window apart.
    pub start: f64,
    pub height: Pixels,
    pub width: Pixels,
    pub x: Pixels,
    ascent: Pixels,
    fragments: Vec<Fragment>,
}

struct Fragment {
    x: Pixels,
    // With the padding, which only the outer ones have.
    background: (Pixels, Pixels, Hsla),
    height: Pixels,
    line: ShapedLine,
    shadows: Vec<Shadow>,
}

struct Shadow {
    line: ShapedLine,
    offsets: Vec<Point<Pixels>>,
}

pub struct Shaper<'a> {
    pub fonts: &'a Fonts,
    pub look: &'a CaptionLook,
    // Of the letters, before the look and the captions change it.
    pub size: f32,
    pub max_width: Pixels,
    pub window: &'a Window,
}

impl Shaper<'_> {
    // Only the words that have been said by then.
    pub fn cue(&self, cue: &Cue, time: f64, rows: &mut Vec<Row>) {
        let is_said = |span: &CaptionSpan| span.start <= time;
        for line in cue.lines.iter().take_while(|line| line.spans.is_empty() || line.spans.iter().any(is_said)) {
            self.line(line, cue.start, time, rows);
        }
    }

    // Goes over several rows if it's too long for one.
    pub fn line(&self, line: &CaptionLine, start: f64, time: f64, rows: &mut Vec<Row>) {
        let mut pieces: Vec<Piece> = Vec::new();
        for span in line.spans.iter().filter(|span| span.start <= time) {
            let ink = self.look.ink(&span.style);
            match pieces.last_mut().filter(|last| last.ink == ink) {
                Some(last) => last.text.push_str(&span.text),
                None => pieces.push(Piece { text: span.text.to_string(), ink }),
            }
        }
        if pieces.is_empty() {
            pieces.push(Piece { text: String::new(), ink: self.look.ink(&CaptionStyle::default()) });
        }
        let row = self.row(&pieces, start);
        if row.width <= self.max_width {
            rows.push(row);
            return;
        }
        rows.extend(self.wrap(&pieces).iter().map(|pieces| self.row(pieces, start)));
    }

    fn wrap(&self, pieces: &[Piece]) -> Vec<Vec<Piece>> {
        let Some(largest) = pieces.iter().map(|piece| piece.ink).max_by(|a, b| a.size.total_cmp(&b.size)) else {
            return Vec::new();
        };
        let letters = px(self.size * largest.size);
        let width = self.max_width - letters * (2.0 * PADDING);
        let fragments: Vec<_> = pieces.iter().map(|piece| LineFragment::text(&piece.text)).collect();
        let mut wrapper = self.window.text_system().line_wrapper(self.fonts.font(&largest), letters);
        let mut ends: Vec<_> =
            wrapper.wrap_line(&fragments, width, IndentAdjustment::NoIndent).map(|boundary| boundary.ix).collect();
        ends.push(usize::MAX);
        let mut lines = Vec::with_capacity(ends.len());
        let mut from = 0;
        for end in ends {
            let mut offset = 0;
            let mut line: Vec<Piece> = Vec::new();
            for piece in pieces {
                let (first, last) =
                    (from.max(offset) - offset, end.min(offset + piece.text.len()).max(offset) - offset);
                if let Some(text) = piece.text.get(first..last).filter(|text| !text.is_empty()) {
                    let text = if line.is_empty() { text.trim_start() } else { text };
                    line.push(Piece { text: text.to_owned(), ink: piece.ink });
                }
                offset += piece.text.len();
            }
            if let Some(last) = line.last_mut() {
                last.text.truncate(last.text.trim_end().len());
                lines.push(line);
            }
            from = end;
        }
        lines
    }

    fn row(&self, pieces: &[Piece], start: f64) -> Row {
        let is_right_to_left = is_right_to_left(pieces);
        let mut fragments: Vec<Fragment> = Vec::with_capacity(pieces.len());
        for piece in pieces {
            if piece.ink.font == CaptionFont::SmallCapitals {
                small_capitals(piece, |piece| fragments.push(self.fragment(piece, is_right_to_left)));
            } else {
                fragments.push(self.fragment(piece, is_right_to_left));
            }
        }
        if is_right_to_left {
            fragments.reverse();
        }
        let ascent = fragments.iter().map(|fragment| fragment.line.ascent).fold(px(0.0), Pixels::max);
        let below = fragments.iter().map(|it| it.height - it.line.ascent).fold(px(0.0), Pixels::max);
        let mut x = px(0.0);
        let last = fragments.len().saturating_sub(1);
        for (index, fragment) in fragments.iter_mut().enumerate() {
            let padding = fragment.line.font_size * PADDING;
            let (left, width) = (x, fragment.line.width());
            fragment.x = if index == 0 { left + padding } else { left };
            x = fragment.x + width + if index == last { padding } else { px(0.0) };
            // Nothing to see, so nothing behind it either.
            if width > px(0.0) {
                (fragment.background.0, fragment.background.1) = (left, x - left);
            }
        }
        Row { start, height: ascent + below, width: x, x: px(0.0), ascent, fragments }
    }

    fn fragment(&self, piece: &Piece, is_right_to_left: bool) -> Fragment {
        let ink = &piece.ink;
        let letters = px(self.size * ink.size);
        let text: SharedString = if is_right_to_left {
            format!("{RIGHT_TO_LEFT}{}{END_OF_DIRECTION}", piece.text).into()
        } else {
            piece.text.clone().into()
        };
        let font = self.fonts.font(ink);
        let shape = |color: Hsla| {
            let underline = ink.is_underlined.then(|| UnderlineStyle {
                thickness: (letters / 16.0).max(px(1.0)),
                color: Some(color),
                wavy: false,
            });
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline,
                strikethrough: None,
            };
            self.window.text_system().shape_line(text.clone(), letters, &[run], None)
        };
        let line = shape(ink.color);
        let shadows = ink.edge.map(|edge| shadows(edge, ink.edge_color, f32::from(letters))).unwrap_or_default();
        Fragment {
            x: px(0.0),
            background: (px(0.0), px(0.0), ink.background),
            // Whole pixels, so that no line shows between two rows.
            height: self.snap_up(line.ascent + line.descent),
            shadows: shadows.into_iter().map(|(color, offsets)| Shadow { line: shape(color), offsets }).collect(),
            line,
        }
    }

    fn snap_up(&self, length: Pixels) -> Pixels {
        let scale = self.window.scale_factor();
        px((f32::from(length) * scale).ceil() / scale)
    }
}

impl Row {
    // Its place in a box as wide as the widest row.
    pub fn align(&mut self, align: CaptionAlign, width: Pixels) {
        self.x = match align {
            CaptionAlign::Left => px(0.0),
            CaptionAlign::Center => (width - self.width) / 2.0,
            CaptionAlign::Right => width - self.width,
        };
    }

    pub fn paint_background(&self, origin: Point<Pixels>, window: &mut Window) {
        for fragment in &self.fragments {
            let (x, width, color) = fragment.background;
            if color.a > 0.0 && width > px(0.0) {
                let top = self.ascent - fragment.line.ascent;
                let area = Bounds::new(origin + point(self.x + x, top), size(width, fragment.height));
                window.paint_quad(fill(area, color));
            }
        }
    }

    pub fn paint_text(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        for fragment in &self.fragments {
            let at = origin + point(self.x + fragment.x, self.ascent - fragment.line.ascent);
            let height = fragment.line.ascent + fragment.line.descent;
            let mut paint = |line: &ShapedLine, at| {
                if let Err(error) = line.paint(at, height, TextAlign::Left, None, window, cx) {
                    log::debug!("a caption wasn't drawn: {error:#}");
                }
            };
            for shadow in &fragment.shadows {
                for &offset in &shadow.offsets {
                    paint(&shadow.line, at + offset);
                }
            }
            paint(&fragment.line, at);
        }
    }
}

// The website draws them with text shadows. A blurred one is made of faint copies here.
fn shadows(edge: CaptionEdge, color: Hsla, letters: f32) -> Vec<(Hsla, Vec<Point<Pixels>>)> {
    let step = letters / 32.0;
    let (thin, wide, blur) = (step.max(1.0), (3.0 * step).max(1.0), (5.0 * step).max(1.0));
    let at = |x: f32, y: f32| point(px(x), px(y));
    let around = |middle: f32, radius: f32| {
        (0..8).map(move |index| {
            let (sin, cos) = (index as f32 * FRAC_PI_4).sin_cos();
            at(middle + cos * radius, middle + sin * radius)
        })
    };
    match edge {
        CaptionEdge::HardShadow => {
            let count = ((wide - thin) / step.max(0.5)).round() as u32;
            vec![(color, (0..=count).map(|index| thin + index as f32 * step.max(0.5)).map(|by| at(by, by)).collect())]
        }
        CaptionEdge::Bevel => {
            let bright = Hsla::from(rgb(BRIGHT_EDGE)).opacity(color.a);
            vec![(bright, vec![at(thin, thin), at(0.0, thin)]), (color, vec![at(-thin, -thin), at(0.0, -thin)])]
        }
        CaptionEdge::Outline => vec![(color, around(0.0, wide * 0.6).collect())],
        CaptionEdge::SoftShadow => vec![
            (color.opacity(0.12), around(wide, blur * 0.6).collect()),
            (color.opacity(0.2), around(wide, blur * 0.3).collect()),
            (color.opacity(0.5), vec![at(wide, wide)]),
        ],
    }
}

fn small_capitals(piece: &Piece, mut push: impl FnMut(&Piece)) {
    let mut part = Piece { text: String::new(), ink: piece.ink };
    let mut are_small = false;
    for letter in piece.text.chars() {
        let is_small = letter.is_lowercase() || (are_small && letter.is_whitespace());
        if is_small != are_small && !part.text.is_empty() {
            push(&part);
            part.text.clear();
        }
        are_small = is_small;
        part.ink.size = if is_small { piece.ink.size * SMALL_CAPITAL } else { piece.ink.size };
        part.text.extend(letter.to_uppercase());
    }
    push(&part);
}

fn is_right_to_left(pieces: &[Piece]) -> bool {
    let first = pieces.iter().flat_map(|piece| piece.text.chars()).find(|letter| letter.is_alphabetic());
    first.is_some_and(|letter| {
        matches!(letter, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'
            | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
    })
}
