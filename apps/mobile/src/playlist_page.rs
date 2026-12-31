use std::rc::Rc;

use ferristube_backend::Backend;
use ferristube_innertube::{HiddenVideos, NoPlaylist, Playlist, PlaylistVideo, Step};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, EventEmitter, FontWeight, ImageSource, ListAlignment, ListScrollEvent, ListState,
    ObjectFit, Rgba, Role, ScrollHandle, SharedString, Stateful, Task, Window, div, img, linear_color_stop,
    linear_gradient, list, px, relative, rgb,
};

use crate::chips::chips;
use crate::destination::{Destination, PageEvent, emits};
use crate::press::Touchable;
use crate::shared_page::offer_page;
use crate::slide_up::{SlideUp, is_up};
use crate::small_row::{small_row, waiting_small_row};
use crate::soon::{message, wide_button};
use crate::tabs::bar_height;
use crate::top_bar::{TOP_BAR, icon_button};
use crate::video::{InPlaylist, Video};
use crate::video_row::{ASPECT, avatar};

const OVERDRAW: f32 = 800.0;
// This many lines before the end, more is asked for.
const EARLY: usize = 8;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;
// All guessed.
const SIDE: f32 = 16.0;
const PICTURE_SHARE: f32 = 0.72;
const RADIUS: f32 = 12.0;
const BUTTON: f32 = 40.0;
const OWNER: f32 = 24.0;

pub struct PlaylistPage {
    backend: Backend,
    id: String,
    header: Option<Header>,
    filters: Vec<(SharedString, Option<String>)>,
    chosen: usize,
    filter_scroll: ScrollHandle,
    hidden: Option<HiddenVideos>,
    // With the unavailable videos.
    params: Option<String>,
    videos: Vec<Rc<Video>>,
    // Its first line is the header, and its last one what comes after the videos.
    list: ListState,
    next: Option<String>,
    trouble: Option<Trouble>,
    load: Option<Task<()>>,
    description: SlideUp,
    description_scroll: ScrollHandle,
}

struct Header {
    title: SharedString,
    owner: Option<SharedString>,
    owner_id: Option<SharedString>,
    owner_avatar: Option<ImageSource>,
    details: Option<SharedString>,
    description: Option<SharedString>,
    picture: Option<ImageSource>,
    color: Option<Rgba>,
    shuffle: Option<Step>,
}

enum Trouble {
    // YouTube's reason, which another try won't change.
    Refused(SharedString),
    Failed,
}

impl EventEmitter<PageEvent> for PlaylistPage {}

impl PlaylistPage {
    pub fn new(id: String, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(2, ListAlignment::Top, px(OVERDRAW));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, |this, cx| {
                    if this.next.is_some() && this.trouble.is_none() && this.load.is_none() {
                        this.load(cx);
                    }
                });
            }
        });
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            id,
            header: None,
            filters: Vec::new(),
            chosen: 0,
            filter_scroll: ScrollHandle::new(),
            hidden: None,
            params: None,
            videos: Vec::new(),
            list,
            next: None,
            trouble: None,
            load: None,
            description: SlideUp::new(),
            description_scroll: ScrollHandle::new(),
        };
        this.load(cx);
        this
    }

    // From the start, or from where it goes on.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.trouble = None;
        let (youtube, id) = (self.backend.youtube.clone(), self.id.clone());
        let (next, params) = (self.next.clone(), self.params.clone());
        let is_more = next.is_some();
        let found = self.backend.run(async move {
            match next {
                Some(token) => youtube.more_playlist(&id, &token).await,
                None => youtube.playlist(&id, params.as_deref()).await,
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match found {
                    Ok(found) if is_more => this.add(found.videos, found.next),
                    Ok(found) => this.set(found),
                    Err(error) => {
                        log::warn!("a playlist didn't load: {error:#}");
                        this.trouble = Some(match error.downcast_ref::<NoPlaylist>() {
                            Some(reason) => Trouble::Refused(reason.to_string().into()),
                            None => Trouble::Failed,
                        });
                    }
                }
                this.list.remeasure_items(this.videos.len() + 1..this.videos.len() + 2);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set(&mut self, playlist: Playlist) {
        self.clear();
        self.chosen = playlist.filters.iter().position(|filter| filter.is_selected).unwrap_or(0);
        self.filters = playlist.filters.into_iter().map(|filter| (filter.name.into(), filter.token)).collect();
        self.hidden = playlist.hidden.filter(|_| self.params.is_none());
        self.header = Some(Header {
            title: playlist.title.into(),
            owner: playlist.owner.map(Into::into),
            owner_id: playlist.owner_id.map(Into::into),
            owner_avatar: playlist.owner_avatar.map(Into::into),
            details: playlist.details.map(|details| details.replace(" • ", " · ").into()),
            description: playlist.description.map(Into::into),
            picture: playlist.thumbnail.map(Into::into),
            color: playlist.color.map(rgb),
            shuffle: playlist.shuffle,
        });
        self.add(playlist.videos, playlist.next);
        self.list.remeasure_items(0..1);
    }

    fn clear(&mut self) {
        self.list.splice(1..self.videos.len() + 1, 0);
        self.videos.clear();
        self.next = None;
    }

    fn add(&mut self, videos: Vec<PlaylistVideo>, next: Option<String>) {
        let old = self.videos.len();
        let playlist = Rc::new(InPlaylist::new(self.id.clone()));
        self.videos.extend(videos.into_iter().map(|row| {
            let playlist = Some(playlist.clone());
            Rc::new(Video { playlist, ..row.video.into() })
        }));
        let added = self.videos.len() - old;
        self.list.splice(old + 1..old + 1, added);
        // A page without videos that still points to another one would load forever.
        self.next = next.filter(|_| added > 0);
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((_, token)) = self.filters.get(index).filter(|_| index != self.chosen) else { return };
        let token = token.clone();
        self.chosen = index;
        self.clear();
        // Without a token, it's the list as it came.
        self.next = token;
        self.load(cx);
    }

    fn show_hidden(&mut self, cx: &mut Context<Self>) {
        if let Some(hidden) = self.hidden.take() {
            self.params = Some(hidden.params);
            self.clear();
            self.load(cx);
        }
    }

    fn play_all(&self, cx: &mut Context<Self>) {
        if let Some(video) = self.videos.first() {
            cx.emit(PageEvent::Open(video.clone()));
        }
    }

    fn shuffle(&self, cx: &mut Context<Self>) {
        let Some(step) = self.header.as_ref().and_then(|header| header.shuffle.clone()) else { return };
        let playlist = InPlaylist { id: self.id.clone(), is_shuffled: true, params: step.params };
        let known = self.videos.iter().find(|video| *video.id == *step.video_id);
        let video = known.map_or_else(|| Video::with_id(step.video_id), |video| Video::clone(video));
        cx.emit(PageEvent::Open(Rc::new(Video { playlist: Some(Rc::new(playlist)), ..video })));
    }

    // One step within the page. Returns whether there was one.
    pub fn has_step(&self) -> bool {
        self.description.is_open()
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        let is_open = self.description.is_open();
        if is_open {
            self.description.close(cx);
            cx.notify();
        }
        is_open
    }

    // For the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        if self.description.is_open() {
            self.description.lean(share);
            cx.notify();
        }
    }

    fn render_header(&self, width: f32, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let Some(header) = &self.header else { return waiting_header(width, theme).into_any_element() };
        let picture = width * PICTURE_SHARE;
        let secondary = theme.text_secondary;
        let owner = header.owner.clone().map(|name| {
            let row = div()
                .id("owner")
                .min_h(px(36.0))
                .flex()
                .items_center()
                .gap_2()
                .font_weight(FontWeight::MEDIUM)
                .children(header.owner_avatar.clone().map(|picture| avatar(Some(picture), OWNER, theme)))
                .child(div().min_w_0().truncate().child(name.clone()));
            match &header.owner_id {
                Some(id) => row
                    .role(Role::Button)
                    .aria_label(name)
                    .ripples(theme)
                    .on_click(emits(PageEvent::Go(Destination::channel(id.to_string())), cx)),
                None => row,
            }
        });
        let description = header.description.clone().map(|text| {
            div()
                .id("description")
                .role(Role::Button)
                .aria_label("Description")
                .line_clamp(2)
                .text_ellipsis()
                .text_color(secondary)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.description.open(cx);
                    cx.notify();
                }))
                .child(text)
        });
        let play = big_button("play-all", Icon::Play, "Play all", theme.inverse, theme.inverse_text)
            .on_click(cx.listener(|this, _, _, cx| this.play_all(cx)));
        let shuffle = header.shuffle.as_ref().map(|_| {
            big_button("shuffle", Icon::Shuffle, "Shuffle", theme.chip, theme.text)
                .on_click(cx.listener(|this, _, _, cx| this.shuffle(cx)))
        });
        // On a light page, YouTube's colour for the picture would hide the dark text.
        let color = header.color.filter(|_| theme.background.r < 0.5);
        let filters = (self.filters.len() > 1).then(|| {
            let this = cx.weak_entity();
            let names = self.filters.iter().map(|(name, _)| name.clone());
            chips(names, self.chosen, &self.filter_scroll, theme, move |index, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(index, cx));
            })
        });
        let hidden = self.hidden.as_ref().map(|hidden| {
            div()
                .id("show-hidden")
                .role(Role::Button)
                .aria_label("Show unavailable videos")
                .px(px(SIDE))
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .ripples(theme)
                .on_click(cx.listener(|this, _, _, cx| this.show_hidden(cx)))
                .child(Icon::Info.view(20.0, secondary))
                .child(div().flex_1().min_w_0().text_color(secondary).child(SharedString::from(&hidden.text)))
                .child(div().flex_none().text_color(theme.link).font_weight(FontWeight::MEDIUM).child("Show"))
        });
        div()
            .w_full()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .px(px(SIDE))
                    .pt(px(SIDE))
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(color, |header, color| {
                        header.bg(linear_gradient(
                            180.0,
                            linear_color_stop(color, 0.0),
                            linear_color_stop(theme.background, 1.0),
                        ))
                    })
                    .child(div().flex().justify_center().pb_2().child(cover(header.picture.clone(), picture, theme)))
                    .child(
                        div()
                            .text_size(px(22.0))
                            .line_height(px(28.0))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(header.title.clone()),
                    )
                    .children(owner)
                    .children(header.details.clone().map(|details| div().text_color(secondary).child(details)))
                    .children(description)
                    .child(div().pt_2().flex().gap_2().child(play).children(shuffle)),
            )
            .children(filters)
            .children(hidden)
            .into_any_element()
    }

    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let end = div().w_full().pb(px(LAST_SPACE));
        if self.trouble.is_some() {
            let again =
                wide_button("try-again", "Try again", theme).on_click(cx.listener(|this, _, _, cx| this.load(cx)));
            let text = "Couldn't load";
            let text = div().w_full().text_center().text_size(px(14.0)).line_height(px(20.0)).child(text);
            return end.p_6().flex().flex_col().items_center().gap_4().child(text).child(again).into_any_element();
        }
        if self.videos.is_empty() && self.load.is_none() {
            let text = div().w_full().py(px(48.0)).text_center().text_size(px(16.0)).child("No videos");
            return end.child(text).into_any_element();
        }
        let count = match (self.videos.is_empty(), self.load.is_some() || self.next.is_some()) {
            (true, _) => 6,
            (false, true) => 1,
            (false, false) => 0,
        };
        end.children((0..count).map(|_| waiting_small_row(theme))).into_any_element()
    }

    fn render_bar(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_scrolled = self.list.logical_scroll_top().item_ix > 0;
        let title = self.header.as_ref().filter(|_| is_scrolled).map(|header| header.title.clone());
        let back = icon_button("back", Icon::Back, "Back", 24.0, theme).on_click(emits(PageEvent::Leave, cx));
        let more = icon_button("page-menu", Icon::More, "More", 24.0, theme).on_click(cx.listener(|this, _, _, cx| {
            let title = this.header.as_ref().map(|header| header.title.clone()).unwrap_or_default();
            offer_page(title, format!("https://www.youtube.com/playlist?list={}", this.id), cx);
        }));
        let words = div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::MEDIUM);
        div()
            .flex_none()
            .w_full()
            .h(px(TOP_BAR))
            .flex()
            .items_center()
            .child(back)
            .child(words.children(title))
            .child(more)
    }

    fn render_description(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.description.is_there() {
            return None;
        }
        let text = self.header.as_ref().and_then(|header| header.description.clone())?;
        let body = div()
            .id("description-text")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.description_scroll)
            .child(
                div()
                    .px(px(SIDE))
                    .pb(px(SIDE) + bar_height(window))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(text),
            );
        let title = "Description".into();
        let is_at_top = is_up(&self.description_scroll);
        self.description.view(
            title,
            body.into_any_element(),
            is_at_top,
            |page: &mut Self| &mut page.description,
            window,
            cx,
        )
    }
}

fn big_button(id: &'static str, icon: Icon, label: &'static str, background: Rgba, text: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_1()
        .h(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_full()
        .bg(background)
        .text_color(text)
        .font_weight(FontWeight::MEDIUM)
        .lights_up_in(text)
        .child(icon.view(22.0, text))
        .child(label)
}

fn cover(picture: Option<ImageSource>, width: f32, theme: &Theme) -> Div {
    div().w(px(width)).h(px(width / ASPECT)).rounded(px(RADIUS)).overflow_hidden().bg(theme.chip).children(
        picture.map(|picture| {
            img(picture).size_full().aspect_ratio(ASPECT).rounded(px(RADIUS)).object_fit(ObjectFit::Cover)
        }),
    )
}

fn waiting_header(width: f32, theme: &Theme) -> Div {
    let bar = |share: f32| div().h(px(18.0)).w(relative(share)).rounded(px(4.0)).bg(theme.chip);
    div()
        .w_full()
        .p(px(SIDE))
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().justify_center().child(cover(None, width * PICTURE_SHARE, theme)))
        .child(bar(0.8))
        .child(bar(0.5))
}

impl Render for PlaylistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = window.insets().safe_area;
        let width = f32::from(window.viewport_size().width - safe.left - safe.right);
        let theme = cx.global::<Theme>().clone();
        let body = if let Some(Trouble::Refused(reason)) = &self.trouble {
            message(Some(Icon::Playlist), reason.clone(), None, &theme).pb(bar_height(window)).into_any_element()
        } else {
            let lines = cx.processor(move |this, index: usize, _, cx| {
                let theme = cx.global::<Theme>();
                let Some(place) = index.checked_sub(1) else { return this.render_header(width, theme, cx) };
                let Some(video) = this.videos.get(place) else { return this.render_end(theme, cx) };
                let offer = Some(emits(PageEvent::Offer(video.clone()), cx));
                small_row(place, video, theme, emits(PageEvent::Open(video.clone()), cx), offer, cx).into_any_element()
            });
            list(self.list.clone(), lines).size_full().pb(bar_height(window)).into_any_element()
        };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(self.render_bar(&theme, cx))
            .child(
                div().relative().flex_1().min_h_0().w_full().child(body).children(self.render_description(window, cx)),
            )
    }
}
