use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::form_urlencoded;

use crate::json::{array, number};
use crate::sphere::SphereFormat;

#[derive(Clone, Debug)]
pub struct VideoFormat {
    pub label: String,
    // The number in the label. Wide videos have fewer rows than it says.
    pub quality: u32,
    pub width: u32,
    pub height: u32,
    pub frame_rate: u32,
    pub codec: VideoCodec,
    pub is_premium: bool,
    pub is_hdr: bool,
    // Set if the picture goes all around the person.
    pub sphere: Option<SphereFormat>,
    pub(crate) source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VideoCodec {
    // In the order they're preferred: AV1 is slow on machines that can't decode it in hardware.
    H264,
    Av1,
    Vp9,
}

// When to take AV1 where YouTube also has another codec, in the website's words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Av1 {
    #[default]
    Auto,
    Sd,
    Always,
}

pub(crate) struct Videos {
    // One of each quality, without HDR.
    pub regular: Vec<VideoFormat>,
    // These can come once per codec, because few graphics cards decode all of them.
    pub hdr: Vec<VideoFormat>,
    // What `regular` has in another codec.
    pub others: Vec<VideoFormat>,
}

// Changes that YouTube has made to the sound, for whoever likes them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioTaste {
    pub stable_volume: bool,
    pub voice_boost: bool,
}

#[derive(Clone, Debug)]
pub struct AudioFormat {
    pub bitrate: u64,
    pub is_opus: bool,
    pub is_stable_volume: bool,
    pub is_voice_boost: bool,
    pub is_default_track: bool,
    // An `AudioTrack::id`. Nothing if the video has only one language.
    pub track: Option<Arc<str>>,
    pub loudness_db: Option<f64>,
    pub(crate) source: Source,
}

#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub url: String,
    pub signature: Option<Signature>,
}

#[derive(Clone, Debug)]
pub(crate) struct Signature {
    pub parameter: String,
    pub challenge: String,
}

#[derive(Clone, Debug)]
pub struct Stream {
    pub url: String,
    pub user_agent: &'static str,
    pub available_at: Option<Instant>,
}

impl Source {
    pub fn read(format: &Value) -> Option<Self> {
        if let Some(url) = format["url"].as_str() {
            return Some(Self { url: url.to_owned(), signature: None });
        }
        let (mut url, mut challenge, mut parameter) = (None, None, "signature".to_owned());
        for (name, value) in form_urlencoded::parse(format["signatureCipher"].as_str()?.as_bytes()) {
            match &*name {
                "url" => url = Some(value.into_owned()),
                "s" => challenge = Some(value.into_owned()),
                "sp" => parameter = value.into_owned(),
                _ => {}
            }
        }
        Some(Self { url: url?, signature: Some(Signature { parameter, challenge: challenge? }) })
    }
}

fn is_playable(format: &Value) -> bool {
    format["drmFamilies"].is_null()
}

fn is_hdr(format: &Value) -> bool {
    let transfer = format["colorInfo"]["transferCharacteristics"].as_str().unwrap_or_default();
    transfer.contains("SMPTEST2084") || transfer.contains("ARIB_STD_B67")
}

impl VideoFormat {
    // `rows` is how many pixels tall the player is.
    pub fn best_for(formats: &[Self], rows: u32) -> Option<&Self> {
        let regular = || formats.iter().filter(|format| !format.is_premium);
        let quality = regular().map(|format| format.quality).filter(|&quality| quality >= rows).min();
        let quality = quality.or_else(|| regular().map(|format| format.quality).max())?;
        regular().find(|format| format.quality == quality)
    }
}

impl AudioFormat {
    pub fn best(formats: &[Self], taste: AudioTaste) -> Option<&Self> {
        Self::best_in(formats.iter(), taste)
    }

    // `track` is an `AudioTrack::id`.
    pub fn best_of_track<'a>(formats: &'a [Self], track: &str, taste: AudioTaste) -> Option<&'a Self> {
        Self::best_in(formats.iter().filter(|format| format.track.as_deref() == Some(track)), taste)
    }

    // Like the website, the voice comes first where YouTube doesn't have both.
    fn best_in<'a>(formats: impl Iterator<Item = &'a Self> + Clone, taste: AudioTaste) -> Option<&'a Self> {
        let has_voice = formats.clone().any(|format| format.is_voice_boost == taste.voice_boost);
        let mut left = formats.filter(|format| !has_voice || format.is_voice_boost == taste.voice_boost);
        left.clone().find(|format| format.is_stable_volume == taste.stable_volume).or_else(|| left.next())
    }

    // Whether there's a choice, as many videos only come with one of both kinds.
    pub fn has_both(formats: &[Self], is_one: fn(&Self) -> bool) -> bool {
        formats.iter().any(is_one) && !formats.iter().all(is_one)
    }

    pub fn taste(&self) -> AudioTaste {
        AudioTaste { stable_volume: self.is_stable_volume, voice_boost: self.is_voice_boost }
    }
}

pub(crate) fn videos(streaming: &Value) -> Videos {
    let mut formats: Vec<_> = array(&streaming["adaptiveFormats"])
        .iter()
        .filter(|format| is_playable(format))
        .filter_map(|format| {
            let mime = format["mimeType"].as_str()?;
            let codec = match mime.split_once("codecs=\"")?.1.get(..4)? {
                "av01" => VideoCodec::Av1,
                "vp9\"" | "vp09" => VideoCodec::Vp9,
                "avc1" => VideoCodec::H264,
                _ => return None,
            };
            let label = format["qualityLabel"].as_str()?.to_owned();
            let digits = label.split(|c: char| !c.is_ascii_digit()).next()?;
            Some(VideoFormat {
                quality: digits.parse().ok()?,
                is_premium: label.contains("Premium"),
                label,
                is_hdr: is_hdr(format),
                sphere: SphereFormat::read(format),
                width: format["width"].as_u64()? as u32,
                height: format["height"].as_u64()? as u32,
                frame_rate: format["fps"].as_u64().unwrap_or(30) as u32,
                codec,
                source: Source::read(format)?,
            })
        })
        .collect();
    formats.sort_by_key(|format| {
        (u64::from(format.width) * u64::from(format.height), format.frame_rate, format.is_premium, format.codec)
    });
    formats.reverse();
    let (mut hdr, mut regular): (Vec<_>, Vec<_>) = formats.into_iter().partition(|format| format.is_hdr);
    let mut others = Vec::new();
    regular.dedup_by(|worse, better| {
        let is_same = worse.label == better.label;
        if is_same && worse.codec != better.codec {
            others.push(worse.clone());
        }
        is_same
    });
    hdr.dedup_by(|worse, better| (&worse.label, worse.codec) == (&better.label, better.codec));
    Videos { regular, hdr, others }
}

pub(crate) fn audios(response: &Value) -> Vec<AudioFormat> {
    let fallback_loudness = number(&response["playerConfig"]["audioConfig"]["loudnessDb"]);
    let mut formats: Vec<_> = array(&response["streamingData"]["adaptiveFormats"])
        .iter()
        .filter(|format| is_playable(format))
        .filter_map(|format| {
            let mime = format["mimeType"].as_str().filter(|mime| mime.starts_with("audio/"))?;
            let is_opus = mime.contains("opus");
            // Surround formats (AC-3 and friends) are only for TVs.
            if !is_opus && !mime.contains("mp4a.40.2") {
                return None;
            }
            Some(AudioFormat {
                bitrate: number(&format["averageBitrate"]).or_else(|| number(&format["bitrate"]))? as u64,
                is_opus,
                is_stable_volume: format["isDrc"].as_bool().unwrap_or(false),
                is_voice_boost: format["isVb"].as_bool().unwrap_or(false),
                is_default_track: format["audioTrack"]["audioIsDefault"].as_bool().unwrap_or(true),
                track: format["audioTrack"]["id"].as_str().map(Arc::from),
                loudness_db: number(&format["loudnessDb"]).or(fallback_loudness),
                source: Source::read(format)?,
            })
        })
        .collect();
    formats.sort_by_key(|format| (format.is_default_track, format.is_opus, format.bitrate));
    formats.reverse();
    formats
}
