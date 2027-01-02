use std::cell::Cell;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_extension::Rating;
use ferristube_innertube::{EditFailure, LikeStatus, LiveFacts, RichText, SubscribeAction, Target, Watch};
use ferristube_tidy::Part;
use ferristube_ui::like_motion::{LikeMotion, is_dark};
use gpui::prelude::*;
use gpui::{
    Anchor, App, ClickEvent, Context, Div, Entity, FontWeight, Hsla, ImageSource, MouseButton, MouseDownEvent,
    ObjectFit, Pixels, Point, SharedString, Stateful, TextSpot, Window, anchored, canvas, deferred, div, fill, img,
    is_right_to_left, linear_color_stop, linear_gradient, px, transparent_black,
};

use super::WatchPage;
use super::info_panels::InfoPanels;
use super::on_website::SiteActions;
use super::saved::{Origin, SavedFacts};
use super::sections::Sections;
use super::shade::Shade;
use super::shop::ShopView;
use super::side_panel::{ChapterRow, time};
use crate::buttons::{BUTTON, BUTTON_ICON, outlined, pill, round, strong, tinted};
use crate::card_details::shorten_age;
use crate::card_state::Clicks;
use crate::cards::{avatar, hides_counts};
use crate::collaborators::{Collaborators, SubscriptionChanged, opens_collaborators};
use crate::context_menu::ContextMenu;
use crate::downloads::{DownloadList, ListOrder, VideoOrder};
use crate::exact_dates::shown_day;
use crate::extensions::{Extensions, hides};
use crate::find::{Texts, drawn};
use crate::fonts::Headline;
use crate::form::{focusable, reachable, reachable_text};
use crate::icons::Icon;
use crate::images::picture;
use crate::info_cards::InfoCards;
use crate::library::{Subscribed, Subscriptions, on_rating};
use crate::motion::Pop;
use crate::navigation::{PageEvent, Place};
use crate::placeholder::{bar, block, circle};
use crate::rich_text::{OnMenu, OnOpen, link_menu, rich_text};
use crate::settings::Settings;
use crate::share_dialog::{ShareDialog, Shared};
use crate::streamer::{TITLE_HIDDEN, channel_label, is_hidden_channel, without_handles};
use crate::stretch::Stretch;
use crate::strip::Strip;
use crate::theme::Theme;
use crate::tooltip::tooltip;

// Below this, the button for the download is in the menu.
const DOWNLOAD_FROM: f32 = 440.0;
const PADDING: f32 = 12.0;
const RING: f32 = 2.0;
const OWNER_PICTURE: f32 = 40.0;
const DESCRIPTION: &str = "description";
const LINE: f32 = 20.0;
const CLOSED_LINES: f32 = 3.0;
const FADE: f32 = 16.0;
const CHAPTER_WIDTH: f32 = 168.0;
const CHAPTER_GAP: f32 = 8.0;
const CHAPTER_HEIGHT: f32 = CHAPTER_WIDTH * 9.0 / 16.0;
// Long videos have hundreds. "View all" shows the rest.
const MAX_CHAPTER_CARDS: usize = 30;

const HEAD: &str = "video-head";
pub(super) const HEAD_SPOT: TextSpot = TextSpot { part: HEAD, row: 0 };
pub(super) const DESCRIPTION_TEXT: &str = "description";
pub(super) const CHAPTERS: &str = "chapter-card";
// What YouTube puts below the description, which is only there while that is open.
pub(super) const SECTIONS: &str = "description-sections";

pub struct Details {
    pub title: SharedString,
    // Changes while a live video plays.
    views: Option<String>,
    facts: SharedString,
    exact_facts: SharedString,
    hashtags: RichText,
    description: RichText,
    description_size: Stretch,
    closed_height: Cell<Pixels>,
    date: SharedString,
    exact_date: SharedString,
    // In the person's own format, if it's known.
    local: Option<LocalFacts>,
    pub likes: SharedString,
    pub likes_when_liked: SharedString,
    pub like_status: LikeStatus,
    ratings: Clicks<LikeStatus>,
    pop: Pop,
    pub(super) like_motion: LikeMotion,
    pub channel: Owner,
    pub chapters: Vec<ChapterRow>,
    chapter_strip: Strip,
    transcript: Option<String>,
    share_code: Option<String>,
    pub share: Option<Entity<ShareDialog>>,
    pub info_panels: InfoPanels,
    pub(super) sections: Sections,
    pub(super) site: SiteActions,
    pub(super) shop: Option<ShopView>,
    // For the page of a download.
    pub(super) saved: Option<SavedFacts>,
}

struct LocalFacts {
    date: SharedString,
    facts: SharedString,
    exact_facts: SharedString,
}

impl LocalFacts {
    fn new(date: &str, is_day: bool, [views, exact_views]: [&Option<String>; 2]) -> Option<Self> {
        let date = shown_day(date, is_day)?;
        let line = |views: &Option<String>| line([views.as_deref(), Some(&date)]);
        Some(Self { facts: line(views), exact_facts: line(exact_views), date })
    }
}

pub struct Owner {
    id: SharedString,
    name: SharedString,
    avatar: Option<ImageSource>,
    subscribers: Option<SharedString>,
    is_verified: bool,
    // Set when the channel isn't the only one. The name is the credit for all of them then.
    collaborators: Option<Rc<Collaborators>>,
}

// The title, the channel with the buttons beside it, and the description.
pub(super) fn placeholder(width: f32, theme: &Theme) -> Div {
    let owner = div()
        .flex()
        .items_center()
        .gap_3()
        .child(circle(OWNER_PICTURE, theme))
        .child(div().w(px(140.0)).child(bar(0.9, 14.0, 22.0, theme)).child(bar(0.6, 10.0, 18.0, theme)))
        .child(block(96.0, BUTTON, BUTTON / 2.0, theme));
    let has_room = width >= DOWNLOAD_FROM;
    let buttons = [136.0, 92.0, 116.0].map(|width| block(width, BUTTON, BUTTON / 2.0, theme));
    let description = div().w_full().h(px(2.0 * PADDING + CLOSED_LINES * LINE + LINE)).rounded(px(12.0)).bg(theme.chip);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .pt_3()
        .child(bar(0.6, 20.0, 28.0, theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(owner)
                .when(has_room, |line| line.child(div().flex().gap_2().children(buttons))),
        )
        .child(div().pt_0p5().child(description))
}

fn line(facts: [Option<&str>; 2]) -> SharedString {
    facts.into_iter().flatten().filter(|fact| !fact.is_empty()).collect::<Vec<_>>().join("  ").into()
}

impl Details {
    // Whether anything is different now.
    pub fn set_live(&mut self, news: LiveFacts) -> bool {
        let date = news.date.map(SharedString::from).filter(|date| *date != self.exact_date);
        let title = news.title.map(SharedString::from).filter(|title| *title != self.title);
        let is_new = date.is_some() || title.is_some() || news.views.as_ref().is_some_and(|_| news.views != self.views);
        if let Some(title) = title {
            self.title = title;
        }
        if let Some(date) = date {
            self.date = shorten_age(&date).into();
            self.exact_date = date;
        }
        if news.views.is_some() {
            self.views = news.views;
        }
        if is_new {
            self.facts = line([self.views.as_deref(), Some(&self.date)]);
            self.exact_facts = line([self.views.as_deref(), Some(&self.exact_date)]);
            self.local = LocalFacts::new(&self.exact_date, false, [&self.views, &self.views]);
        }
        is_new
    }
}

impl Details {
    pub fn new(video_id: &str, mut watch: Watch, cards: Rc<InfoCards>, cx: &App) -> Self {
        let channel = watch.channel;
        let shop = watch.on_website.shop.take().map(Into::into);
        let exact_date = watch.exact_date.as_deref();
        let is_day = watch.published.is_some();
        let local = exact_date.and_then(|date| LocalFacts::new(date, is_day, [&watch.views, &watch.exact_views]));
        let likes = watch.likes.map_or_else(|| word(Word::Like, cx), SharedString::from);
        let date = watch.date.as_deref().map(shorten_age).unwrap_or_default();
        let channel_id = SharedString::from(channel.id);
        let collaborators = Collaborators::new(channel.collaborators);
        Self {
            title: watch.title.into(),
            facts: line([watch.views.as_deref(), Some(&date)]),
            date: date.into(),
            exact_date: watch.exact_date.clone().unwrap_or_default().into(),
            local,
            exact_facts: line([
                watch.exact_views.as_deref().or(watch.views.as_deref()),
                watch.exact_date.as_deref().or(watch.date.as_deref()),
            ]),
            views: watch.views,
            hashtags: watch.hashtags,
            description: watch.description,
            description_size: Stretch::default(),
            closed_height: Cell::default(),
            likes_when_liked: watch.likes_when_liked.map_or_else(|| likes.clone(), Into::into),
            likes,
            like_status: watch.like_status,
            ratings: Clicks::new(watch.like_status),
            pop: Pop::default(),
            like_motion: LikeMotion::new(watch.like_animation),
            channel: Owner {
                id: channel_id.clone(),
                name: channel.credit.filter(|_| collaborators.is_some()).unwrap_or(channel.name).into(),
                avatar: channel.avatar.map(picture),
                subscribers: channel.subscribers.map(Into::into),
                is_verified: channel.is_verified,
                collaborators,
            },
            chapters: watch.chapters.into_iter().map(Into::into).collect(),
            chapter_strip: Strip::default(),
            transcript: watch.transcript,
            share_code: watch.share_code,
            share: None,
            info_panels: InfoPanels::new(watch.info_panels, watch.making),
            sections: Sections::new(watch.sections, cards),
            site: SiteActions::new(video_id, &channel_id, watch.on_website),
            shop,
            saved: None,
        }
    }
}

impl Details {
    // `title` is the one that shows.
    pub(super) fn tell(&self, title: SharedString, is_covered: bool, texts: &mut Texts, cx: &App) {
        let channel = &self.channel;
        if !is_covered {
            texts.add(HEAD, 0, &title);
        }
        texts.add(HEAD, 0, &channel_label(&channel.name, Some(&channel.id), cx));
        if is_covered || hides(Part::Description, cx) {
            return;
        }
        texts.add(DESCRIPTION_TEXT, 0, &without_handles(&self.hashtags.text.clone().into(), cx));
        texts.add(DESCRIPTION_TEXT, 0, &without_handles(&self.description.text.clone().into(), cx));
        if !hides(Part::Chapters, cx) {
            let chapters = self.chapters.iter().take(MAX_CHAPTER_CARDS).enumerate();
            chapters.for_each(|(index, chapter)| texts.add(CHAPTERS, index as u64, &chapter.title));
        }
    }
}

impl WatchPage {
    pub(super) fn unfold_description(&mut self, cx: &mut Context<Self>) {
        if !self.is_description_open && !self.full_screen.shows_description() {
            self.set_description_open(true, cx);
        }
    }

    pub(super) fn reveal_chapter(&self, index: usize) {
        if let Some(details) = &self.details {
            let start = (CHAPTER_WIDTH + CHAPTER_GAP) * index as f32;
            details.chapter_strip.reveal(start, start + CHAPTER_WIDTH);
        }
    }

    fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    pub(super) fn rate(&mut self, wanted: LikeStatus, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            cx.emit(PageEvent::Notice("Sign in to rate this video.".into()));
            return;
        };
        let Some(details) = &mut self.details else { return };
        let after = if details.like_status == wanted { LikeStatus::None } else { wanted };
        details.like_status = after;
        details.like_motion.press(after == LikeStatus::Liked, cx);
        if after == LikeStatus::Liked {
            details.pop.start();
        }
        let clicks = details.ratings.clone();
        self.count_your_dislike();
        let (backend, video_id) = (self.backend.clone(), self.video_id.clone());
        let mut turn = clicks.take_turn();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let sent = backend.run({
                let (youtube, video_id) = (backend.youtube.clone(), video_id.clone());
                async move { Ok(youtube.rate(&who, &video_id, after).await) }
            });
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                on_rating(cx);
                // A later click says itself how it went.
                let Some(settled) = clicks.settle(result.is_ok().then_some(after)) else { return };
                if settled.has_changed {
                    cx.global::<Extensions>().rated(&video_id, rating(settled.value));
                }
                if let Some(details) = this.details.as_mut().filter(|details| details.ratings.is(&clicks)) {
                    details.like_status = settled.value;
                    this.count_your_dislike();
                }
                if let Err(failure) = result {
                    log::warn!("the rating wasn't saved: {failure}");
                    cx.emit(PageEvent::Notice(rating_notice(&failure).into()));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // Also for other channels, from the cards at the end of the video.
    pub(super) fn subscribe_to(&mut self, channel: SharedString, is_wanted: bool, cx: &mut Context<Self>) {
        if *self.subscribe.read(cx).channel() == channel {
            self.subscribe.update(cx, |button, cx| button.change(is_wanted, cx));
            return;
        }
        let Some(who) = self.backend.youtube.account().identity() else {
            cx.emit(PageEvent::Notice(word(Word::SignInToSubscribe, cx)));
            return;
        };
        self.show_subscription(&channel, is_wanted, cx);
        let action = if is_wanted { SubscribeAction::Subscribe } else { SubscribeAction::Unsubscribe };
        let clicks = self.other_channels.entry(channel.clone()).or_insert_with(|| Clicks::new(!is_wanted)).clone();
        let (mut turn, backend) = (clicks.take_turn(), self.backend.clone());
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let sent = backend.run({
                let (youtube, channel) = (backend.youtube.clone(), channel.clone());
                async move { Ok(youtube.change_subscription(&who, &channel, action).await) }
            });
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                Subscriptions::report(channel.clone(), is_wanted, &result, cx);
                let is_here = this.other_channels.get(&channel).is_some_and(|shown| shown.is(&clicks));
                if let Some(settled) = clicks.settle(result.is_ok().then_some(is_wanted)).filter(|_| is_here) {
                    this.show_subscription(&channel, settled.value, cx);
                }
                let Err(failure) = result else { return };
                log::warn!("the subscription wasn't changed: {failure}");
                let notice = match failure {
                    EditFailure::Refused(_) => "Your subscription wasn't changed. Try again.",
                    EditFailure::Unclear(_) => {
                        "YouTube didn't answer, so it's unclear whether your subscription was changed."
                    }
                };
                cx.emit(PageEvent::Notice(notice.into()));
            });
        })
        .detach();
    }

    pub(super) fn show_subscription(&mut self, channel: &str, is_subscribed: bool, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| player.show_subscription(channel, is_subscribed, cx));
        cx.notify();
    }

    pub fn share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let position = self.player.read(cx).position_of(&self.video_id);
        let (video_id, is_online) = (self.video_id.clone(), self.origin == Origin::YouTube);
        let Some(details) = &mut self.details else { return };
        let code = details.share_code.clone().filter(|_| is_online);
        let dialog = details.share.get_or_insert_with(|| {
            let dialog = cx.new(ShareDialog::new);
            cx.subscribe(&dialog, |_, _, event: &PageEvent, cx| cx.emit(event.clone())).detach();
            dialog
        });
        dialog.update(cx, |dialog, cx| dialog.open(Shared::video(&video_id, code, position), window, cx));
        cx.notify();
    }

    fn open_save_menu(&mut self, cx: &mut Context<Self>) {
        if self.is_signed_in() {
            let video_id = self.video_id.to_string();
            self.save.update(cx, |save, cx| save.open(video_id, cx));
        } else {
            cx.emit(PageEvent::Notice(word(Word::SignInToSave, cx)));
        }
    }

    fn set_description_open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        if let Some(details) = &self.details {
            let size = &details.description_size;
            if is_open {
                if !size.is_closing() {
                    details.closed_height.set(size.height());
                }
                size.start(cx);
            } else {
                size.close_to(details.closed_height.get(), cx);
            }
        }
        self.is_description_open = is_open;
        cx.notify();
    }

    // What others may read of the channel's own title.
    // The channel's own, or a better one from an extension.
    pub(super) fn shown_title(&self, details: &Details, cx: &App) -> SharedString {
        if self.is_title_covered(cx) {
            return TITLE_HIDDEN.into();
        }
        let is_asked = self.origin != Origin::Download;
        let branded =
            is_asked.then(|| cx.global::<Extensions>().branding(&self.video_id, &details.title, cx)).flatten();
        let saved = || details.saved.as_ref()?.better_title(cx);
        let better = branded.and_then(|new| new.title.clone()).or_else(saved);
        without_handles(better.as_ref().unwrap_or(&details.title), cx)
    }

    pub(super) fn render_details(
        &self,
        details: &Details,
        width: f32,
        shade: Shade,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let title = self.shown_title(details, cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .children(self.is_title_covered(cx).then(|| self.render_covered_title(theme, cx)))
            .when(!self.is_title_covered(cx), |page| {
                page.child(
                    shade
                        .soft(div())
                        .id("video-title")
                        .text_spot(HEAD_SPOT)
                        .when(!is_right_to_left(&title), |line| line.self_start().max_w_full())
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .headline()
                        .child(title.clone())
                        .on_mouse_down(MouseButton::Right, copies(title, cx)),
                )
            })
            .children(self.render_source(theme, cx).map(|line| shade.soft(line)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(shade.soft(self.render_channel(details, theme, cx)).text_spot(HEAD_SPOT))
                    .children(self.render_actions(details, width, theme, cx).map(|actions| shade.soft(actions))),
            )
            .child(
                div()
                    .pt_0p5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(details.info_panels.render(shade, &self.opens_links(cx), cx))
                    .children(
                        self.render_description(details, width, window, cx).map(|description| shade.flat(description)),
                    ),
            )
            .children(details.share.clone())
    }

    fn render_covered_title(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_3()
            .text_size(px(20.0))
            .line_height(px(28.0))
            .headline()
            .child(Icon::Streamer.view(24.0, theme.text_secondary))
            .child(TITLE_HIDDEN)
            .child(
                pill("show-title", theme).child("Show").on_click(cx.listener(|this, _, _, cx| this.uncover_title(cx))),
            )
    }

    pub(super) fn opens_links(&self, cx: &Context<Self>) -> OnOpen {
        Rc::new(cx.listener(|this, target: &Target, _, cx| this.follow(target, cx)))
    }

    pub(super) fn render_channel(&self, details: &Details, theme: &Theme, cx: &Context<Self>) -> Div {
        let channel = &details.channel;
        if let Some(collaborators) = &channel.collaborators {
            let credit = channel_label(&channel.name, Some(&channel.id), cx);
            return self.render_collaborators(&credit, collaborators, theme, cx);
        }
        let join = self.render_join(details, cx.global::<Extensions>().tidy().parts(), cx);
        let id = channel.id.clone();
        let link = |element: Stateful<Div>| {
            let id = channel.id.clone();
            element
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Place::channel(id.to_string())))))
        };
        let is_hidden = is_hidden_channel(Some(&channel.id), cx);
        let has_picture =
            (channel.avatar.is_some() || self.origin == Origin::YouTube) && !hides(Part::ChannelPictures, cx);
        div()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Menu(ContextMenu::channel(event.position, &id)));
                }),
            )
            .when(has_picture, |row| {
                let picture = avatar(channel.avatar.as_ref().filter(|_| !is_hidden), OWNER_PICTURE, theme);
                row.child(link(div().id("owner-avatar")).flex_none().child(picture))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        link(reachable_text(div().id("owner"), theme.text))
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(div().truncate().child(channel_label(&channel.name, Some(&channel.id), cx)))
                            .when(channel.is_verified, |name| {
                                name.child(Icon::Verified.view(12.0, theme.text_secondary))
                            }),
                    )
                    .children(channel.subscribers.clone().filter(|_| !hides_counts(cx) && !is_hidden).map(
                        |subscribers| div().text_size(px(12.0)).text_color(theme.text_secondary).child(subscribers),
                    )),
            )
            .when(self.origin == Origin::YouTube, |row| {
                row.child(div().ml_4().flex().gap_2().children(join).child(self.subscribe.clone()))
            })
    }

    fn render_collaborators(
        &self,
        credit: &SharedString,
        collaborators: &Rc<Collaborators>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let opened = collaborators.clone();
        let subscribe = match collaborators.has_subscribed_to_all() {
            true => pill("subscribe-to-all", theme).child(word(Word::Subscribed, cx)),
            false => strong("subscribe-to-all", theme).child(word(Word::Subscribe, cx)),
        };
        let subscribe =
            subscribe.on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Collaborators(opened.clone()))));
        let names = opens_collaborators("owner", collaborators, cx).min_w_0().text_size(px(16.0));
        div()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .when(!hides(Part::ChannelPictures, cx), |row| {
                let pictures = collaborators.pictures(OWNER_PICTURE, theme, cx);
                row.child(opens_collaborators("owner-avatar", collaborators, cx).flex_none().child(pictures))
            })
            .child(names.truncate().font_weight(FontWeight::MEDIUM).child(credit.clone()))
            .when(self.origin == Origin::YouTube, |row| row.child(div().ml_4().flex_none().child(subscribe)))
    }

    // After a change from any place, also while another page is open.
    pub(super) fn on_subscribed(&mut self, news: &Subscribed, cx: &mut Context<Self>) {
        let Some(is_subscribed) = news.is_subscribed else { return };
        if let Some(clicks) = self.other_channels.get(&news.channel) {
            clicks.learn(is_subscribed);
            if clicks.is_waiting() {
                return;
            }
        }
        // The button knows what is on its way, and says so itself.
        if *self.subscribe.read(cx).channel() != news.channel {
            self.on_subscription(&SubscriptionChanged { channel: news.channel.clone(), is_subscribed }, cx);
        }
    }

    // From the window with the channels that made a video together.
    pub fn on_subscription(&mut self, change: &SubscriptionChanged, cx: &mut Context<Self>) {
        let collaborators = self.details.as_ref().and_then(|details| details.channel.collaborators.as_ref());
        if let Some(collaborators) = collaborators {
            collaborators.show_subscription(&change.channel, change.is_subscribed);
        }
        self.show_subscription(&change.channel, change.is_subscribed, cx);
    }

    fn render_actions(&self, details: &Details, width: f32, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let hidden = cx.global::<Extensions>().tidy().parts();
        let is_online = self.origin == Origin::YouTube;
        let (has_likes, has_save) =
            (is_online && !hidden.has(Part::LikeButtons), is_online && !hidden.has(Part::SaveButton));
        let (has_share, has_more) = (!hidden.has(Part::ShareButton), !hidden.has(Part::MoreButton));
        let download = self.download_order(details, cx).filter(|_| !hidden.has(Part::DownloadButton));
        let has_room = width >= DOWNLOAD_FROM;
        let folded = download.clone().filter(|_| !has_room);
        let has_site = details.site.has_buttons(width, hidden);
        if !(has_likes || has_share || has_save || has_more || has_site || download.is_some() && has_room) {
            return None;
        }
        let has_no_counts = hides_counts(cx);
        let status = details.like_status;
        let (like_icon, likes) = match status {
            LikeStatus::Liked => (Icon::Liked, &details.likes_when_liked),
            _ => (Icon::Like, &details.likes),
        };
        let dislike_icon = if status == LikeStatus::Disliked { Icon::Disliked } else { Icon::Dislike };
        let page = cx.weak_entity();
        // Asked for when it shows: the count may have changed since the mouse arrived.
        let exact_dislikes = move |window: &mut Window, cx: &mut App| {
            let page = page.upgrade();
            let count = page.and_then(|page| page.read(cx).dislikes.as_ref().map(|count| count.exact.clone()));
            tooltip(count.unwrap_or_default())(window, cx)
        };
        let is_save_open = self.save.read(cx).is_open();
        let has_save_menu = self.save.read(cx).look(cx).is_some();
        let film = has_likes.then(|| details.like_motion.film(is_dark(theme), cx)).flatten();
        let like_icon = like_icon.view(24.0, theme.text);
        let like_icon = match film.filter(|_| status == LikeStatus::Liked) {
            Some(film) => film.view(24.0, Icon::Like.view(24.0, theme.text), like_icon),
            None => details.pop.view(like_icon, "like-pop"),
        };
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .when(has_likes, |row| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(theme.chip)
                        .child(
                            tinted("like", transparent_black(), theme.chip, theme)
                                .rounded_r_none()
                                .child(like_icon)
                                .child(if has_no_counts { word(Word::Like, cx) } else { likes.clone() })
                                .on_click(cx.listener(|this, _, _, cx| this.rate(LikeStatus::Liked, cx))),
                        )
                        .child(div().w(px(1.0)).h(px(24.0)).bg(theme.chip_hover))
                        .child(
                            tinted("dislike", transparent_black(), theme.chip, theme)
                                .rounded_l_none()
                                .child(dislike_icon.view(24.0, theme.text))
                                .when_some(self.dislikes.as_ref().filter(|_| !has_no_counts), |button, dislikes| {
                                    button.child(dislikes.short.clone()).tooltip(exact_dislikes)
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.rate(LikeStatus::Disliked, cx))),
                        ),
                )
            })
            .when(has_share, |row| {
                let share = round("share", Icon::Share, word(Word::Share, cx), theme);
                row.child(share.on_click(cx.listener(|this, _, window, cx| this.share(window, cx))))
            })
            .children(download.clone().filter(|_| has_room).map(|order| self.render_download(order, theme, cx)))
            .children(details.site.buttons(width, hidden, theme))
            .when(has_save, |row| {
                row.child(
                    div()
                        .relative()
                        .child(
                            round("save", Icon::Save, word(Word::Save, cx), theme)
                                // Pressing the button while the menu is open already closes it.
                                .when(!is_save_open, |button| {
                                    button.on_click(cx.listener(|this, _, _, cx| this.open_save_menu(cx)))
                                }),
                        )
                        .when(has_save_menu, |button| {
                            let menu = anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.0));
                            let menu = deferred(menu.child(self.save.clone()));
                            button.child(div().absolute().top(px(BUTTON + 4.0)).right_0().child(menu))
                        }),
                )
            })
            .when(has_more, |row| {
                let more = round("more-actions", Icon::MoreHorizontal, word(Word::MoreActions, cx), theme);
                row.child(more.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    this.open_more_menu(event.position(), folded.clone(), width, cx);
                })))
            });
        Some(actions)
    }

    pub(super) fn open_more_menu(
        &self,
        position: Point<Pixels>,
        download: Option<VideoOrder>,
        // Without room, the buttons for the website are in the menu.
        width: f32,
        cx: &mut Context<Self>,
    ) {
        let url = format!("https://www.youtube.com/watch?v={}", self.video_id);
        let hidden = cx.global::<Extensions>().tidy().parts();
        let menu = ContextMenu::link(position, url).with_download(download);
        let menu = match &self.details {
            Some(details) => details.site.add_to(menu, width, hidden),
            None => menu,
        };
        cx.emit(PageEvent::Menu(menu));
    }

    // Nothing for a live stream or a premiere, and for what YouTube doesn't let play.
    pub(super) fn download_order(&self, details: &Details, cx: &App) -> Option<VideoOrder> {
        let is_known = DownloadList::of(cx).read(cx).find(&self.video_id).is_some();
        (is_known || self.player.read(cx).can_download() && !self.player.read(cx).is_live()).then(|| VideoOrder {
            video_id: self.video_id.clone(),
            title: details.title.clone(),
            channel: details.channel.name.clone(),
            is_public: self.shareable.is_some() || self.uncovered.title,
        })
    }

    fn render_download(&self, order: VideoOrder, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let (icon, label) = DownloadList::of(cx).read(cx).label(&self.video_id);
        let button = if label.ends_with('%') {
            pill("download", theme).child(icon.view(BUTTON_ICON, theme.text)).child(label)
        } else {
            round("download", icon, label, theme)
        };
        button.on_click(cx.listener(move |_, _, _, cx| {
            cx.emit(PageEvent::Download(ListOrder::Video(order.clone())));
        }))
    }

    pub(super) fn render_description(
        &self,
        details: &Details,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        // It often begins with the title.
        if self.is_title_covered(cx) {
            return None;
        }
        let theme = cx.global::<Theme>();
        // The panel in full screen has nothing else in it.
        let has_own_panel = self.full_screen.shows_description();
        let is_open = self.is_description_open || has_own_panel;
        let on_open = self.opens_links(cx);
        let plain = div()
            .id("description")
            .text_spot(TextSpot { part: DESCRIPTION_TEXT, row: 0 })
            .selectable(true)
            .p(px(PADDING))
            .rounded(px(12.0))
            .bg(theme.chip)
            .text_size(px(14.0))
            .line_height(px(LINE));
        if hides(Part::Description, cx) {
            // How the video was made is a notice from YouTube, and no part of what the channel wrote.
            return details.info_panels.render_making(on_open).map(|making| plain.child(making.pt_0()));
        }
        let this = cx.weak_entity();
        let on_menu: OnMenu = Rc::new(move |target: &Target, position: Point<Pixels>, _: &mut Window, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Menu(link_menu(target, position))));
        });
        // The rest stays while the box closes over it.
        let has_rest = is_open || details.description_size.is_closing();
        let local = details.local.as_ref().filter(|_| cx.global::<Settings>().exact_dates);
        let facts = match (hides_counts(cx), is_open, local) {
            (true, _, Some(local)) => &local.date,
            (false, true, Some(local)) => &local.exact_facts,
            (false, false, Some(local)) => &local.facts,
            (true, true, None) => &details.exact_date,
            (true, false, None) => &details.date,
            (false, true, None) => &details.exact_facts,
            (false, false, None) => &details.facts,
        };
        let saved = details.saved.as_ref().filter(|_| !hides_counts(cx));
        let counts = saved.and_then(|saved| saved.counts(is_open, cx));
        let hashtags = rich_text("hashtags".into(), &details.hashtags, on_open.clone())
            .link_color(theme.text_secondary)
            .on_menu(on_menu.clone());
        let text = rich_text("description-text".into(), &details.description, on_open.clone()).on_menu(on_menu);
        let text = if has_rest { text } else { text.cut(px(CLOSED_LINES * LINE), px(FADE), render_more(theme, cx)) };
        let ring = theme.text;
        let description = plain
            .group(DESCRIPTION)
            // Also while it's open, so that Tab goes on with what is in it.
            .tab_index(0)
            .p(px(PADDING - RING))
            .border(px(RING))
            .border_color(transparent_black())
            .when(!is_open, |description| description.focus_visible(move |style| style.border_color(ring)))
            .on_mouse_down(MouseButton::Right, copies(details.description.text.clone().into(), cx))
            .when(!is_open, |description| {
                description
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.chip_hover))
                    .on_click(cx.listener(|this, _, _, cx| this.set_description_open(true, cx)))
            })
            .child(
                div().flex().flex_wrap().gap_x_2().font_weight(FontWeight::MEDIUM).child(facts.clone()).child(hashtags),
            )
            .children(counts.map(|counts| div().text_color(theme.text_secondary).child(counts)))
            .child(details.description_size.view(div().child(text).when(has_rest, |description| {
                let sections = self.render_sections(details, width - 2.0 * PADDING, &on_open, window, cx);
                description.pb_4().child(div().text_spot(drawn(SECTIONS)).children(sections))
            })))
            .when(is_open && !has_own_panel, |description| {
                description.child(
                    focusable("description-toggle", theme)
                        .self_start()
                        .mx(px(-2.0))
                        .rounded(px(4.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(word(Word::Less, cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.set_description_open(false, cx);
                        })),
                )
            });
        Some(description)
    }

    pub(super) fn render_chapters(
        &self,
        details: &Details,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if details.chapters.is_empty() || hides(Part::Chapters, cx) {
            return None;
        }
        let theme = cx.global::<Theme>();
        let card = |(index, chapter): (usize, &ChapterRow)| {
            let start = chapter.start;
            reachable(div().id(("chapter", index)), theme.text)
                .text_spot(TextSpot { part: CHAPTERS, row: index as u64 })
                .w(px(CHAPTER_WIDTH))
                .flex_none()
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.jump_to(start, cx)))
                .child(
                    div().w_full().h(px(CHAPTER_HEIGHT)).rounded(px(8.0)).bg(theme.chip).children(
                        chapter
                            .thumbnail
                            .clone()
                            .map(|source| img(source).size_full().rounded(px(8.0)).object_fit(ObjectFit::Cover)),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .line_clamp(2)
                        .text_ellipsis()
                        .font_weight(FontWeight::MEDIUM)
                        .child(chapter.title.clone()),
                )
                .child(time(chapter.time.clone(), theme))
        };
        let cards = details.chapters.iter().take(MAX_CHAPTER_CARDS).enumerate().map(card);
        let header = div().flex().items_center().justify_between().child(heading(word(Word::Chapters, cx))).child(
            text_button("all-chapters", theme).child(word(Word::ViewAll, cx)).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(details) = &this.details {
                        let chapters = details.chapters.clone();
                        this.side.update(cx, |side, cx| side.show_chapters(chapters, cx));
                        this.scroll_to_top(cx);
                    }
                },
            )),
        );
        let size = [width, width - CHAPTER_WIDTH, CHAPTER_HEIGHT / 2.0 - 20.0];
        let row = details.chapter_strip.view("chapters", div().gap(px(CHAPTER_GAP)).children(cards), size, window, cx);
        Some(div().pt_6().flex().flex_col().gap_2().child(header).child(row))
    }

    pub(super) fn render_transcript(&self, details: &Details, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let params = details.transcript.clone().filter(|_| !hides(Part::Transcript, cx))?;
        let show = text_button("show-transcript", theme).child(word(Word::ShowTranscript, cx)).on_click(cx.listener(
            move |this, _, _, cx| {
                let params = params.clone();
                this.side.update(cx, |side, cx| side.show_transcript(params, cx));
                this.scroll_to_top(cx);
            },
        ));
        Some(
            div()
                .pt_6()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(heading(word(Word::Transcript, cx)))
                .child(word(Word::TranscriptHint, cx))
                .child(show),
        )
    }
}

fn copies(text: SharedString, cx: &Context<WatchPage>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
        cx.stop_propagation();
        cx.emit(PageEvent::Menu(ContextMenu::text(event.position, text.to_string())));
    })
}

fn rating_notice(failure: &EditFailure) -> &'static str {
    match failure {
        EditFailure::Refused(_) => "Your rating wasn't saved. Try again.",
        EditFailure::Unclear(_) => "YouTube didn't answer, so it's unclear whether your rating was saved.",
    }
}

pub fn rating(status: LikeStatus) -> Rating {
    match status {
        LikeStatus::None => Rating::None,
        LikeStatus::Liked => Rating::Liked,
        LikeStatus::Disliked => Rating::Disliked,
    }
}

pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(px(20.0)).line_height(px(28.0)).headline().child(text.into())
}

// Lies on the text of the closed description, so it has the box's colour itself.
fn render_more(theme: &Theme, cx: &App) -> Div {
    let fill = |chip| Hsla::from(theme.background.blend(chip));
    if theme.see_through > 0.0 {
        return render_see_through_more(theme, cx);
    }
    let (color, hover) = (fill(theme.chip), fill(theme.chip_hover));
    div().flex().font_weight(FontWeight::MEDIUM).child(div().relative().w(px(FADE)).child(fade(color, hover))).child(
        div()
            .pl_2()
            .selectable(false)
            .bg(color)
            .group_hover(DESCRIPTION, move |style| style.bg(hover))
            .child(word(Word::More, cx)),
    )
}

// The colour of the box only comes out right in two steps then: the page, and what the box adds to it.
fn render_see_through_more(theme: &Theme, cx: &App) -> Div {
    let (color, hover) = (theme.chip, theme.chip_hover);
    let layer = || div().absolute().inset_0();
    div()
        .flex()
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .relative()
                .w(px(FADE))
                .child(layer().child(fade_over(theme.background.into(), true)))
                .child(fade(color.into(), hover.into())),
        )
        .child(
            div()
                .relative()
                .pl_2()
                .selectable(false)
                .bg(theme.page())
                .child(layer().bg(color).group_hover(DESCRIPTION, move |style| style.bg(hover)))
                .child(word(Word::More, cx)),
        )
}

// Hides the end of the text, in the colour that the box has with the mouse on it or without.
fn fade(color: Hsla, hover: Hsla) -> Div {
    let layer = |color| div().absolute().inset_0().child(fade_over(color, false));
    div()
        .absolute()
        .inset_0()
        .child(layer(color).group_hover(DESCRIPTION, |style| style.invisible()))
        .child(layer(hover).invisible().group_hover(DESCRIPTION, |style| style.visible()))
}

// Its full colour is beside the word, which is on the left where the text runs to the left.
fn fade_over(color: Hsla, shows_backdrop: bool) -> impl IntoElement {
    let paint = move |bounds, (), window: &mut Window, _: &mut App| {
        let angle = if window.is_rtl() { 270.0 } else { 90.0 };
        let fade = linear_gradient(angle, linear_color_stop(color.opacity(0.0), 0.0), linear_color_stop(color, 1.0));
        window.paint_quad(fill(bounds, if shows_backdrop { fade.showing_backdrop() } else { fade }));
    };
    canvas(|_, _, _| (), paint).size_full()
}

pub(super) fn text_button(id: &'static str, theme: &Theme) -> Stateful<Div> {
    outlined(id, theme).text_color(theme.link)
}
