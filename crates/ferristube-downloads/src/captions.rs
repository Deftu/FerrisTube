use ferristube_innertube::{
    CaptionAlign, CaptionEdge, CaptionFont, CaptionLine, CaptionPlace, CaptionSpan, CaptionStyle, Cue,
};
use serde::{Deserialize, Serialize};

// Subtitle tracks in files have one text at a time, and YouTube never shows this many at once.
const MOST_AT_ONCE: usize = 20;

#[derive(Serialize, Deserialize)]
pub struct SavedCue {
    start: f64,
    end: f64,
    lines: Vec<Vec<SavedSpan>>,
    window: Option<u32>,
    is_rolling: bool,
    // x, y, anchor x, anchor y.
    place: Option<[f32; 4]>,
    #[serde(with = "AlignName")]
    align: Option<CaptionAlign>,
}

#[derive(Serialize, Deserialize)]
struct SavedSpan {
    text: String,
    start: f64,
    #[serde(flatten, with = "SavedStyle")]
    style: CaptionStyle,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CaptionStyle")]
struct SavedStyle {
    is_bold: bool,
    is_italic: bool,
    is_underlined: bool,
    size: f32,
    #[serde(with = "FontName")]
    font: Option<CaptionFont>,
    color: Option<u32>,
    opacity: Option<f32>,
    background: Option<u32>,
    background_opacity: Option<f32>,
    #[serde(with = "EdgeName")]
    edge: Option<CaptionEdge>,
    edge_color: Option<u32>,
}

macro_rules! names {
    ($module:ident, $type:ident, $($variant:ident),+) => {
        #[allow(non_snake_case, reason = "serde's `with` reads best with the name of a type")]
        mod $module {
            use super::$type;
            use serde::{Deserialize, Deserializer, Serialize, Serializer};

            pub fn serialize<S: Serializer>(value: &Option<$type>, serializer: S) -> Result<S::Ok, S::Error> {
                value.map(|value| match value { $($type::$variant => stringify!($variant)),+ }).serialize(serializer)
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<$type>, D::Error> {
                Ok(match Option::<String>::deserialize(deserializer)?.as_deref() {
                    $(Some(stringify!($variant)) => Some($type::$variant),)+
                    _ => None,
                })
            }
        }
    };
}

names!(AlignName, CaptionAlign, Left, Center, Right);
names!(EdgeName, CaptionEdge, HardShadow, Bevel, Outline, SoftShadow);
names!(
    FontName,
    CaptionFont,
    MonospacedSerif,
    ProportionalSerif,
    MonospacedSansSerif,
    ProportionalSansSerif,
    Casual,
    Cursive,
    SmallCapitals
);

impl From<Cue> for SavedCue {
    fn from(cue: Cue) -> Self {
        let span =
            |span: CaptionSpan| SavedSpan { text: span.text.as_ref().into(), start: span.start, style: span.style };
        Self {
            start: cue.start,
            end: cue.end,
            lines: cue.lines.into_iter().map(|line| line.spans.into_iter().map(span).collect()).collect(),
            window: cue.window,
            is_rolling: cue.is_rolling,
            place: cue.place.map(|place| [place.x, place.y, place.anchor_x, place.anchor_y]),
            align: cue.align,
        }
    }
}

impl From<SavedCue> for Cue {
    fn from(cue: SavedCue) -> Self {
        let span = |span: SavedSpan| CaptionSpan { text: span.text.into(), start: span.start, style: span.style };
        let line = |spans: Vec<_>| CaptionLine { spans: spans.into_iter().map(span).collect() };
        Self {
            start: cue.start,
            end: cue.end,
            lines: cue.lines.into_iter().map(line).collect(),
            window: cue.window,
            is_rolling: cue.is_rolling,
            place: cue.place.map(|[x, y, anchor_x, anchor_y]| CaptionPlace { x, y, anchor_x, anchor_y }),
            align: cue.align,
        }
    }
}

pub struct Subtitle {
    // In milliseconds.
    pub start: i64,
    pub end: i64,
    pub text: String,
}

// `cues` are sorted by start. Where they overlap, their texts go under each other.
pub fn subtitles(cues: &[SavedCue]) -> Vec<Subtitle> {
    let mut times: Vec<_> = cues.iter().flat_map(|cue| [milliseconds(cue.start), milliseconds(cue.end)]).collect();
    times.sort_unstable();
    times.dedup();

    let mut subtitles: Vec<Subtitle> = Vec::new();
    let mut coming = cues.iter().peekable();
    let mut shown: Vec<&SavedCue> = Vec::new();
    for pair in times.windows(2) {
        let &[start, end] = pair else { continue };
        shown.retain(|cue| milliseconds(cue.end) > start);
        while let Some(cue) = coming.next_if(|cue| milliseconds(cue.start) <= start) {
            if milliseconds(cue.end) > start && shown.len() < MOST_AT_ONCE {
                shown.push(cue);
            }
        }
        let text = shown.iter().map(|cue| cue.text()).filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
        match subtitles.last_mut() {
            _ if text.is_empty() => {}
            Some(last) if last.end == start && last.text == text => last.end = end,
            _ => subtitles.push(Subtitle { start, end, text }),
        }
    }
    subtitles
}

fn milliseconds(seconds: f64) -> i64 {
    (seconds.max(0.0) * 1000.0).round() as i64
}

impl SavedCue {
    // An empty line would end a subtitle early in some players.
    fn text(&self) -> String {
        let lines = self.lines.iter().map(|spans| spans.iter().map(|span| &*span.text).collect::<String>());
        let lines: Vec<_> = lines.map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()).collect();
        lines.join("\n")
    }
}
