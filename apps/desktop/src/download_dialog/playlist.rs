use std::collections::HashSet;

use ferristube_backend::downloads::{SavedDownloads, qualities, quality_name};
use ferristube_downloads::{PlaylistInfo, Quality};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, SharedString, Task, div};
use log::Level;

use super::{Chosen, DownloadDialog, Form, usual};
use crate::backend::{Backend, unless_offline};
use crate::cards::VideoCard;
use crate::downloads::{DownloadList, PlaylistOrder};
use crate::settings::Settings;
use crate::theme::Theme;

pub struct PlaylistForm {
    order: PlaylistOrder,
    quality: Option<Quality>,
    has_captions: bool,
    load: Option<Task<()>>,
    has_failed: bool,
    // Already on the list, in whatever state.
    known: usize,
}

impl PlaylistForm {
    pub fn new(order: PlaylistOrder, list: &Entity<DownloadList>, cx: &mut Context<DownloadDialog>) -> Self {
        let saved = &cx.global::<Settings>().downloads;
        let rows = |quality: Quality| match quality {
            Quality::UpTo(rows) => Some((quality, rows)),
            _ => None,
        };
        let quality = saved.quality.clone().or_else(|| usual(qualities().filter_map(rows)));
        let has_captions = saved.has_captions;
        let mut this = Self { order, quality, has_captions, load: None, has_failed: false, known: 0 };
        this.sift(list, cx);
        this.load(cx);
        this
    }

    // Only the first videos of a long playlist are on its page.
    fn load(&mut self, cx: &mut Context<DownloadDialog>) {
        let Some(mut next) = self.order.next.clone() else { return };
        let backend = cx.global::<Backend>().clone();
        let id = self.order.id.clone();
        self.load = Some(cx.spawn(async move |this, cx| {
            loop {
                let (youtube, id) = (backend.youtube.clone(), id.clone());
                let page = backend.run(async move { youtube.more_playlist(&id, &next).await }).await;
                let go_on = this.update(cx, |this, cx| {
                    let list = this.list.clone();
                    let Form::Playlist(form) = &mut this.form else { return None };
                    match page {
                        Ok(page) => {
                            let next = page.next.clone().filter(|_| !page.videos.is_empty());
                            for video in page.videos {
                                form.order.push(&(&VideoCard::from(video.video)).into());
                            }
                            form.order.next.clone_from(&next);
                            form.sift(&list, cx);
                        }
                        Err(error) => {
                            log::log!(
                                unless_offline(&error, Level::Warn),
                                "the rest of a playlist didn't load: {error:#}"
                            );
                            form.has_failed = true;
                        }
                    }
                    cx.notify();
                    form.order.next.clone().filter(|_| !form.has_failed)
                });
                match go_on {
                    Ok(Some(token)) => next = token,
                    _ => break,
                }
            }
        }));
    }

    fn sift(&mut self, list: &Entity<DownloadList>, cx: &mut Context<DownloadDialog>) {
        let list = list.read(cx);
        let mut seen = HashSet::new();
        self.order.videos.retain(|video| seen.insert(video.video_id.clone()));
        let before = self.order.videos.len();
        self.order.videos.retain(|video| list.find(&video.video_id).is_none());
        self.known += before - self.order.videos.len();
    }

    pub fn stop(&mut self) {
        self.load = None;
    }

    fn is_counting(&self) -> bool {
        self.order.next.is_some() && !self.has_failed
    }

    pub fn is_ready(&self) -> bool {
        !self.is_counting() && !self.order.videos.is_empty()
    }

    pub fn chosen(&self) -> Option<Chosen> {
        if !self.is_ready() {
            return None;
        }
        let choice =
            SavedDownloads { has_captions: self.has_captions, ..Default::default() }.choice_of(self.quality.clone()?);
        let playlist = PlaylistInfo { id: self.order.id.clone(), title: self.order.title.to_string() };
        Some(Chosen { orders: self.order.videos.clone(), choice, playlist: Some(playlist) })
    }

    pub fn step(&mut self, is_down: bool) {
        let all: Vec<_> = qualities().collect();
        let now = all.iter().position(|quality| Some(quality) == self.quality.as_ref()).unwrap_or(0);
        let next = if is_down { (now + 1).min(all.len() - 1) } else { now.saturating_sub(1) };
        self.quality = all.into_iter().nth(next);
    }

    fn count(&self) -> String {
        let count = match self.order.videos.len() {
            1 => "1 video".to_owned(),
            count => format!("{count} videos"),
        };
        match () {
            () if self.is_counting() => format!("Counting the videos... {count} so far"),
            () if self.has_failed => {
                format!("{count} to download. The rest of the playlist didn't load, so it's not included.")
            }
            () if self.order.videos.is_empty() => "There's nothing left to download here.".into(),
            () => format!("{count} to download"),
        }
    }

    fn left_out(&self) -> Option<String> {
        let reasons = [
            (self.known, "already in your downloads"),
            (self.order.live, "live or not out yet"),
            (self.order.unavailable, "unavailable"),
        ];
        let total: usize = reasons.iter().map(|(count, _)| count).sum();
        let reasons = reasons.iter().filter(|(count, _)| *count > 0);
        let reasons: Vec<_> = reasons.map(|(count, reason)| format!("{count} {reason}")).collect();
        (total > 0).then(|| format!("{total} left out: {}", reasons.join(", ")))
    }
}

impl DownloadDialog {
    pub(super) fn render_playlist(&self, form: &PlaylistForm, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let rows = qualities().enumerate().map(|(index, quality)| {
            let is_chosen = form.quality.as_ref() == Some(&quality);
            let row = self.render_quality(index, quality_name(&quality), None, is_chosen, theme);
            row.on_click(cx.listener(move |this, _, _, cx| {
                if let Form::Playlist(form) = &mut this.form {
                    form.quality = Some(quality.clone());
                    cx.notify();
                }
            }))
        });
        let captions = self
            .render_check("captions", "Download captions too", form.has_captions, &self.stops.captions, theme)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Form::Playlist(form) = &mut this.form {
                    form.has_captions = !form.has_captions;
                    cx.notify();
                }
            }));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().truncate().child(form.order.title.clone()))
            .child(
                div()
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(form.count()))
                    .children(form.left_out().map(|text| div().child(SharedString::from(text)))),
            )
            .child(self.frame_qualities(theme).children(rows))
            .child(div().child(captions).child(self.render_remember(theme, cx)))
            .into_any_element()
    }
}
