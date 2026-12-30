use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use quick_xml::Reader;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesStart, Event};

use crate::captions::{
    CaptionAlign, CaptionEdge, CaptionFont, CaptionLine, CaptionPlace, CaptionSpan, CaptionStyle, Cue,
};

const MAX_CUES: usize = 100_000;
const MAX_SPANS: usize = 1_000_000;
const MAX_LINES_IN_CUE: usize = 200;
const MAX_SPANS_IN_CUE: usize = 10_000;
// Seconds, for the ones that don't say.
const DURATION: f64 = 5.0;
const ZERO_WIDTH_SPACE: char = '\u{200b}';

#[derive(Default)]
struct Styles {
    pens: HashMap<u32, CaptionStyle>,
    places: HashMap<u32, CaptionPlace>,
    window_styles: HashMap<u32, WindowStyle>,
    windows: HashMap<u32, Window>,
}

#[derive(Clone, Copy, Default)]
struct WindowStyle {
    align: Option<CaptionAlign>,
    is_rolling: bool,
}

#[derive(Clone, Copy, Default)]
struct Window {
    place: Option<CaptionPlace>,
    style: WindowStyle,
}

struct Paragraph {
    start: f64,
    end: f64,
    id: Option<u32>,
    window: Window,
    style: CaptionStyle,
    open: Option<(CaptionStyle, f64)>,
    lines: Vec<Vec<Span>>,
    spans: usize,
}

struct Span {
    text: String,
    start: f64,
    style: CaptionStyle,
}

// Reads YouTube's own caption format, "srv3".
pub fn read(document: &str) -> Result<Vec<Cue>> {
    let mut reader = Reader::from_str(document);
    reader.config_mut().expand_empty_elements = true;
    let mut styles = Styles::default();
    let mut cues = Vec::new();
    let mut paragraph: Option<Paragraph> = None;
    let mut is_captions = false;
    let mut spans = 0;
    loop {
        match reader.read_event().context("YouTube sent damaged captions")? {
            Event::Start(tag) => match (tag.name().as_ref(), &mut paragraph) {
                (b"timedtext", _) => is_captions = true,
                _ if !is_captions => break,
                (b"s", Some(paragraph)) => paragraph.open_span(&tag, &styles),
                (b"br", Some(paragraph)) => paragraph.push("\n"),
                (b"p", _) => paragraph = Some(Paragraph::read(&tag, &styles)),
                _ => styles.read(&tag),
            },
            Event::End(tag) => match tag.name().as_ref() {
                b"s" => {
                    if let Some(paragraph) = &mut paragraph {
                        paragraph.open = None;
                    }
                }
                b"p" => {
                    let cue = paragraph.take().and_then(Paragraph::finish);
                    spans += cue.iter().flat_map(|cue| &cue.lines).map(|line| line.spans.len()).sum::<usize>();
                    cues.extend(cue);
                    if cues.len() > MAX_CUES || spans > MAX_SPANS {
                        bail!("These captions are too long");
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if let Some(paragraph) = &mut paragraph {
                    paragraph.push(&text.xml10_content()?);
                }
            }
            Event::CData(text) => {
                if let Some(paragraph) = &mut paragraph {
                    paragraph.push(&text.xml10_content()?);
                }
            }
            Event::GeneralRef(entity) => {
                if let Some(paragraph) = &mut paragraph {
                    match entity.resolve_char_ref()? {
                        Some(character) => paragraph.push(character.encode_utf8(&mut [0; 4])),
                        None => paragraph.push(resolve_xml_entity(&entity.decode()?).unwrap_or_default()),
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !is_captions {
        bail!("YouTube sent something else than captions");
    }
    Ok(cues)
}

impl Styles {
    fn read(&mut self, tag: &BytesStart<'_>) {
        let Some(id) = number(tag, "id").and_then(|id| u32::try_from(id).ok()) else { return };
        match tag.name().as_ref() {
            b"pen" => {
                self.pens.insert(id, pen(tag));
            }
            b"wp" => {
                if let Some(place) = place(tag) {
                    self.places.insert(id, place);
                }
            }
            b"ws" => {
                self.window_styles.insert(id, window_style(tag));
            }
            b"w" => {
                let window = self.window(tag, Window::default());
                self.windows.insert(id, window);
            }
            _ => {}
        }
    }

    fn window(&self, tag: &BytesStart<'_>, parent: Window) -> Window {
        Window {
            place: reference(tag, "wp").map_or(parent.place, |id| self.places.get(&id).copied()),
            style: reference(tag, "ws")
                .map_or(parent.style, |id| self.window_styles.get(&id).copied().unwrap_or_default()),
        }
    }

    fn pen(&self, tag: &BytesStart<'_>) -> Option<CaptionStyle> {
        self.pens.get(&reference(tag, "p")?).copied()
    }
}

impl Paragraph {
    fn read(tag: &BytesStart<'_>, styles: &Styles) -> Self {
        let start = seconds(tag, "t").unwrap_or(0.0);
        let id = reference(tag, "w");
        let parent = id.and_then(|id| styles.windows.get(&id)).copied().unwrap_or_default();
        let window = styles.window(tag, parent);
        Self {
            start,
            end: start + seconds(tag, "d").unwrap_or(DURATION),
            id,
            window,
            style: styles.pen(tag).unwrap_or_default(),
            open: None,
            lines: vec![Vec::new()],
            spans: 0,
        }
    }

    fn open_span(&mut self, tag: &BytesStart<'_>, styles: &Styles) {
        let start = self.start + seconds(tag, "t").unwrap_or(0.0);
        self.open = Some((styles.pen(tag).unwrap_or(self.style), start));
    }

    fn push(&mut self, text: &str) {
        let (style, start) = self.open.unwrap_or((self.style, self.start));
        for (index, part) in text.split('\n').enumerate() {
            if index > 0 && self.lines.len() < MAX_LINES_IN_CUE {
                self.lines.push(Vec::new());
            }
            let part = part.trim_end_matches('\r');
            let Some(line) = self.lines.last_mut().filter(|_| !part.is_empty()) else { continue };
            match line.last_mut().filter(|last| last.style == style && last.start == start) {
                Some(last) => last.text.push_str(part),
                None if self.spans < MAX_SPANS_IN_CUE => {
                    self.spans += 1;
                    line.push(Span { text: part.to_owned(), start, style });
                }
                None => {}
            }
        }
    }

    // Nothing if there is nothing to see. Rolling captions have a lone line break between two lines.
    fn finish(mut self) -> Option<Cue> {
        let is_blank = |span: &Span| span.text.chars().all(|it| it.is_whitespace() || it == ZERO_WIDTH_SPACE);
        if self.end <= self.start || self.lines.iter().flatten().all(is_blank) {
            return None;
        }
        while self.lines.last().is_some_and(Vec::is_empty) {
            self.lines.pop();
        }
        let span = |span: Span| CaptionSpan { text: span.text.into(), start: span.start, style: span.style };
        let line = |line: Vec<Span>| CaptionLine { spans: line.into_iter().map(span).collect() };
        Some(Cue {
            start: self.start,
            end: self.end,
            lines: self.lines.into_iter().map(line).collect(),
            window: self.id,
            is_rolling: self.window.style.is_rolling,
            place: self.window.place,
            align: self.window.style.align,
        })
    }
}

fn pen(tag: &BytesStart<'_>) -> CaptionStyle {
    let is_set = |name: &str| number(tag, name) == Some(1);
    let size = number(tag, "sz").unwrap_or(100).clamp(0, 1000);
    CaptionStyle {
        is_bold: is_set("b"),
        is_italic: is_set("i"),
        is_underlined: is_set("u"),
        // The website only goes a quarter of the way, so 200% is drawn as 125%.
        size: 1.0 + (percent(size) - 1.0) / 4.0,
        font: match number(tag, "fs") {
            Some(1) => Some(CaptionFont::MonospacedSerif),
            Some(2) => Some(CaptionFont::ProportionalSerif),
            Some(3) => Some(CaptionFont::MonospacedSansSerif),
            Some(4) => Some(CaptionFont::ProportionalSansSerif),
            Some(5) => Some(CaptionFont::Casual),
            Some(6) => Some(CaptionFont::Cursive),
            Some(7) => Some(CaptionFont::SmallCapitals),
            _ => None,
        },
        color: color(tag, "fc"),
        opacity: opacity(tag, "fo"),
        background: color(tag, "bc"),
        background_opacity: opacity(tag, "bo"),
        edge: match number(tag, "et") {
            Some(1) => Some(CaptionEdge::HardShadow),
            Some(2) => Some(CaptionEdge::Bevel),
            Some(3) => Some(CaptionEdge::Outline),
            Some(4) => Some(CaptionEdge::SoftShadow),
            _ => None,
        },
        edge_color: color(tag, "ec"),
    }
}

fn place(tag: &BytesStart<'_>) -> Option<CaptionPlace> {
    let (anchor, x, y) = (number(tag, "ap"), number(tag, "ah"), number(tag, "av"));
    if anchor.is_none() && x.is_none() && y.is_none() {
        return None;
    }
    // Nine points, from the top left to the bottom right.
    let anchor = anchor.filter(|anchor| (0..9).contains(anchor)).unwrap_or(7);
    // The website keeps captions out of the outer 2%.
    let on_player = |share: i64| 0.02 + percent(share.clamp(0, 100)) * 0.96;
    Some(CaptionPlace {
        x: on_player(x.unwrap_or(50)),
        y: on_player(y.unwrap_or(100)),
        anchor_x: percent(anchor % 3 * 50),
        anchor_y: percent(anchor / 3 * 50),
    })
}

fn window_style(tag: &BytesStart<'_>) -> WindowStyle {
    WindowStyle {
        align: match number(tag, "ju") {
            Some(0) => Some(CaptionAlign::Left),
            Some(1) => Some(CaptionAlign::Right),
            Some(2) => Some(CaptionAlign::Center),
            _ => None,
        },
        is_rolling: number(tag, "mh") == Some(2),
    }
}

fn number(tag: &BytesStart<'_>, name: &str) -> Option<i64> {
    let attribute = tag.try_get_attribute(name).ok()??;
    std::str::from_utf8(&attribute.value).ok()?.trim().parse().ok()
}

fn reference(tag: &BytesStart<'_>, name: &str) -> Option<u32> {
    number(tag, name).and_then(|id| u32::try_from(id).ok())
}

fn seconds(tag: &BytesStart<'_>, name: &str) -> Option<f64> {
    let millis = u32::try_from(number(tag, name)?).ok()?;
    Some(f64::from(millis) / 1000.0)
}

fn color(tag: &BytesStart<'_>, name: &str) -> Option<u32> {
    let attribute = tag.try_get_attribute(name).ok()??;
    let digits = std::str::from_utf8(&attribute.value).ok()?.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    u32::from_str_radix(digits, 16).ok()
}

// From 0 to 255. Uploaders write 254 because YouTube throws 255 away.
fn opacity(tag: &BytesStart<'_>, name: &str) -> Option<f32> {
    let opacity = number(tag, name)?;
    Some(if opacity >= 254 { 1.0 } else { percent(opacity.max(0) * 100) / 255.0 })
}

#[expect(clippy::cast_precision_loss, reason = "the numbers are small")]
fn percent(share: i64) -> f32 {
    share as f32 / 100.0
}
