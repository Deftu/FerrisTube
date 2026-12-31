use std::mem::take;
use std::sync::Arc;

use ferristube_innertube::{CaptionLine, Captions, Cue};
use ferristube_streamer::Cover;
use ferristube_wasm::{Caption, Chapter, NowPlaying, PlayState, Upcoming, Video};
use gpui::{App, Context, Entity, SharedString, Task};

use super::UserExtensions;
use crate::player::{ChapterFact, PlayerView};
use crate::streamer::covers;

// What plays, for the extensions that may know.
pub struct Heard<'a> {
    pub video_id: &'a str,
    pub title: &'a str,
    // Its id and its name.
    pub channel: Option<&'a (SharedString, SharedString)>,
    pub length: Option<f64>,
    pub is_live: bool,
    // Neither private nor unlisted.
    pub is_public: bool,
    pub state: PlayState,
    pub position: f64,
    pub speed: f64,
    pub chapters: &'a [ChapterFact],
    pub description: &'a Arc<str>,
    // Written like 2026-03-05.
    pub published: Option<&'a Arc<str>>,
}

// What an extension was told last, but for the position.
pub struct Told {
    video_id: String,
    title: String,
    length: Option<f64>,
    state: PlayState,
    speed: f64,
    chapters: usize,
    description: Arc<str>,
}

// Loaded once for all that want them.
#[derive(Default)]
pub struct CaptionsLoad {
    video_id: String,
    captions: Option<Arc<[Caption]>>,
    waiting: Vec<SharedString>,
    load: Option<Task<()>>,
}

impl Told {
    fn is_about(&self, heard: &Heard) -> bool {
        self.video_id == heard.video_id
            && self.title == heard.title
            && self.length == heard.length
            && self.state == heard.state
            && self.speed == heard.speed
            && self.chapters == heard.chapters.len()
            && self.has_details_of(heard)
    }

    // Each page brings its own text, so there's no need to compare what is in it.
    fn has_details_of(&self, heard: &Heard) -> bool {
        Arc::ptr_eq(&self.description, heard.description)
    }
}

impl From<&Heard<'_>> for NowPlaying {
    fn from(heard: &Heard) -> Self {
        let (channel_id, channel_name) = heard.channel.cloned().unwrap_or_default();
        let video = Video {
            id: heard.video_id.to_owned(),
            title: heard.title.to_owned(),
            channel_id: channel_id.into(),
            channel_name: channel_name.into(),
            length: heard.length,
            is_live: heard.is_live,
            is_short: false,
            is_advert: false,
        };
        Self { video, state: heard.state, position: heard.position, speed: heard.speed }
    }
}

impl UserExtensions {
    // Whoever has the one player calls this once.
    pub fn follow(&mut self, player: &Entity<PlayerView>, cx: &mut Context<Self>) {
        self.player = Some(player.downgrade());
        self._subscriptions.push(cx.observe(player, |this, _, cx| this.hear_player(cx)));
    }

    // Runs with everything that the player draws, so it only looks at what has changed.
    pub(super) fn hear_player(&mut self, cx: &mut Context<Self>) {
        if !self.all.iter().any(|extension| extension.runs.is_some() && extension.manifest.permissions.playing) {
            return self.eyes.close();
        }
        let Some(player) = self.player.as_ref().and_then(|player| player.upgrade()) else { return };
        let player = player.read(cx);
        let is_changed = self.hear(player.heard().as_ref(), cx);
        self.see(&player.sight(), cx);
        if is_changed {
            self.redraw_soon(cx);
        }
    }

    // Returns whether one may show its things again, or not any more.
    fn hear(&mut self, heard: Option<&Heard>, cx: &App) -> bool {
        let mut is_changed = false;
        for extension in &mut self.all {
            if !extension.manifest.permissions.playing {
                continue;
            }
            let Some(runs) = &mut extension.runs else { continue };
            let heard = heard.filter(|heard| heard.is_public || hears_private(&extension.id, cx));
            let Some(heard) = heard else {
                if runs.told.take().is_some() {
                    runs.running.set_playing(None);
                    is_changed = true;
                }
                continue;
            };
            if runs.told.as_ref().is_some_and(|told| told.is_about(heard)) {
                runs.running.set_position(heard.position);
                continue;
            }
            let is_new = runs.told.as_ref().is_none_or(|told| told.video_id != heard.video_id);
            let has_new_chapters =
                is_new || runs.told.as_ref().is_some_and(|told| told.chapters != heard.chapters.len());
            let has_new_details = is_new || runs.told.as_ref().is_some_and(|told| !told.has_details_of(heard));
            is_changed |= runs.told.is_none();
            runs.running.set_playing(Some(heard.into()));
            if has_new_chapters {
                let chapter =
                    |chapter: &ChapterFact| Chapter { title: chapter.title.to_string(), start: chapter.start };
                runs.running.set_chapters(heard.chapters.iter().map(chapter).collect());
            }
            if has_new_details {
                runs.running.set_details(heard.description.clone(), heard.published.cloned());
            }
            runs.told = Some(Told {
                video_id: heard.video_id.to_owned(),
                title: heard.title.to_owned(),
                length: heard.length,
                state: heard.state,
                speed: heard.speed,
                chapters: heard.chapters.len(),
                description: heard.description.clone(),
            });
        }
        is_changed
    }

    // Four times a second while a video plays, whether or not anything is drawn.
    pub fn pass(&self, position: f64) {
        for runs in self.all.iter().filter_map(|extension| extension.runs.as_ref()).filter(|runs| runs.told.is_some()) {
            runs.running.set_position(position);
        }
    }

    pub(super) fn load_captions(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let Some(video_id) = self.told(id).map(|told| told.video_id.clone()) else { return };
        if self.captions.video_id != video_id {
            self.captions = CaptionsLoad { video_id: video_id.clone(), ..CaptionsLoad::default() };
        }
        self.captions.waiting.push(id.clone());
        if let Some(captions) = self.captions.captions.clone() {
            return self.pass_captions(&captions);
        }
        if self.captions.load.is_some() {
            return;
        }
        let Some(player) = self.player.as_ref().and_then(|player| player.upgrade()) else { return };
        let load = player.read(cx).load_captions_for(&video_id, cx);
        self.captions.load = Some(cx.spawn(async move |this, cx| {
            // Without any, an empty list tells it that there is nothing to wait for. After a failure too, but then the
            // next one that asks tries again.
            let captions = match load {
                Some(load) => load.await.map(|captions| spoken(&captions)),
                None => Ok(Arc::default()),
            };
            let captions = captions.inspect_err(|error| log::warn!("no captions for the extensions: {error:#}")).ok();
            let _ = this.update(cx, |this, _| {
                if this.captions.video_id == video_id {
                    this.captions.load = None;
                    this.pass_captions(&captions.clone().unwrap_or_default());
                    this.captions.captions = captions;
                }
            });
        }));
    }

    fn pass_captions(&mut self, captions: &Arc<[Caption]>) {
        for id in take(&mut self.captions.waiting) {
            let runs = self.all.iter().find(|extension| extension.id == id).and_then(|it| it.runs.as_ref());
            let runs =
                runs.filter(|runs| runs.told.as_ref().is_some_and(|told| told.video_id == self.captions.video_id));
            if let Some(runs) = runs {
                runs.running.set_captions(captions.clone());
            }
        }
    }

    fn told(&self, id: &str) -> Option<&Told> {
        self.find(id)?.runs.as_ref()?.told.as_ref()
    }
}

pub(super) fn hears_private(id: &str, cx: &App) -> bool {
    UserExtensions::preference(id, cx).hears_private && !covers(Cover::Titles, cx)
}

// Without anything that says which video it is. An ad says nothing about the video that it belongs to.
pub(super) fn unnamed(upcoming: &Upcoming) -> Upcoming {
    let video = if upcoming.video.is_advert {
        upcoming.video.clone()
    } else {
        Video {
            id: String::new(),
            title: String::new(),
            channel_id: String::new(),
            channel_name: String::new(),
            length: None,
            is_live: false,
            is_short: false,
            is_advert: false,
        }
    };
    Upcoming { video, advert_for: None }
}

pub(super) fn sees_private(id: &str, cx: &App) -> bool {
    hears_private(id, cx) && UserExtensions::preference(id, cx).sees_private
}

fn spoken(captions: &Captions) -> Arc<[Caption]> {
    let text = |line: &CaptionLine| line.spans.iter().map(|span| &*span.text).collect::<String>();
    let caption = |cue: &Cue| Caption {
        start: cue.start,
        end: cue.end,
        text: cue.lines.iter().map(text).collect::<Vec<_>>().join("\n"),
    };
    captions.cues().iter().map(caption).collect()
}
