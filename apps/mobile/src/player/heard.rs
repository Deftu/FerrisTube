use std::sync::Arc;

use anyhow::Result;
use ferristube_innertube::{Captions, Chapter as Found};
use ferristube_player::Phase;
use ferristube_ui::captions::{CaptionChoice, CaptionStore};
use ferristube_wasm::{Chapter, PlayState};
use gpui::{App, Context, SharedString};

use super::{Player, Stage};
use crate::settings::Settings;
use crate::user_extensions::{Heard, UserExtensions};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

// What only the video's page says, made once for each page, and only if there is an extension.
pub struct Facts {
    // Neither private nor unlisted.
    pub is_public: bool,
    // Its id and its name.
    pub channel: Option<(SharedString, SharedString)>,
    chapters: Arc<[Chapter]>,
    description: Arc<str>,
    published: Option<Arc<str>>,
}

// "Mar 5, 2026" or "Premiered Mar 5, 2026" as 2026-03-05. Nothing for anything else.
fn plain_date(text: &str) -> Option<Arc<str>> {
    let mut words = text.rsplit(' ');
    let year: u16 = words.next()?.parse().ok()?;
    let day: u8 = words.next()?.strip_suffix(',')?.parse().ok().filter(|day| (1..=31).contains(day))?;
    let month = words.next()?;
    let month = MONTHS.iter().position(|name| *name == month)? + 1;
    Some(format!("{year:04}-{month:02}-{day:02}").into())
}

impl Player {
    // Belongs wherever the page or the extensions can be new.
    pub(super) fn learn_for_extensions(&mut self, cx: &mut Context<Self>) {
        if UserExtensions::get(cx).all().is_empty() {
            return;
        }
        let watch = self.watch.read(cx);
        let Some(is_public) = watch.audience_is_public() else { return };
        let chapter = |chapter: &Found| Chapter { title: chapter.title.clone(), start: chapter.start };
        self.facts = Some(Facts {
            is_public,
            channel: watch.channel().map(|(id, name)| (SharedString::from(id.to_owned()), name.clone())),
            chapters: watch.chapters().iter().map(chapter).collect(),
            description: watch.description().into(),
            published: watch.exact_line().rsplit(" · ").next().and_then(plain_date),
        });
        cx.notify();
    }

    // Nothing until the page says whether the video is public, and never anything about a download.
    pub fn heard(&self) -> Option<Heard<'_>> {
        let content = self.content.as_ref().filter(|content| content.saved.is_none())?;
        let facts = self.facts.as_ref()?;
        let found = &content.found;
        let status = content.screen.playback.status();
        let state = match (&self.stage, status.phase) {
            // The video waits behind it, and an ad is nobody's business. One after the video doesn't bring it back.
            (Stage::Ad, Phase::Ended) => PlayState::Ended,
            (Stage::Ad, _) => PlayState::Paused,
            (Stage::Video, _) if status.error.is_some() => PlayState::Paused,
            (Stage::Video, Phase::Playing) => PlayState::Playing,
            (Stage::Video, Phase::Paused) => PlayState::Paused,
            (Stage::Video, Phase::Ended) => PlayState::Ended,
            (Stage::Video, Phase::Buffering) => PlayState::Loading,
            _ => return None,
        };
        // From the video itself. What is on screen can be an ad, which has a length of its own.
        let is_live = content.live.is_some() && status.live.as_ref().map_or(found.is_live(), |live| !live.is_over);
        let length = if status.duration > 0.0 { status.duration } else { found.duration };
        Some(Heard {
            video_id: &found.video_id,
            title: &found.title,
            channel: facts.channel.as_ref(),
            length: Some(length).filter(|&length| length > 0.0 && !is_live),
            is_live,
            is_public: facts.is_public,
            state,
            position: status.position,
            speed: self.rate(),
            chapters: &facts.chapters,
            description: &facts.description,
            published: facts.published.as_ref(),
        })
    }

    // The ones a person would get, whether or not they show. Nothing if the video has none.
    pub fn load_captions_for(
        &self,
        video_id: &str,
        cx: &App,
    ) -> Option<impl Future<Output = Result<Captions>> + use<>> {
        let content = self.content.as_ref().filter(|content| content.found.video_id == video_id)?;
        let track = match self.captions.shown() {
            Some(choice) => choice.track.clone(),
            None => {
                let saved = cx.global::<Settings>().captions();
                CaptionChoice::suggest(&content.found.captions, self.audio_track(), saved, true)?.track
            }
        };
        let (youtube, found) = (self.backend.youtube.clone(), content.found.clone());
        Some(self.backend.run(async move { youtube.captions(&found, &track, None).await }))
    }
}
