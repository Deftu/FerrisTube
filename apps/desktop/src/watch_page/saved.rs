use ferristube_backend::short;
use ferristube_downloads::{Creator, Info, Picture, Saved, SubjectList};
use ferristube_gpui_sys::write_date;
use ferristube_innertube::{
    Channel, Chapter, Collaborator, DescriptionSection, RichText, SubjectEntry, Subjects, Target, Watch,
};
use gpui::prelude::*;
use gpui::{App, Context, Div, SharedString, div, px};
use jiff::tz::TimeZone;

use super::WatchPage;
use super::details::text_button;
use super::saved_comments::SavedComments;
use crate::downloads::{DownloadList, UNTITLED, length};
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
                this.show(watch(&saved), cx);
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

fn watch(saved: &Saved) -> Watch {
    let info = &*saved.info;
    let picture = |picture: &Option<Picture>| {
        let file = saved.picture(picture.as_ref()?)?;
        Some(file.to_str()?.to_owned())
    };
    let chapters = info.chapters.iter().map(|chapter| Chapter {
        title: chapter.title.clone(),
        time: SharedString::to_string(&length(chapter.start)),
        start: chapter.start,
        thumbnail: picture(&chapter.picture),
    });
    let first = info.channels.first();
    let several = info.channels.iter().filter(|_| info.channels.len() > 1);
    let channel = Channel {
        id: saved.channel_id.clone(),
        name: saved.channel.clone(),
        avatar: first.and_then(|channel| picture(&channel.picture)),
        subscribers: first.and_then(|channel| channel.subscribers.clone()),
        is_verified: first.is_some_and(|channel| channel.is_verified),
        credit: info.credit.clone(),
        collaborators: several.map(|channel| collaborator(channel, picture(&channel.picture))).collect(),
        ..Channel::default()
    };
    let subjects = info.subjects.iter().map(|list| {
        let SubjectList { title, subtitle, entries } = list;
        let entries = entries.iter().map(|entry| SubjectEntry {
            title: entry.title.clone(),
            subtitle: entry.subtitle.clone(),
            detail: entry.detail.clone(),
            picture: picture(&entry.picture),
            target: entry.url.clone().map(Target::Web),
        });
        DescriptionSection::Subjects(Subjects {
            title: title.clone(),
            subtitle: subtitle.clone(),
            note: RichText::default(),
            entries: entries.collect(),
        })
    });
    Watch {
        title: if saved.title.is_empty() { UNTITLED.to_owned() } else { saved.title.clone() },
        date: info.date.clone(),
        exact_date: info.date.clone(),
        hashtags: (&info.hashtags).into(),
        description: (&info.description).into(),
        channel,
        chapters: chapters.collect(),
        most_replayed: info.replays.as_ref().map(Into::into),
        sections: [DescriptionSection::Chapters].into_iter().chain(subjects).collect(),
        ..Watch::default()
    }
}

fn collaborator(channel: &Creator, avatar: Option<String>) -> Collaborator {
    let details: Vec<_> = [&channel.handle, &channel.subscribers].into_iter().flatten().map(String::as_str).collect();
    Collaborator {
        id: channel.id.clone(),
        name: channel.name.clone(),
        avatar,
        details: (!details.is_empty()).then(|| details.join(" • ")),
        is_verified: channel.is_verified,
        is_subscribed: None,
    }
}
