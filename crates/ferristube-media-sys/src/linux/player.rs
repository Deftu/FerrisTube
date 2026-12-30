use std::collections::HashMap;
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{Result, interface};

use crate::{Media, Press};

const TRACK: &str = "/dev/deftu/FerrisTube/track";
// A smaller jump is only the clock being read at another moment.
const JUMP: Duration = Duration::from_millis(500);

pub struct Player {
    media: Media,
    told: Instant,
    // Its address.
    picture: Option<String>,
    // Goes up with every title, for whoever wants to move within one of them.
    track: u32,
    presses: UnboundedSender<Press>,
}

#[derive(Clone, Copy, Default)]
pub struct Changes {
    has_words: bool,
    has_state: bool,
    has_speed: bool,
    has_buttons: bool,
    has_jumped: bool,
}

impl Player {
    pub fn new(media: Media, presses: UnboundedSender<Press>) -> Self {
        Self { media, told: Instant::now(), picture: None, track: 0, presses }
    }

    pub fn show(&mut self, media: Media) -> Changes {
        let was = &self.media;
        let is_other = was.title != media.title || was.channel != media.channel;
        let changes = Changes {
            has_words: is_other || was.length != media.length,
            has_state: was.is_playing != media.is_playing,
            has_speed: was.speed != media.speed,
            has_buttons: was.buttons != media.buttons,
            has_jumped: is_other || self.now().abs_diff(media.position) > JUMP,
        };
        self.track += u32::from(is_other);
        self.media = media;
        self.told = Instant::now();
        changes
    }

    pub fn show_picture(&mut self, address: Option<String>) -> Changes {
        self.picture = address;
        Changes { has_words: true, ..Changes::default() }
    }

    pub async fn tell(&self, changes: Changes, emitter: &SignalEmitter<'_>) -> Result<()> {
        if changes.has_words {
            self.metadata_changed(emitter).await?;
        }
        if changes.has_state {
            self.playback_status_changed(emitter).await?;
        }
        if changes.has_speed {
            self.rate_changed(emitter).await?;
            self.minimum_rate_changed(emitter).await?;
            self.maximum_rate_changed(emitter).await?;
        }
        if changes.has_buttons {
            self.can_go_next_changed(emitter).await?;
            self.can_go_previous_changed(emitter).await?;
            self.can_seek_changed(emitter).await?;
        }
        if changes.has_jumped {
            Self::seeked(emitter, microseconds(self.media.position)).await?;
        }
        Ok(())
    }

    fn now(&self) -> Duration {
        let passed = if self.media.is_playing { self.told.elapsed().as_secs_f64() * self.media.speed } else { 0.0 };
        let now = self.media.position + Duration::try_from_secs_f64(passed).unwrap_or_default();
        self.media.length.map_or(now, |length| now.min(length))
    }

    fn track_path(&self) -> String {
        format!("{TRACK}/{}", self.track)
    }

    fn press(&self, press: Press) {
        let _ = self.presses.unbounded_send(press);
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) {
        self.press(Press::Play);
    }

    fn pause(&self) {
        self.press(Press::Pause);
    }

    fn play_pause(&self) {
        self.press(Press::Toggle);
    }

    fn stop(&self) {
        self.press(Press::Stop);
    }

    fn next(&self) {
        self.press(Press::Next);
    }

    fn previous(&self) {
        self.press(Press::Previous);
    }

    fn seek(&self, offset: i64) {
        self.press(Press::SeekBy(offset as f64 / 1e6));
    }

    // For another video, or outside of this one, it does nothing.
    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        let Ok(position) = u64::try_from(position).map(Duration::from_micros) else { return };
        if track.as_str() == self.track_path() && self.media.length.is_none_or(|length| position <= length) {
            self.press(Press::SeekTo(position.as_secs_f64()));
        }
    }

    fn open_uri(&self, _address: String) {}

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        if self.media.is_playing { "Playing" } else { "Paused" }
    }

    // The player has more speeds than a desktop could offer, so it isn't changed from there.
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.media.speed
    }

    #[zbus(property)]
    fn set_rate(&self, _rate: f64) {}

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        self.media.speed
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        self.media.speed
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let media = &self.media;
        let track = ObjectPath::try_from(self.track_path()).ok().map(Value::from);
        let length = media.length.map(|length| Value::from(microseconds(length)));
        let picture = self.picture.as_deref().map(Value::from);
        let channel = media.channel.as_deref().map(|channel| Value::from(vec![channel]));
        let entries = [
            ("mpris:trackid", track),
            ("mpris:length", length),
            ("mpris:artUrl", picture),
            ("xesam:title", Some(Value::from(media.title.as_str()))),
            ("xesam:artist", channel),
        ];
        let entries = entries.into_iter().filter_map(|(name, value)| Some((name.into(), value?.try_into().ok()?)));
        entries.collect()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn set_volume(&self, _volume: f64) {}

    // Whoever shows it counts on from here, so nothing is sent for it.
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        microseconds(self.now())
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.media.buttons.has_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.media.buttons.has_previous
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.media.buttons.can_seek
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

fn microseconds(time: Duration) -> i64 {
    i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
}
