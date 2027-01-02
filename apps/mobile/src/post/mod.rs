mod page;
mod pictures;
mod poll;
mod viewer;

use std::rc::Rc;

use ferristube_backend::{Backend, Translation, Word, word, word_or};
use ferristube_innertube::{
    Attachment, EditFailure, LikeStatus, Post, PostActions, PostLink, ReportForm, RichText, Target,
};
use ferristube_links_sys::{CAN_SHARE, share};
use ferristube_text as text;
use ferristube_ui::Ballot;
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Div, EventEmitter, FontWeight, ImageSource, Role,
    SharedString, Stateful, Window, div, px,
};

pub use self::page::PostPage;
use self::pictures::Pictures;
pub use self::viewer::Viewer;
use crate::account::Deed;
use crate::destination::{Destination, PageEvent};
use crate::letters::{Grows, TEXT, beside};
use crate::press::Touchable;
use crate::rating::trouble;
use crate::report::report;
use crate::sheet::{Entry, Menu};
use crate::small_row::small_row;
use crate::video::Video;
use crate::video_row::avatar;
use crate::wide::post_width;

// All guessed.
const SIDE: f32 = 12.0;
const AVATAR: f32 = 36.0;
const LINE: f32 = 20.0;
// Longer texts are cut in a list.
const CLOSED: f32 = 4.0 * LINE;
const RADIUS: f32 = 12.0;
const BUTTON: f32 = 40.0;

// Something that a channel wrote, with what the person can do with it.
pub struct PostCard {
    backend: Backend,
    link: PostLink,
    body: Body,
    // What it passes on.
    shared: Option<Body>,
    ballot: Option<Ballot>,
    translation: Option<Translation>,
    rating: LikeStatus,
    actions: PostActions,
    likes: Option<SharedString>,
    comments: Option<SharedString>,
    report: Option<ReportForm>,
    // On a page of its own, all of it shows.
    is_whole: bool,
    // A change is on its way, and the next one waits for it.
    is_busy: bool,
}

// Who wrote what.
struct Body {
    // The author and the age.
    line: SharedString,
    channel: Option<SharedString>,
    avatar: Option<ImageSource>,
    audience: Option<SharedString>,
    text: RichText,
    pictures: Option<Pictures>,
    attached: Option<Attached>,
}

enum Attached {
    Video(Rc<Video>),
    // With its ID.
    Playlist(Rc<Video>, SharedString),
}

// What takes a change back that YouTube refused.
enum Undo {
    Rating(LikeStatus),
    Vote(Option<usize>),
}

impl EventEmitter<PageEvent> for PostCard {}

impl Body {
    // The poll is for the one around it.
    fn new(post: Post) -> (Self, Option<Ballot>) {
        let line = [Some(post.author.as_str()), post.published.as_deref()];
        let mut this = Self {
            line: line.into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
            channel: post.channel_id.map(Into::into),
            avatar: post.avatar.map(Into::into),
            audience: post.audience.map(Into::into),
            text: post.text,
            pictures: None,
            attached: None,
        };
        let mut ballot = None;
        match post.attachment {
            Some(Attachment::Pictures(pictures)) => this.pictures = Some(Pictures::new(pictures)),
            Some(Attachment::Video(video)) => this.attached = Some(Attached::Video(Rc::new((*video).into()))),
            Some(Attachment::Playlist(playlist)) => {
                let id = SharedString::from(&playlist.id);
                this.attached = Some(Attached::Playlist(Rc::new((*playlist).into()), id));
            }
            Some(Attachment::Poll(poll)) => ballot = Some(poll.into()),
            None => {}
        }
        (this, ballot)
    }
}

impl PostCard {
    pub fn new(mut post: Post, is_whole: bool, cx: &Context<Self>) -> Self {
        let shared = post.shared.take().map(|shared| Body::new(*shared));
        let (shared, shared_ballot) = shared.map_or((None, None), |(shared, ballot)| (Some(shared), ballot));
        let (link, rating, actions) = (post.link.clone(), post.rating, post.actions.clone());
        let translation = post.translate.take().map(Into::into);
        let [likes, comments] = [post.likes.take(), post.comments.take()].map(|count| count.map(Into::into));
        let report = post.report.take();
        let (body, ballot) = Body::new(post);
        Self {
            backend: cx.global::<Backend>().clone(),
            link,
            body,
            shared,
            ballot: ballot.or(shared_ballot),
            translation,
            rating,
            actions,
            likes,
            comments,
            report,
            is_whole,
            is_busy: false,
        }
    }

    fn open(&self, cx: &mut Context<Self>) {
        if !self.is_whole {
            cx.emit(PageEvent::Go(Destination::Post(self.link.clone())));
        }
    }

    fn rate(&mut self, wanted: LikeStatus, cx: &mut Context<Self>) {
        let before = self.rating;
        let action = match (wanted, before == wanted) {
            (LikeStatus::Liked, false) => &self.actions.like,
            (LikeStatus::Liked, true) => &self.actions.unlike,
            (_, false) => &self.actions.dislike,
            (_, true) => &self.actions.undislike,
        };
        let deed = if wanted == LikeStatus::Liked { Deed::LikePost } else { Deed::DislikePost };
        let action = action.clone();
        self.act(action, deed, Undo::Rating(before), cx, |this| {
            this.rating = if before == wanted { LikeStatus::None } else { wanted };
        });
    }

    fn vote(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(ballot) = self.ballot.as_ref().filter(|ballot| !ballot.is_settled()) else { return };
        let before = ballot.chosen.get();
        let (action, chosen) = ballot.vote(index).map_or((None, None), |(action, chosen)| (Some(action), chosen));
        self.act(action, Deed::Vote, Undo::Vote(before), cx, move |this| {
            if let Some(ballot) = &this.ballot {
                ballot.chosen.set(chosen);
            }
        });
    }

    // Shows at once what `change` does, and takes it back if YouTube refuses.
    fn act(
        &mut self,
        action: Option<String>,
        deed: Deed,
        undo: Undo,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self),
    ) {
        let Some(who) = self.backend.youtube.account().identity() else { return cx.emit(PageEvent::Needs(deed)) };
        if self.is_busy {
            return;
        }
        let Some(action) = action else { return cx.emit(PageEvent::Say(text::posts::NO_RATING.get().into())) };
        change(self);
        self.is_busy = true;
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move { Ok(youtube.act_on_comment(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let trouble = trouble(answer, text::phone::NOT_SAVED.get());
            let _ = this.update(cx, |this, cx| {
                this.is_busy = false;
                if let Some(trouble) = trouble {
                    match (undo, &this.ballot) {
                        (Undo::Rating(before), _) => this.rating = before,
                        (Undo::Vote(before), Some(ballot)) => ballot.chosen.set(before),
                        (Undo::Vote(_), None) => {}
                    }
                    cx.emit(PageEvent::Say(trouble));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn translate(&mut self, cx: &mut Context<Self>) {
        let offer = self.translation.as_mut().and_then(Translation::toggle);
        cx.notify();
        let Some(offer) = offer else { return };
        let youtube = self.backend.youtube.clone();
        let text = self.backend.run(async move { youtube.translate(&offer).await });
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                if !this.translation.as_mut().is_some_and(|translation| translation.receive(text)) {
                    cx.emit(PageEvent::Say(text::posts::NOT_TRANSLATED.get().into()));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn share(&mut self, cx: &mut Context<Self>) {
        let address = self.link.url();
        if !CAN_SHARE {
            cx.write_to_clipboard(ClipboardItem::new_string(address));
            return cx.emit(PageEvent::Say(text::common::LINK_COPIED.get().into()));
        }
        if let Err(error) = share(None, &address) {
            log::warn!("sharing: {error:#}");
            cx.emit(PageEvent::Say(text::phone::SHARE_FAILED.get().into()));
        }
    }

    fn offer(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.report.clone() else { return };
        let act = move |_: &mut Window, cx: &mut App| report(form.clone(), cx);
        let entries = vec![Entry::new(Icon::ReportHistory, word(Word::Report, cx), Rc::new(act))];
        cx.emit(PageEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    fn opens_links(cx: &Context<Self>) -> OnOpen {
        let this = cx.weak_entity();
        Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Go(Destination::of(target))));
        })
    }

    fn render_text(&self, id: &'static str, text: &RichText, theme: &Theme, cx: &Context<Self>) -> Option<AnyElement> {
        if text.text.is_empty() {
            return None;
        }
        let words = rich_text(id.into(), text, Self::opens_links(cx));
        let more =
            div().text_color(theme.text_secondary).font_weight(FontWeight::MEDIUM).child(word(Word::ReadMore, cx));
        let end = div().bg(theme.background).pl_1().flex().child("… ").child(more);
        let words = if self.is_whole { words } else { words.shortened_with(px(beside(TEXT, CLOSED)), end) };
        Some(div().px(px(SIDE)).text_size(px(14.0)).line_height(px(LINE)).child(words).into_any_element())
    }

    fn render_head(&self, id: &'static str, body: &Body, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let words = div()
            .flex_1()
            .min_w_0()
            .text_size(px(12.0))
            .line_height(px(16.0))
            .text_color(theme.text_secondary)
            .children(body.audience.clone().map(|audience| div().text_color(theme.text).child(audience)))
            .child(div().truncate().child(body.line.clone()));
        div()
            .id(id)
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap(px(SIDE))
            .child(avatar(body.avatar.clone(), AVATAR, theme))
            .child(words)
            .when_some(body.channel.clone(), |head, channel| {
                head.role(Role::Button).aria_label(body.line.clone()).on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Go(Destination::channel(channel.to_string())));
                }))
            })
    }

    fn render_attached(&self, body: &Body, width: f32, theme: &Theme, cx: &Context<Self>) -> Option<AnyElement> {
        if let Some(pictures) = &body.pictures {
            return Some(pictures.view(width, theme, cx).into_any_element());
        }
        let (video, event) = match body.attached.as_ref()? {
            Attached::Video(video) => (video, PageEvent::Open(video.clone())),
            Attached::Playlist(video, id) => (video, PageEvent::Go(Destination::Playlist(id.to_string()))),
        };
        let this = cx.weak_entity();
        let open = move |_: &Rc<Video>, _: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let _ = this.update(cx, |_, cx| cx.emit(event.clone()));
        };
        Some(small_row(0, video, theme, open, None::<fn(&Rc<Video>, &mut Window, &mut App)>, cx).into_any_element())
    }

    fn render_buttons(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (is_liked, is_disliked) = (self.rating == LikeStatus::Liked, self.rating == LikeStatus::Disliked);
        let button = |id: &'static str, icon: Icon, label: SharedString, count: Option<SharedString>| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .tall(BUTTON)
                .min_w(px(BUTTON))
                .px(px(10.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded_full()
                .lights_up(theme)
                .child(icon.view(20.0, theme.text))
                .children(count)
        };
        div()
            .px(px(SIDE - 10.0))
            .flex()
            .items_center()
            .text_size(px(12.0))
            .text_color(theme.text_secondary)
            .child(
                button(
                    "like-post",
                    if is_liked { Icon::Liked } else { Icon::Like },
                    word(Word::LikeComment, cx),
                    self.likes.clone(),
                )
                .aria_selected(is_liked)
                .on_click(deed(cx, |this, cx| this.rate(LikeStatus::Liked, cx))),
            )
            .child(
                button(
                    "dislike-post",
                    if is_disliked { Icon::Disliked } else { Icon::Dislike },
                    word(Word::DislikeComment, cx),
                    None,
                )
                .aria_selected(is_disliked)
                .on_click(deed(cx, |this, cx| this.rate(LikeStatus::Disliked, cx))),
            )
            .child(button("share-post", Icon::Share, word(Word::Share, cx), None).on_click(deed(cx, Self::share)))
            .when(!self.is_whole, |row| {
                row.child(
                    button("post-comments", Icon::Comment, word(Word::Comments, cx), self.comments.clone())
                        .on_click(deed(cx, |this, cx| this.open(cx))),
                )
            })
            .when(self.report.is_some(), |row| {
                let more =
                    button("post-menu", Icon::More, word_or(Word::MoreActions, text::common::MORE.get(), cx), None)
                        .on_click(deed(cx, Self::offer));
                row.child(div().flex_1()).child(more)
            })
    }
}

// The post around it stays as it is.
fn deed(
    cx: &Context<PostCard>,
    act: impl Fn(&mut PostCard, &mut Context<PostCard>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _, _, cx| {
        cx.stop_propagation();
        act(this, cx);
    })
}

impl Render for PostCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = post_width(window);
        let theme = cx.global::<Theme>().clone();
        let text = self.translation.as_ref().and_then(Translation::shown).unwrap_or(&self.body.text);
        let translate = self.translation.as_ref().map(|translation| {
            div()
                .id("translate-post")
                .role(Role::Button)
                .px(px(SIDE))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.link)
                .child(translation.label(cx))
                .on_click(deed(cx, Self::translate))
        });
        let shared = self.shared.as_ref().map(|shared| {
            div()
                .mx(px(SIDE))
                .py_3()
                .flex()
                .flex_col()
                .gap_3()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.outline)
                .overflow_hidden()
                .child(self.render_head("shared-author", shared, &theme, cx))
                .children(self.render_text("shared-text", &shared.text, &theme, cx))
                .children(self.render_attached(shared, width - 2.0 * SIDE - 2.0, &theme, cx))
        });
        div()
            .id("post")
            .w_full()
            .pt_4()
            .pb_2()
            .flex()
            .flex_col()
            .gap_3()
            .border_b_1()
            .border_color(theme.outline)
            .when(!self.is_whole, |post| {
                post.role(Role::Button)
                    .aria_label(self.body.line.clone())
                    .on_click(cx.listener(|this, _, _, cx| this.open(cx)))
            })
            .child(self.render_head("post-author", &self.body, &theme, cx))
            .children(self.render_text("post-text", text, &theme, cx))
            .children(translate)
            .children(self.render_attached(&self.body, width, &theme, cx))
            .children(shared)
            .children(self.ballot.as_ref().map(|ballot| self.render_poll(ballot, &theme, cx)))
            .child(self.render_buttons(&theme, cx))
    }
}
