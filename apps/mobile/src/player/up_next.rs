use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word, word_or};
use ferristube_text as text;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, Role, SharedString, Stateful, Task, div, px};

use super::Player;
use crate::letters::{Grows, are_large};
use crate::press::Touchable;
use crate::settings::Settings;
use crate::video::Video;
use crate::video_row::{ASPECT, thumbnail};

// What YouTube sends beside the videos that have no time of their own.
const DEFAULT_SECONDS: u32 = 5;
const PICTURE: f32 = 128.0;
const BUTTON: f32 = 36.0;

// The countdown after a video.
#[derive(Default)]
pub struct UpNext {
    video: Option<Rc<Video>>,
    seconds: u32,
    text: SharedString,
    _countdown: Option<Task<()>>,
}

impl Player {
    pub(super) fn is_counting_down(&self) -> bool {
        self.up_next.video.is_some()
    }

    pub(super) fn announce_next(&mut self, cx: &mut Context<Self>) {
        if !cx.global::<Settings>().autoplay || !self.is_visible {
            return;
        }
        let Some((video, seconds)) = self.next_video(cx) else { return };
        let countdown = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if !this.update(cx, Self::count_down).unwrap_or(false) {
                    break;
                }
            }
        });
        self.up_next = UpNext {
            video: Some(video),
            seconds: seconds.unwrap_or(DEFAULT_SECONDS).max(1),
            text: SharedString::default(),
            _countdown: Some(countdown),
        };
        self.tell_countdown(cx);
        cx.notify();
    }

    fn tell_countdown(&mut self, cx: &App) {
        let seconds = self.up_next.seconds;
        let theirs = word_or(Word::UpNext, "", cx);
        self.up_next.text = match theirs.is_empty() {
            true => text::player::up_next_in(&seconds.to_string()).into(),
            false => format!("{theirs} {seconds}").into(),
        };
    }

    fn count_down(&mut self, cx: &mut Context<Self>) -> bool {
        self.up_next.seconds = self.up_next.seconds.saturating_sub(1);
        self.tell_countdown(cx);
        cx.notify();
        if self.up_next.seconds == 0 {
            // It runs in the task that this would drop.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, Self::play_next);
            });
        }
        self.up_next.seconds > 0
    }

    // In the place where the video is, which can be the small player.
    pub(super) fn play_next(&mut self, cx: &mut Context<Self>) {
        let is_counted_down = self.up_next.video.is_some() && self.up_next.seconds == 0;
        self.coming.expect(!self.is_going_on && !is_counted_down);
        let next = self.up_next.video.take().or_else(|| Some(self.next_video(cx)?.0));
        let Some(next) = next else {
            self.coming.take_expected();
            return;
        };
        if let Some(last) = self.video.take() {
            self.remember(last);
        }
        self.show_video(next, 0.0, cx);
        cx.notify();
    }

    pub(super) fn has_next(&self, cx: &Context<Self>) -> bool {
        self.next_video(cx).is_some()
    }

    pub(super) fn render_up_next(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let video = self.up_next.video.as_ref()?;
        let (title, picture) = video.look(cx);
        let picture = thumbnail(video, picture, PICTURE, PICTURE / ASPECT, 8.0, &self.dark);
        let about = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(14.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(title),
            )
            .children(
                video
                    .channel
                    .clone()
                    // On the page, the video has no room for more with large letters.
                    .filter(|_| !are_large())
                    .map(|channel| div().truncate().text_size(px(12.0)).text_color(white(0.7)).child(channel)),
            );
        let cancel = button("cancel-up-next", word(Word::Cancel, cx), 0.15).on_click(cx.listener(|this, _, _, cx| {
            this.up_next = UpNext::default();
            this.show_controls(cx);
        }));
        let play = button("play-up-next", text::player::PLAY_NOW.get(), 0.3)
            .on_click(cx.listener(|this, _, _, cx| this.play_next(cx)));
        Some(
            div().absolute().inset_0().occlude().bg(black(0.85)).flex().items_center().justify_center().child(
                div()
                    .w_full()
                    .max_w(px(400.0))
                    .px_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_size(px(14.0)).text_color(white(0.7)).child(self.up_next.text.clone()))
                    .child(div().flex().gap_3().when(!are_large(), |next| next.child(picture)).child(about))
                    .child(div().flex().gap_2().child(cancel).child(play)),
            ),
        )
    }
}

fn button(id: &'static str, label: impl Into<SharedString>, strength: f32) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_1()
        .tall(BUTTON)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(white(strength))
        .lights_up_in(white(1.0))
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}
