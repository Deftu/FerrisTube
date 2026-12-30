use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_android_sys::Argument::{Bool, Float, Long, MaybeText, Text};
use ferristube_android_sys::{Topic, call_static, listen};
use futures::channel::mpsc::UnboundedSender;
use raw_window_handle::HasWindowHandle;

use crate::pictures::Pictures;
use crate::worker::Order;
use crate::{Media, Press};

const PLAYBACK: &str = "Playback";

// There is one for the whole app. While something plays, other apps are quiet, and `Pause` comes when one of them needs
// to be heard.
pub struct Session {
    pictures: Pictures,
}

struct Shown {
    media: Media,
    at: Instant,
}

impl Session {
    pub fn new(_: Option<&dyn HasWindowHandle>, folder: PathBuf) -> Result<Self> {
        Ok(Self { pictures: Pictures::new(folder) })
    }

    pub fn run(mut self, orders: &Receiver<Order>, presses: &UnboundedSender<Press>) -> Result<()> {
        let presses = presses.clone();
        listen(Topic::Media, move |event| {
            if let Some(press) = press(&event.text, event.number) {
                let _ = presses.unbounded_send(press);
            }
        });
        let mut shown: Option<Shown> = None;
        let mut picture: Option<PathBuf> = None;
        for order in orders {
            let told = match order {
                Order::Show(media) => {
                    let shown = shown.insert(Shown { media, at: Instant::now() });
                    shown.tell(picture.as_deref())
                }
                Order::ShowPicture(new) => {
                    picture = self.pictures.keep(new.as_ref()).map(Path::to_owned);
                    shown.as_ref().map_or(Ok(()), |shown| shown.tell(picture.as_deref()))
                }
                Order::Clear => {
                    picture = None;
                    self.pictures.clear();
                    shown.take().map_or(Ok(()), |_| close())
                }
            };
            if let Err(error) = told {
                log::warn!("Android wasn't told what plays: {error:#}");
            }
        }
        if shown.is_some() { close() } else { Ok(()) }
    }
}

impl Shown {
    // Android only takes everything at once.
    fn tell(&self, picture: Option<&Path>) -> Result<()> {
        let media = &self.media;
        let passed = if media.is_playing { self.at.elapsed().as_secs_f64() * media.speed } else { 0.0 };
        let position = media.position + Duration::try_from_secs_f64(passed).unwrap_or_default();
        let position = media.length.map_or(position, |length| position.min(length));
        let millis = |time: Duration| i64::try_from(time.as_millis()).unwrap_or(i64::MAX);
        // Whatever has a length can be sought there.
        let length = media.length.filter(|_| media.buttons.can_seek);
        call_static(
            PLAYBACK,
            "show",
            &[
                Text(&media.title),
                Text(media.channel.as_deref().unwrap_or_default()),
                MaybeText(picture.and_then(Path::to_str)),
                Long(length.map_or(-1, millis)),
                Long(millis(position)),
                Float(media.speed as f32),
                Bool(media.is_playing),
                Bool(media.buttons.has_previous),
                Bool(media.buttons.has_next),
            ],
        )
    }
}

fn close() -> Result<()> {
    call_static(PLAYBACK, "close", &[])
}

fn press(name: &str, number: i64) -> Option<Press> {
    Some(match name {
        "play" => Press::Play,
        "pause" => Press::Pause,
        "stop" => Press::Stop,
        "next" => Press::Next,
        "previous" => Press::Previous,
        // In milliseconds.
        "seek" => Press::SeekTo(number.max(0) as f64 / 1000.0),
        _ => return None,
    })
}
