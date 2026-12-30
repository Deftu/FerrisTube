use std::rc::Rc;

use ferristube_innertube::{PlaylistPanel, Step};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, FontWeight, Role, SharedString, div, px};

use super::{Watch, WatchEvent};
use crate::destination::Destination;
use crate::video::{InPlaylist, Video};

// Guessed.
const SIDE: f32 = 12.0;
const ROW: f32 = 60.0;

// The video's place in the playlist that it plays in, and what is around it.
pub struct Course {
    id: String,
    title: SharedString,
    // "2 / 49"
    place: SharedString,
    // A mix has none.
    has_page: bool,
    pub previous: Option<Rc<Video>>,
    pub next: Option<Rc<Video>>,
}

impl Course {
    pub fn new(video_id: &str, playing: &InPlaylist, panel: PlaylistPanel, steps: &[Step]) -> Self {
        let current = panel.videos.iter().position(|video| video.video_id == video_id);
        let place = match (current, panel.total) {
            (Some(current), Some(total)) => format!("{} / {total}", panel.first as usize + current + 1),
            (None, Some(total)) => format!("{total} videos"),
            (_, None) => "Mix".to_owned(),
        };
        let is_shuffled = playing.is_shuffled;
        let videos: Vec<Video> = panel.videos.into_iter().map(Into::into).collect();
        let part = |video: &Video, params: Option<String>| {
            let playlist = InPlaylist { id: panel.id.clone(), is_shuffled, params };
            Rc::new(Video { playlist: Some(Rc::new(playlist)), ..video.clone() })
        };
        // YouTube says what comes next, but not what came before. After the last one, its step leads out of the playlist.
        let step = steps.iter().find(|step| !step.is_looped && step.is_shuffled == is_shuffled);
        let next = match step {
            Some(step) => step.playlist.is_some().then(|| {
                let known = videos.iter().find(|video| *video.id == *step.video_id);
                part(known.unwrap_or(&Video::with_id(step.video_id.clone())), step.params.clone())
            }),
            None => {
                let following = current.filter(|_| !is_shuffled).and_then(|current| videos.get(current + 1));
                following.map(|video| part(video, None))
            }
        };
        let before = current.filter(|_| !is_shuffled).and_then(|current| current.checked_sub(1));
        let previous = before.and_then(|before| videos.get(before)).map(|video| part(video, None));
        Self {
            title: panel.title.into(),
            place: place.into(),
            has_page: panel.total.is_some(),
            previous,
            next,
            id: panel.id,
        }
    }
}

impl Watch {
    pub fn course(&self) -> Option<&Course> {
        self.course.as_ref()
    }

    pub(super) fn render_course(&self, theme: &Theme, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let course = self.course.as_ref()?;
        let pressed = theme.chip_hover;
        let page = course.has_page.then(|| Destination::Playlist(course.id.clone()));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(course.title.clone()),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(theme.text_secondary)
                    .child(course.place.clone()),
            );
        Some(
            div()
                .id("playlist")
                .role(Role::Button)
                .aria_label(course.title.clone())
                .mx(px(SIDE))
                .mb(px(SIDE))
                .h(px(ROW))
                .px(px(SIDE))
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(12.0))
                .bg(theme.chip)
                .child(Icon::Playlist.view(24.0, theme.text))
                .child(words)
                .when_some(page, |row, page| {
                    row.active(move |row| row.bg(pressed))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(WatchEvent::Go(page.clone()))))
                        .child(Icon::Forward.view(20.0, theme.text_secondary))
                }),
        )
    }
}
