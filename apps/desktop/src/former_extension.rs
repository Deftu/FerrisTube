use std::path::PathBuf;

use ferristube_enhancer::ChannelSpeed;
use ferristube_extension::{Entry, Value as OptionValue};
use ferristube_tidy::{ALL_SHORTS, INFO as TIDY, Tidy};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::extensions::is_on;
use crate::saved_playback::{PICTURE, QUALITIES, SPEEDS, SavedPlayback, WHEEL_STEPS};
use crate::settings::Settings;

// The playback options and the player's tools were an extension once. Its name in settings files and in backups.
pub const FORMER: &str = "enhancer";
// Never from a backup: whoever made the file would choose where pictures go, which can be another computer.
pub const FOLDER: &str = "screenshot-folder";

// What hid a tool there, and what hides it today.
const TOOLS: [(&str, &str); 7] = [
    ("show-boost", "volume-boost"),
    ("show-loop", "section-loop"),
    ("show-channel-speed", "channel-speed"),
    ("show-screenshot", "screenshot-button"),
    ("show-filters", "picture-menu"),
    ("show-replayed", "most-replayed"),
    ("show-pin", "on-top-switch"),
];

pub fn adopt_saved(settings: &mut Settings) {
    let Some(choices) = settings.extensions.remove(FORMER) else { return };
    if let Value::Object(options) = json!(choices.options) {
        adopt(choices.is_on.unwrap_or(true), &options, settings);
    }
}

// Returns how many of the options were no use.
pub fn adopt(was_on: bool, options: &Map<String, Value>, settings: &mut Settings) -> usize {
    let playback = &mut settings.playback;
    if !was_on {
        let (channel_speeds, screenshots) = (playback.channel_speeds.clone(), playback.screenshots.clone());
        *playback = SavedPlayback { channel_speeds, screenshots, ..SavedPlayback::default() };
        TOOLS.iter().for_each(|(_, id)| hide(id, true, settings));
    }
    options.iter().filter(|(id, value)| adopt_option(was_on, id, value, settings).is_none()).count()
}

// Nothing if it's no use.
fn adopt_option(was_on: bool, id: &str, value: &Value, settings: &mut Settings) -> Option<()> {
    let playback = &mut settings.playback;
    // What belongs to a channel or to this computer did nothing while the extension was off, and still does nothing.
    match id {
        "channel-speeds" => {
            for entry in Vec::<Entry>::deserialize(value).ok()? {
                let (channel, speed) = entry.text.split_once(' ')?;
                let speed = speed.parse().ok().filter(|speed| SPEEDS.contains(speed))?;
                playback.channel_speeds.keep(ChannelSpeed { channel: channel.to_owned(), name: entry.name?, speed });
            }
            return Some(());
        }
        FOLDER => {
            let folder = Vec::<Entry>::deserialize(value).ok()?.into_iter().next();
            playback.screenshots.folder = folder.and_then(|entry| entry.name).map(PathBuf::from);
            return Some(());
        }
        _ if !was_on => return Some(()),
        _ => {}
    }
    match id {
        "quality" => {
            playback.quality = match value.as_str()? {
                "auto" => None,
                rows => Some(rows.parse().ok().filter(|rows| QUALITIES.contains(rows))?),
            };
        }
        "speed" => playback.speed = value.as_f64().filter(|speed| SPEEDS.contains(speed))?,
        "wheel-step" => playback.wheel_step = value.as_f64().filter(|step| WHEEL_STEPS.contains(step))?,
        "original-audio" => playback.prefers_original_audio = value.as_bool()?,
        "theater" => playback.starts_in_theater = value.as_bool()?,
        "time-left" => playback.shows_time_left = value.as_bool()?,
        "stop-at-end" => playback.stops_at_end = value.as_bool()?,
        "wheel-volume" => playback.wheel_changes_volume = value.as_bool()?,
        // The speed menu has a slider of its own.
        "show-speed" => {
            value.as_bool()?;
        }
        ALL_SHORTS => hide(ALL_SHORTS, value.as_bool()?, settings),
        _ => {
            if let Some((_, tool)) = TOOLS.iter().find(|(former, _)| *former == id) {
                hide(tool, !value.as_bool()?, settings);
                return Some(());
            }
            let part = PICTURE.iter().find(|part| part.id == id)?;
            let (least, most) = part.range;
            let number = (value.as_f64()? / 100.0) as f32;
            *(part.value)(&mut playback.picture) = Some(number).filter(|number| (least..=most).contains(number))?;
        }
    }
    Some(())
}

fn hide(id: &str, is_hidden: bool, settings: &mut Settings) {
    let was_on = is_on(&TIDY, &settings.extensions);
    let tidy = settings.extensions.entry(TIDY.id.to_owned()).or_default();
    if tidy.options.is_on(&TIDY, id) == is_hidden && (was_on || !is_hidden) {
        return;
    }
    // What else someone chose there and then switched off must not come back with it.
    if is_hidden && !was_on && Tidy::read(&tidy.options) == Tidy::default() {
        tidy.is_on = Some(true);
    }
    tidy.options.set(id, OptionValue::Switch(is_hidden));
}
