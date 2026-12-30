use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use ferristube_account::is_youtube;
use serde_json::Value;
use url::Url;

use crate::api::YouTube;
use crate::json::{array, text};
use crate::player::Player;
use crate::timed_text;

const MAX_TRACKS: usize = 500;
const MAX_SIZE: usize = 16 << 20;

#[derive(Clone, Debug, Default)]
pub struct CaptionTracks {
    pub tracks: Vec<CaptionTrack>,
    // What the translatable ones can be translated into.
    pub translations: Vec<CaptionLanguage>,
    choices: Vec<Choice>,
    default_choice: usize,
}

#[derive(Clone, Debug)]
pub struct CaptionTrack {
    // Stays the same between visits: ".en" or "a.en".
    pub id: String,
    // Reads like "English (auto-generated)".
    pub name: String,
    pub language: String,
    pub is_auto_generated: bool,
    pub is_translatable: bool,
    pub is_right_to_left: bool,
    pub(crate) url: Url,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptionLanguage {
    pub code: String,
    pub name: String,
}

// Which captions go with one of the video's audio tracks.
#[derive(Clone, Debug)]
struct Choice {
    audio_track: Option<String>,
    tracks: Vec<usize>,
    default: Option<usize>,
    forced: Option<usize>,
    is_on: bool,
}

#[derive(Clone, Debug)]
pub struct Captions {
    // By start.
    cues: Vec<Cue>,
    // The latest end of a cue and all before it.
    ends: Vec<f64>,
}

// Cues can overlap. The ones with the same window go under each other, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub lines: Vec<CaptionLine>,
    pub window: Option<u32>,
    // New lines push the old ones up, as in auto-generated captions.
    pub is_rolling: bool,
    // Bottom center if it doesn't say.
    pub place: Option<CaptionPlace>,
    pub align: Option<CaptionAlign>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptionLine {
    pub spans: Vec<CaptionSpan>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptionSpan {
    pub text: Arc<str>,
    // Hidden before this time of the video.
    pub start: f64,
    pub style: CaptionStyle,
}

// Shares of the player's size. The point `anchor_x`, `anchor_y` of the cue's box goes on `x`, `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionPlace {
    pub x: f32,
    pub y: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionAlign {
    Left,
    Center,
    Right,
}

// What isn't set follows the person's own caption settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionStyle {
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
    // 1 is the normal size.
    pub size: f32,
    pub font: Option<CaptionFont>,
    // Colors are 0xRRGGBB.
    pub color: Option<u32>,
    pub opacity: Option<f32>,
    pub background: Option<u32>,
    pub background_opacity: Option<f32>,
    pub edge: Option<CaptionEdge>,
    pub edge_color: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionFont {
    MonospacedSerif,
    ProportionalSerif,
    MonospacedSansSerif,
    ProportionalSansSerif,
    Casual,
    Cursive,
    SmallCapitals,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionEdge {
    HardShadow,
    Bevel,
    Outline,
    SoftShadow,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            is_bold: false,
            is_italic: false,
            is_underlined: false,
            size: 1.0,
            font: None,
            color: None,
            opacity: None,
            background: None,
            background_opacity: None,
            edge: None,
            edge_color: None,
        }
    }
}

impl YouTube {
    // `translate_to` is one of the codes in `CaptionTracks::translations`.
    pub async fn captions(
        &self,
        player: &Player,
        track: &CaptionTrack,
        translate_to: Option<&str>,
    ) -> Result<Captions> {
        let request = self.client().get(track.address(translate_to));
        let mut response =
            self.send(request, player.user_agent, &player.config).await.context("loading the captions")?;
        let mut body = Vec::new();
        while let Some(part) = response.chunk().await.map_err(reqwest::Error::without_url)? {
            ensure!(body.len() + part.len() <= MAX_SIZE, "These captions are too long");
            body.extend_from_slice(&part);
        }
        // YouTube's answer to a player that it wants a proof token from.
        ensure!(!body.is_empty(), "YouTube wouldn't send the captions to this app");
        let cues = timed_text::read(&String::from_utf8_lossy(&body))?;
        ensure!(!cues.is_empty(), "These captions have no text");
        Ok(Captions::new(cues))
    }
}

impl Choice {
    fn of_all(tracks: &[CaptionTrack]) -> Option<Self> {
        let default = tracks.iter().position(|track| !track.is_auto_generated).unwrap_or(0);
        (!tracks.is_empty()).then(|| Self {
            audio_track: None,
            tracks: (0..tracks.len()).collect(),
            default: Some(default),
            forced: None,
            is_on: false,
        })
    }
}

impl CaptionTracks {
    pub(crate) fn read(captions: &Value) -> Self {
        let list = &captions["playerCaptionsTracklistRenderer"];
        let mut tracks = Vec::new();
        // YouTube refers to tracks by their number, which changes when a damaged one is left out.
        let numbers: Vec<_> = array(&list["captionTracks"])
            .iter()
            .take(MAX_TRACKS)
            .map(|track| {
                tracks.push(CaptionTrack::read(track)?);
                Some(tracks.len() - 1)
            })
            .collect();
        let number = |value: &Value| numbers.get(usize::try_from(value.as_u64()?).ok()?).copied().flatten();
        let choices = array(&list["audioTracks"]).iter().take(MAX_TRACKS).map(|audio| {
            let tracks: Vec<_> =
                array(&audio["captionTrackIndices"]).iter().take(MAX_TRACKS).filter_map(number).collect();
            let state = audio["captionsInitialState"].as_str().unwrap_or_default();
            Choice {
                audio_track: text(&audio["audioTrackId"]),
                default: number(&audio["defaultCaptionTrackIndex"]).or_else(|| tracks.first().copied()),
                forced: number(&audio["forcedCaptionTrackIndex"]),
                is_on: state.starts_with("CAPTIONS_INITIAL_STATE_ON"),
                tracks,
            }
        });
        let mut choices: Vec<_> = choices.collect();
        if choices.is_empty() {
            choices.extend(Choice::of_all(&tracks));
        }
        let languages = array(&list["translationLanguages"]).iter().take(MAX_TRACKS).filter_map(|language| {
            Some(CaptionLanguage {
                code: language["languageCode"].as_str()?.to_owned(),
                name: text(&language["languageName"])?,
            })
        });
        Self {
            translations: languages.collect(),
            tracks,
            choices,
            default_choice: list["defaultAudioTrackIndex"]
                .as_u64()
                .and_then(|it| usize::try_from(it).ok())
                .unwrap_or(0),
        }
    }

    pub(crate) fn offline(tracks: Vec<CaptionTrack>) -> Self {
        Self { choices: Choice::of_all(&tracks).into_iter().collect(), tracks, ..Self::default() }
    }

    // The ones that go with an audio track, in YouTube's order. `audio_track` is an `AudioTrack::id`.
    pub fn for_audio(&self, audio_track: Option<&str>) -> impl Iterator<Item = &CaptionTrack> {
        let tracks = self.choice(audio_track).map_or(&[][..], |choice| &choice.tracks);
        tracks.iter().filter_map(|&track| self.tracks.get(track))
    }

    // What turns on when the person turns captions on without choosing.
    pub fn default_for(&self, audio_track: Option<&str>) -> Option<&CaptionTrack> {
        self.tracks.get(self.choice(audio_track)?.default?)
    }

    // Translates signs and foreign speech. Shown while captions are off.
    pub fn forced_for(&self, audio_track: Option<&str>) -> Option<&CaptionTrack> {
        self.tracks.get(self.choice(audio_track)?.forced?)
    }

    // Whether YouTube advises to start with captions, for example with a dub.
    pub fn is_on_for(&self, audio_track: Option<&str>) -> bool {
        self.choice(audio_track).is_some_and(|choice| choice.is_on)
    }

    fn choice(&self, audio_track: Option<&str>) -> Option<&Choice> {
        self.choices
            .iter()
            .find(|choice| audio_track.is_some() && choice.audio_track.as_deref() == audio_track)
            .or_else(|| self.choices.get(self.default_choice))
            .or_else(|| self.choices.first())
    }
}

impl CaptionTrack {
    fn read(track: &Value) -> Option<Self> {
        let url = Url::parse("https://www.youtube.com").ok()?.join(track["baseUrl"].as_str()?).ok()?;
        let language = track["languageCode"].as_str()?.to_owned();
        let id = track["vssId"].as_str().unwrap_or(&language).to_owned();
        is_youtube(&url).then(|| Self {
            name: text(&track["name"]).filter(|name| !name.is_empty()).unwrap_or_else(|| language.clone()),
            is_auto_generated: track["kind"] == "asr" || id.starts_with("a."),
            is_translatable: track["isTranslatable"].as_bool().unwrap_or(false),
            is_right_to_left: track["rtl"].as_bool().unwrap_or(false),
            id,
            language,
            url,
        })
    }

    fn address(&self, translate_to: Option<&str>) -> Url {
        let mut url = self.url.clone();
        // `xosf` replaces the places of the captions with useless ones.
        let fields: Vec<_> = self
            .url
            .query_pairs()
            .into_owned()
            .filter(|(name, _)| !matches!(name.as_str(), "fmt" | "tlang" | "xosf"))
            .collect();
        let mut query = url.query_pairs_mut();
        query.clear().extend_pairs(fields).append_pair("fmt", "srv3");
        // Captions that are translated into their own language come out damaged.
        if let Some(language) = translate_to.filter(|&language| language != self.language) {
            query.append_pair("tlang", language);
        }
        drop(query);
        url
    }
}

impl Captions {
    pub fn new(mut cues: Vec<Cue>) -> Self {
        cues.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut latest = 0.0_f64;
        let ends = cues.iter().map(|cue| {
            latest = latest.max(cue.end);
            latest
        });
        Self { ends: ends.collect(), cues }
    }

    pub fn cues(&self) -> &[Cue] {
        &self.cues
    }

    pub fn at(&self, time: f64) -> impl Iterator<Item = &Cue> {
        let first = self.ends.partition_point(|&end| end <= time);
        let last = self.cues.partition_point(|cue| cue.start <= time);
        self.cues.get(first..last).unwrap_or_default().iter().filter(move |cue| cue.end > time)
    }
}
