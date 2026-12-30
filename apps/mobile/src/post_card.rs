use std::cell::Cell;
use std::rc::Rc;

use ferristube_innertube::{Attachment, Poll, Post, RichText, Target};
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, ImageSource, ObjectFit, Role, ScrollHandle, SharedString, Window, div, img, px, relative,
};

use crate::small_row::small_row;
use crate::video::Video;
use crate::video_row::avatar;

// All guessed.
const SIDE: f32 = 12.0;
const AVATAR: f32 = 36.0;
const LINE: f32 = 20.0;
// Longer texts are cut.
const CLOSED: f32 = 4.0 * LINE;
const RADIUS: f32 = 12.0;
// A taller picture is cut.
const TALLEST: f32 = 1.25;
// So that the next of several pictures shows a little.
const ONE_OF_MANY: f32 = 0.86;
const CHOICE: f32 = 40.0;

pub enum PostPress {
    Text,
    Link(Target),
    Video(Rc<Video>),
    Playlist(SharedString),
}

// Something that a channel wrote, ready to be drawn. Its comments and its votes need a page that phones don't have yet.
pub struct PostCard {
    // The author and the age.
    line: SharedString,
    avatar: Option<ImageSource>,
    audience: Option<SharedString>,
    text: RichText,
    is_open: Cell<bool>,
    pictures: Vec<Picture>,
    scroll: ScrollHandle,
    video: Option<Rc<Video>>,
    // With the ID of the playlist.
    playlist: Option<(Rc<Video>, SharedString)>,
    poll: Option<PollView>,
    // The likes and the comments.
    counts: [Option<SharedString>; 2],
}

struct Picture {
    image: ImageSource,
    // Its height, for a width of 1.
    shape: f32,
}

struct PollView {
    choices: Vec<(SharedString, f32, Option<SharedString>)>,
    votes: Option<SharedString>,
}

impl From<Poll> for PollView {
    fn from(poll: Poll) -> Self {
        let choices = poll.choices.into_iter().map(|choice| {
            let share = if choice.is_chosen { choice.share_with_yours } else { choice.share };
            (choice.text.into(), share.ratio.clamp(0.0, 1.0), share.label.map(Into::into))
        });
        Self { choices: choices.collect(), votes: poll.votes.map(Into::into) }
    }
}

impl PostCard {
    pub fn new(post: Post) -> Self {
        // What it passes on says more than the few words around it.
        let shared = post.shared.map(|shared| *shared);
        let (text, attachment) = match shared {
            Some(shared) if post.text.text.is_empty() => (shared.text, shared.attachment),
            Some(shared) => (post.text, post.attachment.or(shared.attachment)),
            None => (post.text, post.attachment),
        };
        let line = [Some(post.author.as_str()), post.published.as_deref()];
        let mut this = Self {
            line: line.into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
            avatar: post.avatar.map(Into::into),
            audience: post.audience.map(Into::into),
            text,
            is_open: Cell::new(false),
            pictures: Vec::new(),
            scroll: ScrollHandle::new(),
            video: None,
            playlist: None,
            poll: None,
            counts: [post.likes, post.comments].map(|count| count.map(Into::into)),
        };
        match attachment {
            Some(Attachment::Pictures(pictures)) => {
                #[expect(clippy::cast_precision_loss, reason = "no picture is that large")]
                let shape = |width: u64, height: u64| if width == 0 { 1.0 } else { height as f32 / width as f32 };
                let pictures = pictures.into_iter();
                this.pictures = pictures
                    .map(|picture| Picture {
                        shape: shape(picture.width, picture.height).clamp(0.3, TALLEST),
                        image: picture.url.into(),
                    })
                    .collect();
            }
            Some(Attachment::Video(video)) => this.video = Some(Rc::new((*video).into())),
            Some(Attachment::Playlist(playlist)) => {
                let id = SharedString::from(&playlist.id);
                this.playlist = Some((Rc::new((*playlist).into()), id));
            }
            Some(Attachment::Poll(poll)) => this.poll = Some(poll.into()),
            None => {}
        }
        this
    }

    // Shows the whole text, or its start again.
    pub fn toggle(&self) {
        self.is_open.set(!self.is_open.get());
    }

    pub fn view(
        &self,
        index: usize,
        width: f32,
        theme: &Theme,
        on_press: impl Fn(PostPress, &mut Window, &mut App) + Clone + 'static,
    ) -> Div {
        let end = div()
            .bg(theme.background)
            .pl_1()
            .flex()
            .child("… ")
            .child(div().text_color(theme.text_secondary).font_weight(FontWeight::MEDIUM).child("Read more"));
        let on_link = on_press.clone();
        let on_link: OnOpen = Rc::new(move |target, window, cx| on_link(PostPress::Link(target.clone()), window, cx));
        let text = rich_text(("post-text", index).into(), &self.text, on_link);
        let text = if self.is_open.get() { text } else { text.shortened_with(px(CLOSED), end) };
        let head = div()
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap(px(SIDE))
            .child(avatar(self.avatar.clone(), AVATAR, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(theme.text_secondary)
                    .children(self.audience.clone().map(|audience| div().text_color(theme.text).child(audience)))
                    .child(div().truncate().child(self.line.clone())),
            );
        let video = self.video.as_ref().map(|video| {
            let on_press = on_press.clone();
            let open = move |video: &Rc<Video>, window: &mut Window, cx: &mut App| {
                on_press(PostPress::Video(video.clone()), window, cx);
            };
            small_row(index, video, theme, open, None::<fn(&Rc<Video>, &mut Window, &mut App)>)
        });
        let playlist = self.playlist.as_ref().map(|(video, id)| {
            let (on_press, id) = (on_press.clone(), id.clone());
            let open = move |_: &Rc<Video>, window: &mut Window, cx: &mut App| {
                on_press(PostPress::Playlist(id.clone()), window, cx);
            };
            small_row(index, video, theme, open, None::<fn(&Rc<Video>, &mut Window, &mut App)>)
        });
        let [likes, comments] = &self.counts;
        let count = |icon: Icon, count: &Option<SharedString>| {
            let count = count.clone()?;
            Some(div().flex().items_center().gap_2().child(icon.view(18.0, theme.text_secondary)).child(count))
        };
        div()
            .w_full()
            .py_4()
            .flex()
            .flex_col()
            .gap_3()
            .border_b_1()
            .border_color(theme.outline)
            .child(head)
            .when(!self.text.text.is_empty(), |post| {
                post.child(
                    div()
                        .id(("post", index))
                        .px(px(SIDE))
                        .text_size(px(14.0))
                        .line_height(px(LINE))
                        .on_click(move |_, window, cx| on_press(PostPress::Text, window, cx))
                        .child(text),
                )
            })
            .when(!self.pictures.is_empty(), |post| post.child(self.render_pictures(index, width, theme)))
            .children(video)
            .children(playlist)
            .children(self.poll.as_ref().map(|poll| poll.view(theme)))
            .child(
                div()
                    .px(px(SIDE))
                    .flex()
                    .gap_6()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .children(count(Icon::Like, likes))
                    .children(count(Icon::Comment, comments)),
            )
    }

    fn render_pictures(&self, index: usize, width: f32, theme: &Theme) -> impl IntoElement + use<> {
        let whole = width - 2.0 * SIDE;
        let each = if self.pictures.len() > 1 { whole * ONE_OF_MANY } else { whole };
        // All as tall as the first one, as they stand beside each other.
        let height = self.pictures.first().map_or(0.0, |picture| picture.shape * each);
        let pictures = self.pictures.iter().map(|picture| {
            div().flex_none().w(px(each)).h(px(height)).rounded(px(RADIUS)).overflow_hidden().bg(theme.chip).child(
                img(picture.image.clone())
                    .size_full()
                    .aspect_ratio(each / height.max(1.0))
                    .rounded(px(RADIUS))
                    .object_fit(ObjectFit::Cover),
            )
        });
        div()
            .id(("pictures", index))
            .role(Role::Group)
            .aria_label("Pictures")
            .w_full()
            .px(px(SIDE))
            .flex()
            .gap_2()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .children(pictures)
    }
}

impl PollView {
    fn view(&self, theme: &Theme) -> impl IntoElement + use<> {
        let choices = self.choices.iter().map(|(text, share, label)| {
            div()
                .relative()
                .min_h(px(CHOICE))
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(8.0))
                .border_1()
                .border_color(theme.outline)
                .overflow_hidden()
                .when(label.is_some(), |choice| {
                    choice.child(div().absolute().left_0().top_0().h_full().w(relative(*share)).bg(theme.chip))
                })
                .child(div().flex_1().min_w_0().child(text.clone()))
                .children(label.clone().map(|label| div().flex_none().font_weight(FontWeight::MEDIUM).child(label)))
        });
        div()
            .px(px(SIDE))
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(14.0))
            .line_height(px(LINE))
            .children(choices)
            .children(
                self.votes.clone().map(|votes| div().text_size(px(12.0)).text_color(theme.text_secondary).child(votes)),
            )
    }
}
