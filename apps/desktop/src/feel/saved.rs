use std::mem::replace;
use std::time::Duration;

use ferristube_gpui_sys::{SYSTEM, WindowPlace};
use gpui::Feel as Snapshot;
use serde::{Deserialize, Serialize};

use super::choice::choice;

pub const FRAME_RATES: (u16, u16) = (10, 500);
// In percent.
pub const SPEEDS: (u16, u16) = (50, 200);
pub const SCROLL_SPEEDS: (u16, u16) = (50, 300);
pub const SIZES: [u16; 9] = [75, 80, 90, 100, 110, 125, 150, 175, 200];
// In percent. Beyond this, white text is hard to read when the desktop behind it is white too.
pub const SEE_THROUGH: (u16, u16) = (0, 40);
// In milliseconds.
pub const TOOLTIP_DELAYS: (u16, u16) = (0, 2000);

const RATE_BEHIND: u16 = 30;
const RATE_ON_BATTERY: u16 = 60;

choice! {
    FrameRate {
        Display = "display", "Same as your monitor";
        Thirty = "30", "30";
        Sixty = "60", "60";
        OneTwenty = "120", "120";
        Custom = "custom", "Custom";
    }
}

choice! {
    Animations {
        System = "system", SYSTEM.words("Same as Windows", "Same as your system");
        On = "on", "On";
        Off = "off", "Off";
    }
}

choice! {
    PerRow {
        Automatic = "automatic", "Automatic";
        Fewer = "fewer", "Fewer, larger";
        More = "more", "More, smaller";
    }
}

choice! {
    OpensAs {
        AsLeft = "as-left", "As you left it";
        Usual = "usual", "In its usual size";
        Maximized = "maximized", "Maximized";
    }
}

// How the app looks, moves and starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedFeel {
    pub frame_rate: FrameRate,
    pub custom_frame_rate: u16,
    pub slows_behind: bool,
    pub slows_on_battery: bool,
    pub shows_frame_rate: bool,
    pub animations: Animations,
    pub animation_speed: u16,
    pub smooth_scrolling: bool,
    pub scrolling_speed: u16,
    pub middle_click_scrolling: bool,
    pub see_through: u16,
    pub size: u16,
    pub per_row: PerRow,
    pub tooltips: bool,
    pub tooltip_delay: u16,
    pub opens_as: OpensAs,
    // A file without this can say "usual" although nobody has chosen that.
    #[serde(default = "no")]
    is_opening_chosen: bool,
    pub stays_on_top: bool,
    // Only while the app keeps running in the background.
    pub starts_with_windows: bool,
    #[serde(with = "place")]
    pub window: Option<WindowPlace>,
}

impl Default for SavedFeel {
    fn default() -> Self {
        Self {
            frame_rate: FrameRate::default(),
            custom_frame_rate: 90,
            slows_behind: false,
            slows_on_battery: false,
            shows_frame_rate: false,
            animations: Animations::default(),
            animation_speed: 100,
            smooth_scrolling: true,
            scrolling_speed: 100,
            middle_click_scrolling: true,
            see_through: 0,
            size: 100,
            per_row: PerRow::default(),
            tooltips: true,
            tooltip_delay: 500,
            opens_as: OpensAs::default(),
            is_opening_chosen: true,
            stays_on_top: false,
            starts_with_windows: false,
            window: None,
        }
    }
}

const fn no() -> bool {
    false
}

impl SavedFeel {
    // Right after it was read.
    pub fn renew(&mut self) {
        if !replace(&mut self.is_opening_chosen, true) && self.opens_as == OpensAs::Usual {
            self.opens_as = OpensAs::AsLeft;
        }
    }

    // For everything that is drawn.
    pub fn snapshot(&self, is_on_battery: bool) -> Snapshot {
        let share = |percent: u16, (min, max): (u16, u16)| f32::from(percent.clamp(min, max)) / 100.0;
        let interval = |rate: u16| Duration::from_secs(1) / u32::from(rate);
        let chosen = match self.frame_rate {
            FrameRate::Display => None,
            FrameRate::Thirty => Some(30),
            FrameRate::Sixty => Some(60),
            FrameRate::OneTwenty => Some(120),
            FrameRate::Custom => Some(self.custom_frame_rate.clamp(FRAME_RATES.0, FRAME_RATES.1)),
        };
        let on_battery = (is_on_battery && self.slows_on_battery).then_some(RATE_ON_BATTERY);
        Snapshot {
            frame_interval: chosen.into_iter().chain(on_battery).min().map(interval),
            inactive_frame_interval: self.slows_behind.then(|| interval(RATE_BEHIND)),
            animation_speed: share(self.animation_speed, SPEEDS),
            glides: self.smooth_scrolling,
            wheel_speed: share(self.scrolling_speed, SCROLL_SPEEDS),
            tooltip_delay: self
                .tooltips
                .then(|| Duration::from_millis(self.tooltip_delay.min(TOOLTIP_DELAYS.1).into())),
        }
    }

    pub fn reduces_motion(&self, is_on_in_system: bool) -> bool {
        match self.animations {
            Animations::System => !is_on_in_system,
            Animations::On => false,
            Animations::Off => true,
        }
    }

    // How much of what is behind the window shows, from 0 to 1.
    pub fn see_through(&self) -> f32 {
        f32::from(self.see_through.min(SEE_THROUGH.1)) / 100.0
    }

    pub fn scale(&self) -> f32 {
        f32::from(self.size.clamp(SIZES[0], SIZES[SIZES.len() - 1])) / 100.0
    }

    // The next larger or smaller size, unless there is none.
    pub fn next_size(&self, is_larger: bool) -> Option<u16> {
        if is_larger {
            SIZES.into_iter().find(|size| *size > self.size)
        } else {
            SIZES.into_iter().rev().find(|size| *size < self.size)
        }
    }
}

impl PerRow {
    // From how many fit in their usual size.
    pub fn columns(self, usual: usize) -> usize {
        match self {
            Self::Automatic => usual,
            Self::Fewer => (usual * 7 / 10).max(1),
            Self::More => (usual * 4).div_ceil(3).max(usual + 1),
        }
    }
}

pub mod place {
    use super::{Deserialize, Serialize, WindowPlace};
    use serde::{Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Saved {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        is_maximized: bool,
    }

    pub fn serialize<S: Serializer>(place: &Option<WindowPlace>, serializer: S) -> Result<S::Ok, S::Error> {
        let saved = place.map(|WindowPlace { left, top, right, bottom, is_maximized }| Saved {
            left,
            top,
            right,
            bottom,
            is_maximized,
        });
        saved.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<WindowPlace>, D::Error> {
        let saved = Option::<Saved>::deserialize(deserializer)?;
        let saved = saved.filter(|place| place.left < place.right && place.top < place.bottom);
        Ok(saved.map(|Saved { left, top, right, bottom, is_maximized }| WindowPlace {
            left,
            top,
            right,
            bottom,
            is_maximized,
        }))
    }
}
