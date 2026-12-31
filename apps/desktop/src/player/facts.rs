use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::Watch;
use gpui::{Context, SharedString};

use super::replays::Replays;
use super::view::PlayerView;
use crate::cards::CardView;
use crate::exact_dates::plain_date;

// What only the video's page knows.
#[derive(Default)]
pub struct Facts {
    pub chapters: Vec<Chapter>,
    pub replays: Option<Rc<Replays>>,
    pub end_videos: Vec<CardView>,
    // The channel, and whether you're subscribed to it.
    pub subscription: Option<(SharedString, bool)>,
    // Neither private nor unlisted. Nothing until the page says it.
    pub is_public: Option<bool>,
    // Its id and its name.
    pub channel: Option<(SharedString, SharedString)>,
    pub description: Arc<str>,
    // Written like 2026-03-05.
    pub published: Option<Arc<str>>,
}

pub struct Chapter {
    pub title: SharedString,
    pub start: f64,
}

impl Facts {
    pub fn chapter_at(&self, position: f64) -> Option<&Chapter> {
        self.chapters.iter().rev().find(|chapter| chapter.start <= position)
    }
}

impl PlayerView {
    pub fn set_facts(&mut self, watch: &mut Watch, cx: &mut Context<Self>) {
        let chapters = watch.chapters.iter();
        self.facts = Facts {
            chapters: chapters
                .map(|chapter| Chapter { title: chapter.title.clone().into(), start: chapter.start })
                .collect(),
            replays: watch.most_replayed.take().map(|data| Rc::new(Replays::new(data))),
            end_videos: take(&mut watch.end_videos).into_iter().map(Into::into).collect(),
            subscription: Some((watch.channel.id.clone().into(), watch.channel.is_subscribed)),
            is_public: Some(watch.is_public),
            channel: Some((watch.channel.id.clone().into(), watch.channel.name.clone().into())),
            description: watch.description.text.clone(),
            published: watch.exact_date.as_deref().and_then(plain_date),
        };
        self.show_watermark_subscription(&watch.channel.id, watch.channel.is_subscribed);
        self.follow_channel_speed(cx);
        cx.notify();
    }
}
