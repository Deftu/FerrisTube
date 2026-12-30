use std::time::{SystemTime, UNIX_EPOCH};

use ferristube_discord::{Choices, Status, Watching};
use ferristube_innertube::Watch;
use gpui::{App, Global};

use crate::extensions::Extensions;

// A smaller jump is only the clock being read at another moment.
const JUMP: i64 = 2000;

// Which part of the app plays. Only the one that is shown can take its status away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Video,
    Short,
}

// What people may see of a video. There is none for a private or unlisted one.
pub struct Shareable {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    // False if it could be unlisted. Then people only see that you're watching.
    pub is_named: bool,
}

#[derive(Clone, Copy)]
pub struct Moment {
    pub position: f64,
    pub speed: f64,
    pub duration: f64,
}

#[derive(Default)]
struct Discord {
    // Nothing until there is something to show.
    status: Option<Status>,
    shown: Option<Shown>,
}

struct Shown {
    source: Source,
    watching: Watching,
    choices: Choices,
}

impl Global for Discord {}

impl Shareable {
    pub fn of(video_id: &str, watch: &Watch) -> Option<Self> {
        watch.is_public.then(|| Self {
            video_id: video_id.to_owned(),
            title: watch.title.clone(),
            channel: watch.channel.name.clone(),
            channel_id: watch.channel.id.clone(),
            is_named: true,
        })
    }
}

// Cheap enough for every tick of a player. `playing` is nothing while it's paused.
pub fn show(source: Source, playing: Option<(&Shareable, Moment)>, cx: &mut App) {
    let choices = cx.global::<Extensions>().discord().cloned();
    let discord = cx.default_global::<Discord>();
    let (Some((video, moment)), Some(choices)) = (playing, choices) else {
        if discord.shown.as_ref().is_some_and(|shown| shown.source == source) {
            discord.shown = None;
            if let Some(status) = &discord.status {
                status.show(None);
            }
        }
        return;
    };
    let choices = Choices { shows_video: choices.shows_video && video.is_named, ..choices };
    let started = now() - milliseconds(moment.position / moment.speed);
    let is_shown = discord.shown.as_ref().is_some_and(|shown| {
        shown.watching.video_id == video.video_id
            && shown.choices == choices
            && (shown.watching.started - started).abs() < JUMP
    });
    if is_shown {
        return;
    }
    let is_known = moment.duration > 0.0;
    let watching = Watching {
        video_id: video.video_id.clone(),
        title: video.title.clone(),
        channel: video.channel.clone(),
        channel_id: video.channel_id.clone(),
        started,
        ends: is_known.then(|| started + milliseconds(moment.duration / moment.speed)),
    };
    discord.status.get_or_insert_with(Status::start).show(Some((watching.clone(), choices.clone())));
    discord.shown = Some(Shown { source, watching, choices });
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

fn milliseconds(seconds: f64) -> i64 {
    (seconds * 1000.0) as i64
}
