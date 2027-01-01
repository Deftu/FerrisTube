use std::time::Duration;

use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::UpNext;
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, EventEmitter, FontWeight, ImageSource, MouseButton, ObjectFit, SharedString, Stateful,
    Subscription, Task, Window, div, img, px,
};

use crate::cards::hides_counts;
use crate::extensions::{Extensions, hides};
use crate::navigation::{PageEvent, Place};
use crate::streamer::{covers, without_handles};
use crate::theme::{black, white};

// What YouTube sends beside the videos that have no time of their own.
const DEFAULT_SECONDS: u32 = 5;
const WIDTH: f32 = 360.0;
const SMALL_WIDTH: f32 = 374.0;
const SMALL_THUMBNAIL: f32 = 183.0;
// The picture with everything around it doesn't fit in less.
const SMALL_BELOW: f32 = 420.0;
const ASPECT: f32 = 16.0 / 9.0;
// What a small player needs beside the countdown, above and below the picture, and for one line under the title.
const SMALL_SIDES: f32 = 24.0;
const SMALL_REST: f32 = 94.0;
const SMALL_TITLE: f32 = 36.0;
const SMALL_LINE: f32 = 25.0;

// The countdown over the player after a video.
pub struct UpNextView {
    video: Option<Shown>,
    seconds: u32,
    pub player_height: f32,
    // Of the player's corners.
    pub radius: f32,
    countdown: Option<Task<()>>,
    _brandings: Subscription,
}

struct Shown {
    video_id: String,
    title: SharedString,
    channel: Option<SharedString>,
    details: Option<SharedString>,
    length: Option<SharedString>,
    thumbnail: Option<ImageSource>,
}

impl EventEmitter<PageEvent> for UpNextView {}

impl UpNextView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            video: None,
            seconds: 0,
            player_height: 0.0,
            radius: 0.0,
            countdown: None,
            _brandings: Extensions::redraw_with_brandings(cx),
        }
    }

    pub fn is_open(&self) -> bool {
        self.video.is_some()
    }

    // Nobody pressed anything until its time was over.
    pub fn has_run_out(&self) -> bool {
        self.seconds == 0
    }

    pub fn start(&mut self, video: &UpNext, length: Option<SharedString>, cx: &mut Context<Self>) {
        let frame = cx.global::<Extensions>().tidy().frame.map(|frame| frame.address(&video.video_id));
        self.video = Some(Shown {
            video_id: video.video_id.clone(),
            title: video.title.clone().into(),
            channel: video.channel.clone().map(Into::into),
            details: video.details.clone().filter(|_| !hides_counts(cx)).map(Into::into),
            length,
            thumbnail: frame
                .or_else(|| video.thumbnail.clone())
                .filter(|_| !hides(Part::Thumbnails, cx))
                .map(Into::into),
        });
        self.seconds = video.seconds.unwrap_or(DEFAULT_SECONDS);
        self.countdown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let is_running = this.update(cx, |this, cx| {
                    this.seconds = this.seconds.saturating_sub(1);
                    if this.seconds == 0 {
                        this.play(cx);
                    }
                    cx.notify();
                    this.seconds > 0
                });
                if !is_running.unwrap_or(false) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.countdown = None;
        if self.video.take().is_some() {
            cx.notify();
        }
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if let Some(video) = self.video.take() {
            cx.emit(PageEvent::Go(Place::video(video.video_id)));
        }
        cx.notify();
    }

    fn render_thumbnail(picture: Option<ImageSource>, video: &Shown, width: f32, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("up-next-thumbnail")
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(width / ASPECT))
            .rounded(px(12.0))
            .border_1()
            .border_color(white(0.3))
            .hover(|style| style.border_color(white(0.8)))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.play(cx)))
            .children(picture.map(|source| img(source).size_full().rounded(px(11.0)).object_fit(ObjectFit::Cover)))
            .children(video.length.clone().map(|length| {
                div()
                    .absolute()
                    .right_1()
                    .bottom_1()
                    .px_1()
                    .rounded(px(4.0))
                    .bg(black(0.8))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(length)
            }))
    }
}

impl Render for UpNextView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(video) = &self.video else { return div() };
        let is_covered = covers(Cover::Related, cx);
        let branded = cx.global::<Extensions>().branding(&video.video_id, &video.title, cx);
        let new_title = branded.as_ref().and_then(|new| new.title.clone());
        let title = without_handles(new_title.as_ref().unwrap_or(&video.title), cx);
        let picture = branded
            .and_then(|new| new.picture(false, cx.global::<Extensions>().tidy()))
            .or_else(|| video.thumbnail.clone());
        let is_small = self.player_height < SMALL_BELOW;
        let (width, picture_width) = if is_small {
            let room = self.player_height * ASPECT - SMALL_SIDES;
            (SMALL_WIDTH.min(room), SMALL_THUMBNAIL.min((self.player_height - SMALL_REST) * ASPECT))
        } else {
            (WIDTH, WIDTH)
        };
        let button_width = width / 2.0 - 4.0;
        let line_count =
            if is_small { ((picture_width / ASPECT - SMALL_TITLE) / SMALL_LINE).max(0.0) as usize } else { 2 };
        let header = div()
            .flex()
            .text_size(px(15.0))
            .line_height(px(24.0))
            .text_color(white(0.7))
            .child(word_or(Word::UpNext, "Up next in", cx))
            .child(div().pl_1().text_color(white(1.0)).child(SharedString::from(self.seconds.to_string())));
        let facts = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                div()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(px(if is_small { 14.0 } else { 18.0 }))
                    .line_height(px(if is_small { 18.0 } else { 24.0 }))
                    .child(if is_covered { "The next video".into() } else { title }),
            )
            .children(
                [&video.channel, &video.details].into_iter().flatten().filter(|_| !is_covered).take(line_count).map(
                    |line| {
                        div()
                            .truncate()
                            .mt_1()
                            .text_size(px(14.0))
                            .line_height(px(21.0))
                            .text_color(white(0.67))
                            .child(line.clone())
                    },
                ),
            );
        let picture = (!is_covered).then(|| Self::render_thumbnail(picture, video, picture_width, cx));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(black(1.0))
            .rounded(px(self.radius))
            .text_color(white(1.0))
            // A click beside it would reach the player, which starts the video again.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(width))
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(
                        div()
                            .mt(px(10.0))
                            .flex()
                            .gap_2()
                            .when(!is_small, |body| body.flex_col().gap_3())
                            .children(picture)
                            .child(facts),
                    )
                    .child(
                        div()
                            .mt_3()
                            .flex()
                            .justify_between()
                            .child(
                                button("cancel-up-next", word(Word::Cancel, cx), 0.1)
                                    .w(px(button_width))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
                            )
                            .child(
                                button("play-up-next", "Play now", 0.3)
                                    .w(px(button_width))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.play(cx))),
                            ),
                    ),
            )
    }
}

fn button(id: &'static str, label: impl Into<SharedString>, strength: f32) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(36.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(white(strength))
        .hover(move |style| style.bg(white(strength + 0.1)))
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
}
