use ferristube_backend::short;
use ferristube_downloads::Info;
use ferristube_gpui_sys::write_date;
use ferristube_ui::downloads::page_of;
use gpui::prelude::*;
use gpui::{App, Context, Div, SharedString, div, px};
use jiff::tz::TimeZone;

use super::WatchPage;
use super::details::text_button;
use super::saved_comments::SavedComments;
use crate::downloads::DownloadList;
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::theme::Theme;

// What the page has of YouTube.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    YouTube,
    // The person chose the download, so YouTube isn't asked for anything.
    Download,
    // YouTube couldn't be reached.
    DownloadInstead,
}

impl WatchPage {
    // For a video that plays from the downloads.
    pub fn open_saved(&mut self, video_id: String, cx: &mut Context<Self>) {
        self.clear(video_id, None, cx);
        self.origin = Origin::Download;
        self.load_saved(cx);
        cx.notify();
    }

    pub(super) fn load_saved(&mut self, cx: &mut Context<Self>) {
        let Ok(id) = self.video_id.parse() else { return };
        let saved = DownloadList::of(cx).read(cx).downloads().saved(id);
        self.load = Some(cx.spawn(async move |this, cx| {
            // The player says what is wrong with it.
            let Ok(saved) = saved.await else { return };
            let comments = this.update(cx, |this, cx| {
                if this.origin == Origin::YouTube {
                    this.origin = Origin::DownloadInstead;
                }
                this.show(page_of(&saved), cx);
                if let Some(details) = &mut this.details {
                    details.saved = Some(SavedFacts::new(&saved.info));
                }
                DownloadList::of(cx).read(cx).downloads().comments(&saved)
            });
            let Ok(comments) = comments else { return };
            match comments.await {
                Ok(comments) => {
                    let _ = this.update(cx, |this, cx| {
                        this.saved_comments = SavedComments::new(comments);
                        cx.notify();
                    });
                }
                Err(problem) => log::warn!("the saved comments can't be read: {problem}"),
            }
        }));
    }

    pub(super) fn render_source(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let is_instead = self.player.read(cx).offline()?.is_instead;
        let text = if is_instead {
            "YouTube can't be reached, so your download is playing."
        } else {
            "Playing from your downloads."
        };
        let line = div()
            .flex()
            .items_center()
            .gap_3()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text_secondary)
            .child(Icon::DownloadDone.view(20.0, theme.text_secondary))
            .child(div().min_w_0().child(text));
        Some(line.when(!is_instead, |line| {
            line.child(text_button("watch-on-youtube", theme).child("Watch on YouTube").on_click(
                cx.listener(|this, _, _, cx| cx.emit(PageEvent::Go(Place::video(this.video_id.to_string())))),
            ))
        }))
    }
}

// What the page of a download says that the one on YouTube has buttons for, or is newer there.
pub struct SavedFacts {
    // Reads like "2.3B views • 14M likes • as of 30 Dec 2026".
    counts: Option<SharedString>,
    exact_counts: Option<SharedString>,
    dislikes: Option<SharedString>,
    better_title: Option<SharedString>,
    day: Option<SharedString>,
}

impl SavedFacts {
    fn new(info: &Info) -> Self {
        let likes = info.likes.as_ref().map(|likes| format!("{likes} likes"));
        let counts = |views: Option<&String>| {
            let counts: Vec<_> = [views, likes.as_ref()].into_iter().flatten().map(String::as_str).collect();
            (!counts.is_empty()).then(|| counts.join(" • ").into())
        };
        let day = info.asked.and_then(|asked| {
            let day = asked.to_zoned_datetime(TimeZone::system()).date();
            write_date(day.year().try_into().ok()?, day.month().try_into().ok()?, day.day().try_into().ok()?)
        });
        Self {
            counts: counts(info.views.as_ref()),
            exact_counts: counts(info.exact_views.as_ref().or(info.views.as_ref())),
            dislikes: info.dislikes.map(|count| format!("{} dislikes (estimate)", short(count)).into()),
            better_title: info.better_title.clone().map(Into::into),
            day: day.map(|day| format!("as of {day}").into()),
        }
    }

    pub(super) fn counts(&self, is_exact: bool, cx: &App) -> Option<SharedString> {
        let counts = if is_exact { &self.exact_counts } else { &self.counts };
        let dislikes = self.dislikes.as_ref().filter(|_| cx.global::<Extensions>().has_dislikes());
        let counts: Vec<_> = [counts.as_ref(), dislikes].into_iter().flatten().map(AsRef::as_ref).collect();
        let day = self.day.as_ref().map(AsRef::as_ref);
        (!counts.is_empty()).then(|| counts.into_iter().chain(day).collect::<Vec<&str>>().join(" • ").into())
    }

    pub(super) fn better_title(&self, cx: &App) -> Option<SharedString> {
        self.better_title.clone().filter(|_| cx.global::<Extensions>().has_better_titles())
    }
}
