use std::rc::Rc;

use ferristube_account::Identity;
use ferristube_backend::Clicks;
use ferristube_innertube::{PlaylistPanel, Step};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    Context, Div, FontWeight, Role, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, div, point, px,
};

use super::playing::ROW;
use super::{PanelKind, Watch};
use crate::letters::Grows;
use crate::press::Touchable;
use crate::video::{InPlaylist, Video};

// Guessed.
const SIDE: f32 = 12.0;
const CARD: f32 = 60.0;
// A mix has no end. Past that, the ones that played first are dropped.
const MOST_OF_MIX: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    Playlist,
    Video,
}

// The playlist or mix that a video plays in, and its place there. It stays while its videos change.
pub struct Course {
    pub id: String,
    // Whoever it was loaded for. Nobody else may be able to see it.
    who: Option<Identity>,
    title: SharedString,
    pub owner: Option<SharedString>,
    pub owner_id: Option<SharedString>,
    // A mix has none, and no page of its own.
    pub total: Option<u32>,
    // The place of the first row in the whole playlist, from 0. YouTube only sends a part of a long one.
    first: usize,
    pub rows: Vec<Rc<Video>>,
    pub current: Option<usize>,
    // "2 / 49"
    pub place: SharedString,
    steps: Vec<Step>,
    pub repeat: Repeat,
    pub is_shuffled: bool,
    pub can_loop: bool,
    pub can_shuffle: bool,
    // Nothing if it can't be kept in the library.
    pub is_saved: Option<bool>,
    pub saves: Clicks<bool>,
    pub scroll: UniformListScrollHandle,
    pub previous: Option<Rc<Video>>,
    pub next: Option<Rc<Video>>,
    // Their rows, as the same video can be there more than once.
    previous_row: Option<usize>,
    next_row: Option<usize>,
}

impl Course {
    fn new(
        video_id: &str,
        playing: &InPlaylist,
        panel: PlaylistPanel,
        steps: Vec<Step>,
        who: Option<Identity>,
    ) -> Self {
        let mut course = Self {
            who,
            id: panel.id,
            title: panel.title.into(),
            owner: panel.owner.map(Into::into),
            owner_id: panel.owner_id.map(Into::into),
            total: panel.total,
            first: panel.first as usize,
            rows: panel.videos.into_iter().map(|video| Rc::new(video.into())).collect(),
            current: None,
            place: SharedString::default(),
            steps,
            repeat: Repeat::Off,
            is_shuffled: playing.is_shuffled,
            can_loop: panel.can_loop,
            can_shuffle: panel.can_shuffle,
            is_saved: panel.is_saved,
            saves: Clicks::new(panel.is_saved.unwrap_or(false)),
            scroll: UniformListScrollHandle::new(),
            previous: None,
            next: None,
            previous_row: None,
            next_row: None,
        };
        course.current = course.find(video_id);
        course.arrange();
        course
    }

    pub fn title(&self) -> SharedString {
        self.title.clone()
    }

    pub fn is_mix(&self) -> bool {
        self.total.is_none()
    }

    fn goes_on_with(&self, video: &Video, who: Option<&Identity>) -> bool {
        self.who.as_ref() == who && video.playlist.as_ref().is_some_and(|playlist| playlist.id == self.id)
    }

    // The nearest one, as the same video can be there more than once.
    fn find(&self, video_id: &str) -> Option<usize> {
        let from = self.current.unwrap_or(0);
        let places = self.rows.iter().enumerate().filter(|(_, row)| *row.id == *video_id).map(|(place, _)| place);
        places.min_by_key(|place| (place.abs_diff(from), *place < from))
    }

    // Of one that the buttons for the next and the last video lead to.
    fn row_of(&self, video: &Rc<Video>) -> Option<usize> {
        let ways = [(&self.next, self.next_row), (&self.previous, self.previous_row)];
        ways.into_iter().find(|(way, _)| way.as_ref().is_some_and(|way| Rc::ptr_eq(way, video)))?.1
    }

    // The first one with this video after the row that plays, or from the start again.
    fn row_after(&self, video_id: &str) -> Option<usize> {
        let first = self.current.map_or(0, |current| current + 1);
        let is_it = |row: &Rc<Video>| *row.id == *video_id;
        let after = self.rows.iter().skip(first).position(is_it).map(|place| first + place);
        after.or_else(|| self.rows.iter().position(is_it))
    }

    // Its page still has to load, so YouTube hasn't said yet what comes after it.
    fn go_to(&mut self, video: &Rc<Video>) {
        let was_seen = self.is_current_in_view();
        self.is_shuffled |= video.playlist.as_ref().is_some_and(|playlist| playlist.is_shuffled);
        self.current = self.row_of(video).or_else(|| self.find(&video.id));
        self.steps.clear();
        self.arrange();
        if was_seen {
            self.reveal();
        }
    }

    // For one of several rows with the same video, which goes on playing.
    pub fn move_to(&mut self, row: usize) {
        self.current = Some(row);
        self.arrange();
    }

    fn renew(&mut self, video_id: &str, panel: PlaylistPanel, steps: Vec<Step>) {
        let was_seen = self.is_current_in_view();
        let rows = panel.videos.into_iter().map(|video| Rc::new(Video::from(video)));
        if panel.total.is_none() && self.is_mix() {
            for row in rows {
                if self.rows.iter().all(|known| known.id != row.id) {
                    self.rows.push(row);
                }
            }
            let extra = self.rows.len().saturating_sub(MOST_OF_MIX).min(self.current.unwrap_or(0));
            self.rows.drain(..extra);
            self.current = self.current.map(|current| current - extra);
            self.shift(0, extra);
        } else {
            let first = panel.first as usize;
            self.rows = rows.collect();
            self.current = self.current.map(|current| (self.first + current).saturating_sub(first));
            self.shift(self.first, first);
            (self.first, self.total) = (first, panel.total);
        }
        self.title = panel.title.into();
        (self.can_loop, self.can_shuffle) = (panel.can_loop, panel.can_shuffle);
        if !self.saves.is_waiting() {
            self.is_saved = panel.is_saved;
            self.saves.learn(panel.is_saved.unwrap_or(false));
        }
        self.steps = steps;
        self.current = self.find(video_id);
        self.arrange();
        if was_seen {
            self.reveal();
        }
    }

    // What somebody reads stays where it is on the screen, although other rows are above it now.
    fn shift(&self, old_first: usize, first: usize) {
        if old_first != first {
            #[expect(clippy::cast_precision_loss, reason = "no playlist is that long")]
            let by = (first as f32 - old_first as f32) * ROW;
            let list = &self.scroll.0.borrow().base_handle;
            let offset = list.offset();
            list.set_offset(point(offset.x, (offset.y + px(by)).min(px(0.0))));
        }
    }

    pub fn is_at_top(&self) -> bool {
        self.scroll.0.borrow().base_handle.offset().y >= px(0.0)
    }

    #[expect(clippy::cast_precision_loss, reason = "no playlist is that long")]
    fn is_current_in_view(&self) -> bool {
        let Some(current) = self.current else { return true };
        let list = &self.scroll.0.borrow().base_handle;
        let top = px(current as f32 * ROW) + list.offset().y;
        top > px(-ROW) && top < list.bounds().size.height
    }

    fn reveal(&self) {
        if let Some(current) = self.current {
            self.scroll.scroll_to_item(current, ScrollStrategy::Nearest);
        }
    }

    // With the one before it above.
    fn show_current(&self) {
        let current = self.current.unwrap_or(0);
        self.scroll.scroll_to_item_strict(current.saturating_sub(1), ScrollStrategy::Top);
    }

    // Everything that follows from the row that plays, and from the switches.
    pub fn arrange(&mut self) {
        self.place = match (self.current, self.total) {
            (Some(current), Some(total)) => format!("{} / {total}", self.first + current + 1).into(),
            (None, Some(total)) => text::playlist::videos(total).into(),
            (_, None) => text::playlist::MIX.get().into(),
        };
        let (next, row) = self.find_next().unzip();
        (self.next, self.next_row) = (next, row.flatten());
        let before = self.current.filter(|_| !self.is_shuffled).and_then(|current| {
            let after = (current + 1..self.rows.len()).rev().filter(|_| self.goes_around());
            (0..current).rev().chain(after).find(|row| self.can_play(*row))
        });
        self.previous_row = before;
        self.previous = before.and_then(|row| Some(self.part(self.rows.get(row)?, None)));
    }

    fn can_play(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|row| !row.is_unavailable)
    }

    // With its row, if that is known.
    fn find_next(&self) -> Option<(Rc<Video>, Option<usize>)> {
        let is_looped = self.repeat != Repeat::Off;
        // Of two rows with the same video, YouTube takes the first for the one that plays.
        let is_first = self.current.is_none_or(|current| {
            let id = self.rows.get(current).map(|row| &row.id);
            self.rows.iter().position(|row| Some(&row.id) == id) == Some(current)
        });
        let step = self.steps.iter().find(|step| step.is_looped == is_looped && step.is_shuffled == self.is_shuffled);
        if let Some(step) = step.filter(|_| is_first || self.is_shuffled) {
            // After the last one, it leads out of the playlist.
            step.playlist.as_ref()?;
            let row = self.row_after(&step.video_id);
            if self.is_shuffled || row.is_none_or(|row| self.can_play(row)) {
                let known = row.and_then(|row| self.rows.get(row)).cloned();
                let video = known.unwrap_or_else(|| Rc::new(Video::with_id(step.video_id.clone())));
                return Some((self.part(&video, step.params.clone()), row));
            }
        }
        let current = self.current.filter(|_| !self.is_shuffled)?;
        let before = (0..current).filter(|_| self.goes_around());
        let next = (current + 1..self.rows.len()).chain(before).find(|row| self.can_play(*row))?;
        Some((self.part(self.rows.get(next)?, None), Some(next)))
    }

    // Whether its first video follows the last one, and all of them are known.
    fn goes_around(&self) -> bool {
        self.repeat != Repeat::Off
            && self.first == 0
            && self.total.is_some_and(|total| total as usize == self.rows.len())
    }

    // The row as something to play, which keeps the order.
    pub fn at(&self, row: usize) -> Option<Rc<Video>> {
        let video = self.rows.get(row)?;
        let step = self.steps.iter().find(|step| {
            step.is_shuffled == self.is_shuffled && step.playlist.is_some() && *step.video_id == *video.id
        });
        Some(self.part(video, step.and_then(|step| step.params.clone())))
    }

    fn part(&self, video: &Video, params: Option<String>) -> Rc<Video> {
        let playlist = InPlaylist { id: self.id.clone(), is_shuffled: self.is_shuffled, params };
        Rc::new(Video { playlist: Some(Rc::new(playlist)), ..video.clone() })
    }

    // For the menu. Nobody else can open the first two.
    pub fn address(&self) -> Option<String> {
        let playing = self.current.and_then(|current| self.rows.get(current)).filter(|_| self.is_mix());
        match (&*self.id, playing) {
            ("WL" | "LL", _) => None,
            (id, Some(video)) => Some(format!("https://www.youtube.com/watch?v={}&list={id}", video.id)),
            (id, None) => Some(format!("https://www.youtube.com/playlist?list={id}")),
        }
    }
}

impl Watch {
    pub fn course(&self) -> Option<&Course> {
        self.course.as_ref()
    }

    pub fn repeats_video(&self) -> bool {
        self.course.as_ref().is_some_and(|course| course.repeat == Repeat::Video)
    }

    // The next video can be a part of the same playlist.
    pub(super) fn keep_course(&mut self, video: &Rc<Video>) {
        let who = self.backend.youtube.account().identity();
        self.course.take_if(|course| !course.goes_on_with(video, who.as_ref()));
        if let Some(course) = &mut self.course {
            course.go_to(video);
        }
    }

    pub(super) fn set_course(&mut self, panel: Option<PlaylistPanel>, steps: Vec<Step>, cx: &mut Context<Self>) {
        let playing = self.video.as_ref().and_then(|video| Some((video.id.clone(), video.playlist.clone()?)));
        let Some((id, playing)) = playing else {
            self.course = None;
            return;
        };
        let Some(panel) = panel.filter(|panel| !panel.videos.is_empty()) else {
            // What was saved with a video says nothing about its playlist.
            if !self.is_saved {
                self.course = None;
                if self.panel.kind == PanelKind::Playlist {
                    self.close_panel(cx);
                }
            }
            return;
        };
        match &mut self.course {
            Some(course) if course.id == panel.id => course.renew(&id, panel, steps),
            course => {
                let who = self.backend.youtube.account().identity();
                *course = Some(Course::new(&id, &playing, panel, steps, who));
            }
        }
    }

    pub(super) fn show_playing(&mut self, cx: &mut Context<Self>) {
        if let Some(course) = &self.course {
            course.show_current();
            self.show_panel(PanelKind::Playlist, cx);
        }
    }

    // Leads to the whole of it.
    pub(super) fn render_course(&self, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let course = self.course.as_ref()?;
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
                .tall(CARD)
                .px(px(SIDE))
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(12.0))
                .bg(theme.chip)
                .ripples(theme)
                .on_click(cx.listener(|this, _, _, cx| this.show_playing(cx)))
                .child(Icon::Playlist.view(24.0, theme.text))
                .child(words)
                .child(Icon::ExpandLess.view(24.0, theme.text_secondary)),
        )
    }
}
