use std::ops::RangeInclusive;
use std::path::PathBuf;

use ferristube_enhancer::{ChannelSpeeds, Filters};
use ferristube_gpui_sys::Filter;
use ferristube_innertube::Av1;
use serde::{Deserialize, Serialize};

pub const QUALITIES: [u32; 6] = [2160, 1440, 1080, 720, 480, 360];
pub const SPEEDS: RangeInclusive<f64> = 0.25..=2.0;
// In percent.
pub const WHEEL_STEPS: RangeInclusive<f64> = 1.0..=20.0;

// How every video plays, until something else is picked for it. The default is youtube.com's own behaviour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPlayback {
    // The number in a quality's label. Nothing means Auto.
    pub quality: Option<u32>,
    pub av1: Av1,
    pub speed: f64,
    pub picture: Filters,
    // Instead of a dub that YouTube made and picked.
    pub prefers_original_audio: bool,
    // Whether songs and music videos start where they were left, too. Only counts if other videos do.
    pub continues_music: bool,
    pub shows_time_left: bool,
    pub stops_at_end: bool,
    pub starts_in_theater: bool,
    pub wheel_changes_volume: bool,
    // In percent.
    pub wheel_step: f64,
    pub channel_speeds: ChannelSpeeds,
    pub screenshots: SavedScreenshots,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedScreenshots {
    // Nothing for the usual one.
    pub folder: Option<PathBuf>,
    // What was chosen last.
    pub keep: Keep,
}

// Where a screenshot goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Keep {
    #[default]
    Clipboard,
    File,
}

// Of the menu's 100%. The shader can do more than looks good.
const SHARPEST: f32 = 2.0;

pub fn filter(filters: Filters) -> Filter {
    let Filters { brightness, contrast, saturation, sharpness } = filters;
    Filter { brightness, contrast, saturation, sharpness: sharpness * SHARPEST }
}

// One of the numbers that make up a picture.
pub struct PicturePart {
    pub id: &'static str,
    pub name: &'static str,
    pub range: (f32, f32),
    pub value: fn(&mut Filters) -> &mut f32,
}

pub static PICTURE: [PicturePart; 4] = [
    PicturePart { id: "brightness", name: "Brightness", range: (0.5, 1.5), value: |filters| &mut filters.brightness },
    PicturePart { id: "contrast", name: "Contrast", range: (0.5, 1.5), value: |filters| &mut filters.contrast },
    PicturePart { id: "saturation", name: "Saturation", range: (0.0, 2.0), value: |filters| &mut filters.saturation },
    PicturePart { id: "sharpness", name: "Sharpness", range: (0.0, 1.0), value: |filters| &mut filters.sharpness },
];

impl Default for SavedPlayback {
    fn default() -> Self {
        Self {
            quality: None,
            av1: Av1::Auto,
            speed: 1.0,
            picture: Filters::default(),
            prefers_original_audio: false,
            continues_music: false,
            shows_time_left: false,
            stops_at_end: false,
            starts_in_theater: false,
            wheel_changes_volume: false,
            wheel_step: 5.0,
            channel_speeds: ChannelSpeeds::default(),
            screenshots: SavedScreenshots::default(),
        }
    }
}

impl SavedPlayback {
    // Someone can have written anything into the file.
    pub fn limit(&mut self) {
        self.speed = self.speed.clamp(*SPEEDS.start(), *SPEEDS.end());
        self.wheel_step = self.wheel_step.clamp(*WHEEL_STEPS.start(), *WHEEL_STEPS.end());
        for part in &PICTURE {
            let value = (part.value)(&mut self.picture);
            *value = value.clamp(part.range.0, part.range.1);
        }
    }

    // How much one step of the wheel changes the volume, where 1 is all of it. Nothing if the page scrolls.
    pub fn wheel_volume(&self) -> Option<f32> {
        self.wheel_changes_volume.then_some(self.wheel_step as f32 / 100.0)
    }
}
