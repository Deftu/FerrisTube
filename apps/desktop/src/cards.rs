use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_innertube::{
    Audience, Card, DismissalKind, ExplorePage, FoundChannel, FoundPlaylist, FoundShort, FoundVideo, KnownVideo,
    PlaylistKind, RichText, ShortLink, UpNext, is_mix,
};
use ferristube_tidy::{Frame, Listed, ListedKind, Part};
use ferristube_ui::seconds;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, BorderStyle, ClickEvent, Context, Div, ElementId, EventEmitter,
    FocusHandle, FontWeight, Hsla, ImageSource, MouseButton, MouseDownEvent, ObjectFit, Pixels, Point, Resource, Rgba,
    SharedString, Stateful, Transformation, Window, canvas, div, img, is_right_to_left, linear_color_stop,
    linear_gradient, outline, percentage, px, relative, rgb,
};

use crate::backend::Backend;
use crate::buttons::pill;
use crate::card_details::{CardDetails, DOT};
use crate::card_hover::{CardHover, hover_layer, hovering};
use crate::card_margin::Margin;
use crate::card_state::{CardState, gone_card};
use crate::collaborators::{Collaborators, opens_collaborators};
use crate::context_menu::ContextMenu;
use crate::exact_dates::ExactDates;
use crate::extensions::{Extensions, hides};
use crate::form::focusable;
use crate::game_card::GameCard;
use crate::icons::Icon;
use crate::left_off::LeftOff;
use crate::navigation::{PageEvent, Place};
use crate::post_card::{POST_WIDTH, PostCard, post_card, post_tile};
use crate::queue::{Facts, Queued};
use crate::settings::Settings;
use crate::streamer::{TITLE_HIDDEN, channel_label, is_hidden_channel, is_title_covered, without_handles};
use crate::summary::SummaryBox;
use crate::theme::{BRAND, Theme, black, white};
use crate::tooltip::tooltip;

pub const VIDEO_ASPECT: f32 = 16.0 / 9.0;
const SHORT_ASPECT: f32 = 9.0 / 16.0;
pub const RADIUS: f32 = 12.0;
const PROGRESS_HEIGHT: f32 = 4.0;
// Room above a playlist's thumbnail for the edges of what lies behind it.
pub const STACK_HEIGHT: f32 = 8.0;
const LINE: f32 = 18.0;
const MORE_SIZE: f32 = 40.0;
// Between the text of a card and the end of its picture, without what the button lies over.
const MORE_ROOM: f32 = 22.0;
// Smaller pictures have less round corners.
const LARGE: f32 = 300.0;
pub const SMALL_RADIUS: f32 = 8.0;
pub const GROUP: &str = "card";

// A card with everything a frame needs already in the types that GPUI draws.
pub enum CardView {
    Video(VideoCard),
    Short(ShortCard),
    Playlist(PlaylistCard),
    Channel(ChannelCard),
    Game(GameCard),
    Post(Rc<PostCard>),
}

pub struct VideoCard {
    pub video_id: SharedString,
    pub title: SharedString,
    pub channel: Option<SharedString>,
    pub channel_id: Option<SharedString>,
    pub channel_avatar: Option<ImageSource>,
    pub is_verified: bool,
    pub details: Option<SharedString>,
    pub snippet: Option<SharedString>,
    // Only for the one at the top of a channel's page.
    pub about: Option<RichText>,
    pub badges: Vec<SharedString>,
    pub thumbnail: Thumbnail,
    pub collaborators: Option<Rc<Collaborators>>,
    pub summary: Option<Box<SummaryBox>>,
    // What the queue needs to show it.
    pub facts: Rc<Facts>,
    // Streamer mode covers the page around it as a whole. Whoever uncovers the page wants to see its titles too.
    has_covered_page: bool,
    is_for_members: bool,
    is_upcoming: bool,
    is_music: bool,
    is_from_artist: bool,
    has_products: bool,
    seconds: Option<u32>,
    views_length: usize,
    line: CardDetails,
    details_without_views: OnceCell<Option<SharedString>>,
    // Set for a Short.
    pub short: Option<Rc<ShortLink>>,
    pub state: Rc<CardState>,
}

pub struct ShortCard {
    pub title: SharedString,
    pub details: Option<SharedString>,
    pub thumbnail: Thumbnail,
    pub link: Rc<ShortLink>,
    pub state: Rc<CardState>,
}

pub struct PlaylistCard {
    pub id: SharedString,
    pub title: SharedString,
    pub channel: Option<SharedString>,
    pub channel_id: Option<SharedString>,
    pub details: Option<SharedString>,
    pub first_video: Option<SharedString>,
    pub thumbnail: Thumbnail,
    // Whether it's drawn as wide as tall.
    pub is_square: bool,
    is_podcast: bool,
    is_music: bool,
    is_from_artist: bool,
    // What lies behind it, in a light and a dark window.
    stack_colors: Option<[Rgba; 2]>,
    pub state: Rc<CardState>,
}

pub struct ChannelCard {
    pub id: SharedString,
    pub name: SharedString,
    pub is_verified: bool,
    pub details: Option<SharedString>,
    pub snippet: Option<SharedString>,
    pub avatar: Option<ImageSource>,
    pub state: Rc<CardState>,
    handle: OnceCell<Option<SharedString>>,
}

#[derive(Default)]
pub struct Thumbnail {
    pub image: Option<ImageSource>,
    pub badge: Option<SharedString>,
    pub badge_icon: Option<Icon>,
    pub is_live: bool,
    pub progress: Option<f32>,
    // Around a picture that doesn't have the frame's shape.
    pub backdrop: Option<Rgba>,
    // The one that was asked for last.
    frame: RefCell<Option<(Frame, ImageSource)>>,
    // Whether an extension has another picture for it.
    is_replaced: Cell<bool>,
}

impl From<Card> for CardView {
    fn from(card: Card) -> Self {
        match card {
            Card::Video(video) => Self::Video(VideoCard::from(video).on_page()),
            Card::Short(short) => Self::Short(short.into()),
            Card::Playlist(playlist) => Self::Playlist(playlist.into()),
            Card::Channel(channel) => Self::Channel(channel.into()),
            Card::Game(game) => Self::Game(game.into()),
            Card::Post(post) => Self::Post(Rc::new((*post).into())),
            Card::Trailer(trailer) => {
                Self::Video(VideoCard { about: Some(trailer.about), ..trailer.video.into() }.on_page())
            }
        }
    }
}

impl CardView {
    // From a list that only has videos that everyone can see.
    pub fn public(card: Card) -> Self {
        match card {
            Card::Video(video) => Self::Video(VideoCard::public(video)),
            Card::Trailer(trailer) => {
                Self::Video(VideoCard { about: Some(trailer.about), ..VideoCard::public(trailer.video) })
            }
            card => card.into(),
        }
    }
}

impl From<FoundVideo> for VideoCard {
    fn from(video: FoundVideo) -> Self {
        Self::new(video, false)
    }
}

impl From<KnownVideo> for VideoCard {
    fn from(known: KnownVideo) -> Self {
        Self::new(known.video, known.audience == Audience::Everyone)
    }
}

impl VideoCard {
    // From a list that only has videos that everyone can see.
    pub fn public(video: FoundVideo) -> Self {
        Self::new(video, true)
    }

    // `is_public` is false if nobody knows.
    fn new(video: FoundVideo, is_public: bool) -> Self {
        let facts = Facts {
            title: video.title.into(),
            channel: video.channel.map(Into::into),
            channel_id: video.channel_id.map(Into::into),
            length: video.length.map(Into::into),
            is_live: video.is_live,
            thumbnail: video.thumbnail.map(Into::into),
            is_public,
        };
        let facts = Rc::new(facts);
        let video_id = SharedString::from(video.video_id);
        // A Short plays on a page of its own, where there is no queue.
        let queued = video.short.is_none().then(|| Queued { video_id: video_id.clone(), facts: Some(facts.clone()) });
        let can_play = !video.is_live && !video.is_for_members && facts.length.is_some();
        let length = facts.length.as_deref().and_then(seconds);
        let left_at = video.progress.zip(length).map(|(share, length)| f64::from(share) * f64::from(length));
        let mut state = CardState::new(queued, can_play, video.dismissals);
        state.left_at = left_at;
        state.is_music = video.is_music;
        Self {
            video_id,
            title: facts.title.clone(),
            channel: facts.channel.clone(),
            channel_id: facts.channel_id.clone(),
            channel_avatar: video.channel_avatar.map(Into::into),
            is_verified: video.is_verified,
            line: video
                .details
                .as_deref()
                .map(|details| CardDetails::new(details, video.views_length, video.has_bare_views))
                .unwrap_or_default(),
            details: video.details.map(Into::into),
            snippet: video.snippet.map(Into::into),
            about: None,
            collaborators: Collaborators::new(video.collaborators),
            summary: video.summary.map(|summary| Box::new((*summary).into())),
            badges: video.badges.into_iter().map(Into::into).collect(),
            thumbnail: Thumbnail {
                image: facts.thumbnail.clone(),
                badge: facts.length.clone(),
                badge_icon: video.is_song.then_some(Icon::Music),
                is_live: video.is_live,
                progress: video.progress,
                ..Thumbnail::default()
            },
            is_for_members: video.is_for_members,
            is_upcoming: video.is_upcoming,
            is_music: video.is_music,
            is_from_artist: video.is_from_artist,
            has_products: video.has_products,
            seconds: facts.length.as_deref().and_then(seconds),
            views_length: video.views_length,
            details_without_views: OnceCell::new(),
            facts,
            has_covered_page: false,
            short: video.short.map(Rc::new),
            state: Rc::new(state),
        }
    }
}

impl From<FoundShort> for ShortCard {
    fn from(short: FoundShort) -> Self {
        Self {
            title: short.title.into(),
            details: short.details.map(Into::into),
            thumbnail: Thumbnail { image: short.thumbnail.map(Into::into), ..Thumbnail::default() },
            link: Rc::new(short.link),
            state: Rc::new(CardState::new(None, false, short.dismissals)),
        }
    }
}

impl From<FoundPlaylist> for PlaylistCard {
    fn from(playlist: FoundPlaylist) -> Self {
        Self {
            id: playlist.id.into(),
            title: playlist.title.into(),
            channel: playlist.channel.map(Into::into),
            channel_id: playlist.channel_id.map(Into::into),
            details: playlist.details.map(|details| details.replace(DOT, "  ").into()),
            first_video: playlist.first_video.map(Into::into),
            thumbnail: Thumbnail {
                image: playlist.thumbnail.map(Into::into),
                badge: playlist.count.map(Into::into),
                badge_icon: Some(match playlist.kind {
                    PlaylistKind::Videos => Icon::Playlist,
                    PlaylistKind::Songs => Icon::Music,
                    PlaylistKind::Podcast => Icon::Podcasts,
                }),
                backdrop: playlist.backdrop.filter(|_| playlist.is_square).map(rgb),
                ..Thumbnail::default()
            },
            is_square: false,
            is_podcast: playlist.kind == PlaylistKind::Podcast,
            is_music: playlist.kind == PlaylistKind::Songs,
            is_from_artist: playlist.is_from_artist,
            stack_colors: playlist.stack_colors.map(|colors| colors.map(rgb)),
            state: Rc::new(CardState::new(None, false, playlist.dismissals)),
        }
    }
}

impl From<FoundChannel> for ChannelCard {
    fn from(channel: FoundChannel) -> Self {
        Self {
            id: channel.id.into(),
            name: channel.name.into(),
            is_verified: channel.is_verified,
            details: channel.details.map(Into::into),
            snippet: channel.snippet.map(Into::into),
            avatar: channel.avatar.map(Into::into),
            state: Rc::default(),
            handle: OnceCell::new(),
        }
    }
}

// What a card leads to, cheap enough to copy into its handlers on every frame.
#[derive(Clone)]
pub enum Subject {
    Video { video: Queued, channel_id: Option<SharedString>, playlist: Option<SharedString>, state: Rc<CardState> },
    Short { link: Rc<ShortLink>, channel_id: Option<SharedString>, state: Rc<CardState> },
    Playlist { id: SharedString, first_video: Option<SharedString>, state: Rc<CardState> },
    Channel(SharedString, Option<Rc<CardState>>),
    Game(Rc<ExplorePage>, Rc<CardState>),
    Post(Rc<PostCard>),
}

impl Subject {
    pub fn place(&self) -> Place {
        match self {
            Self::Video { video, playlist, .. } => Place::Video {
                video_id: video.video_id.to_string(),
                start: 0.0,
                playlist: playlist.as_ref().map(ToString::to_string),
                comment: None,
            },
            Self::Short { link, .. } => Place::Short(Some((**link).clone())),
            // A mix has no page.
            Self::Playlist { id, first_video: Some(video_id), .. } if is_mix(id) => {
                let (video_id, playlist) = (video_id.to_string(), Some(id.to_string()));
                Place::Video { video_id, start: 0.0, playlist, comment: None }
            }
            Self::Playlist { id, .. } => Place::Playlist(id.to_string()),
            Self::Channel(id, _) => Place::channel(id.to_string()),
            Self::Game(page, _) => Place::Explore((**page).clone()),
            Self::Post(post) => post.place(),
        }
    }

    pub fn state(&self) -> Option<&Rc<CardState>> {
        match self {
            Self::Video { state, .. } | Self::Short { state, .. } | Self::Playlist { state, .. } => Some(state),
            Self::Channel(_, state) => state.as_ref(),
            Self::Game(_, state) => Some(state),
            Self::Post(post) => Some(&post.state),
        }
    }

    // Where a click leads, which goes on with a video that plays on its card.
    fn clicked(&self, cx: &App) -> Place {
        let mut place = self.place();
        if let (Place::Video { video_id, start, .. }, Some(state)) = (&mut place, self.state()) {
            let left_off = cx.try_global::<LeftOff>().filter(|_| cx.global::<Settings>().resumes);
            if let Some((left_off, left_at)) = left_off.zip(state.left_at) {
                left_off.hint(video_id, left_at);
            }
            if let Some(left_off) = left_off.filter(|_| state.is_music) {
                left_off.learn(video_id, true);
            }
            // The preview began at the start, which isn't where the person was.
            let goes_on = state.left_at.is_none() && !left_off.is_some_and(|left_off| left_off.knows(video_id));
            *start = if goes_on { CardHover::position(state, cx) } else { 0.0 };
        }
        place
    }

    pub fn menu(&self, position: Point<Pixels>, cx: &App) -> ContextMenu {
        let menu = match self {
            Self::Video { video, channel_id, .. } => {
                ContextMenu::video(position, self.place(), video.clone(), channel_id.as_deref())
            }
            Self::Short { link, channel_id, .. } => {
                ContextMenu::video(position, self.place(), &link.video_id, channel_id.as_deref())
            }
            Self::Playlist { id, .. } => ContextMenu::playlist(position, id),
            Self::Channel(id, _) => ContextMenu::channel(position, id),
            Self::Game(page, _) => ContextMenu::link(position, page.url()),
            Self::Post(post) => post.menu(position),
        };
        // Nobody's account could remember it.
        let is_signed_in = || cx.global::<Backend>().youtube.account().is_signed_in();
        let menu = match self.state().filter(|state| !state.dismissals.is_empty() && is_signed_in()) {
            Some(state) => {
                let kinds = [DismissalKind::Video, DismissalKind::Channel];
                kinds.into_iter().fold(menu, |menu, kind| menu.with_dismissal(state, kind))
            }
            None => menu,
        };
        match self {
            Self::Video { video: Queued { facts: Some(facts), .. }, channel_id: Some(id), .. }
                if Extensions::can_hide_channels(cx) =>
            {
                menu.with_hide_channel(id.clone(), facts.channel.clone().unwrap_or_else(|| id.clone()))
            }
            _ => menu,
        }
    }
}

impl VideoCard {
    pub fn subject(&self, playlist: Option<SharedString>) -> Subject {
        let video = Queued { video_id: self.video_id.clone(), facts: Some(self.facts.clone()) };
        Subject::Video { video, channel_id: self.channel_id.clone(), playlist, state: self.state.clone() }
    }

    // For a list that belongs to a page or panel with a cover of its own.
    pub fn on_page(self) -> Self {
        Self { has_covered_page: true, ..self }
    }

    // The title and thumbnail to show, which an extension can replace.
    pub fn look(&self, cx: &App) -> (SharedString, Option<ImageSource>) {
        if is_title_covered(self.facts.is_public || self.has_covered_page, cx) {
            return (TITLE_HIDDEN.into(), None);
        }
        self.thumbnail.look(&self.video_id, &self.title, cx)
    }

    // The details to show, which can leave out the views.
    pub fn visible_details(&self, cx: &App) -> Option<&SharedString> {
        if self.views_length == 0 || !hides_counts(cx) {
            return self.details.as_ref();
        }
        let shorten = || {
            let rest = self.details.as_ref()?.get(self.views_length..)?.trim_start_matches(DOT);
            (!rest.is_empty()).then(|| SharedString::from(rest.to_owned()))
        };
        self.details_without_views.get_or_init(shorten).as_ref()
    }

    // The same as a card writes them.
    pub fn details_line(&self, theme: &Theme, cx: &App) -> Option<AnyElement> {
        let line = self.line.view(hides_counts(cx), theme)?;
        Some(match ExactDates::of(&self.video_id, cx) {
            Some(date) => line.id("details").tooltip(tooltip(date)).into_any_element(),
            None => line.into_any_element(),
        })
    }

    // Whose video it is. Several channels are a link to the window with all of them.
    pub fn owner_line<T: EventEmitter<PageEvent>>(&self, theme: &Theme, cx: &Context<T>) -> Option<Div> {
        let name = self.channel.as_ref()?;
        let Some(collaborators) = &self.collaborators else {
            return Some(channel_name(name, self.channel_id.as_ref(), self.is_verified, theme, cx));
        };
        let hover = theme.text;
        let link = opens_collaborators("channel", collaborators, cx).min_w_0().truncate();
        Some(div().flex().min_w_0().child(link.hover(move |style| style.text_color(hover)).child(channel_label(
            name,
            self.channel_id.as_ref(),
            cx,
        ))))
    }

    pub fn owner_picture<T: EventEmitter<PageEvent>>(
        &self,
        size: f32,
        theme: &Theme,
        cx: &Context<T>,
    ) -> Option<Stateful<Div>> {
        if let Some(collaborators) = self.collaborators.as_ref().filter(|_| !hides(Part::ChannelPictures, cx)) {
            return Some(
                opens_collaborators("avatar", collaborators, cx).child(collaborators.pictures(size, theme, cx)),
            );
        }
        let image = channel_picture(self.channel_avatar.as_ref(), cx)?;
        let image = (!is_hidden_channel(self.channel_id.as_ref(), cx)).then_some(image);
        Some(channel_link("avatar", self.channel_id.as_ref(), cx).child(avatar(image, size, theme)))
    }

    pub fn up_next(&self) -> UpNext {
        let thumbnail = match &self.thumbnail.image {
            Some(ImageSource::Resource(Resource::Uri(address))) => Some(address.to_string()),
            _ => None,
        };
        UpNext {
            video_id: self.video_id.to_string(),
            title: self.title.to_string(),
            channel: self.channel.as_ref().map(ToString::to_string),
            details: self.details.as_ref().map(ToString::to_string),
            thumbnail,
            seconds: None,
        }
    }
}

impl ShortCard {
    pub fn label(&self, cx: &App) -> SharedString {
        without_handles(&self.title, cx)
    }

    pub fn picture(&self, cx: &App) -> Option<ImageSource> {
        self.thumbnail.picture(&self.link.video_id, Frame::tall_address, cx)
    }

    // There is only the number of views.
    pub fn visible_details(&self, cx: &App) -> Option<&SharedString> {
        self.details.as_ref().filter(|_| !hides_counts(cx))
    }
}

impl ChannelCard {
    fn is_hidden(&self, cx: &App) -> bool {
        is_hidden_channel(Some(&self.id), cx)
    }

    pub fn label(&self, cx: &App) -> SharedString {
        channel_label(&self.name, Some(&self.id), cx)
    }

    pub fn picture(&self, cx: &App) -> Option<&ImageSource> {
        self.avatar.as_ref().filter(|_| !self.is_hidden(cx))
    }

    pub fn visible_details(&self, cx: &App) -> Option<&SharedString> {
        if self.is_hidden(cx) {
            return None;
        }
        if !hides_counts(cx) {
            return self.details.as_ref();
        }
        let find =
            || self.details.as_ref()?.split(DOT).find(|part| part.starts_with('@')).map(|part| part.to_owned().into());
        self.handle.get_or_init(find).as_ref()
    }
}

// Nothing if the user hides those.
pub fn channel_picture<'a>(picture: Option<&'a ImageSource>, cx: &App) -> Option<&'a ImageSource> {
    picture.filter(|_| !hides(Part::ChannelPictures, cx))
}

pub fn hides_counts(cx: &App) -> bool {
    hides(Part::Counts, cx)
}

impl CardView {
    pub fn state(&self) -> Option<&CardState> {
        match self {
            Self::Video(video) => Some(&video.state),
            Self::Short(short) => Some(&short.state),
            Self::Playlist(playlist) => Some(&playlist.state),
            Self::Channel(channel) => Some(&channel.state),
            Self::Game(game) => Some(&game.state),
            Self::Post(post) => Some(&post.state),
        }
    }

    pub fn has_focus(&self, focus: &FocusHandle) -> bool {
        self.state().is_some_and(|state| state.has_focus(focus))
    }

    pub fn is_short(&self) -> bool {
        matches!(self, Self::Short(_))
    }

    pub fn is_trailer(&self) -> bool {
        matches!(self, Self::Video(VideoCard { about: Some(_), .. }))
    }

    // Also for one that looks like a normal video.
    pub fn leads_to_short(&self) -> bool {
        matches!(self, Self::Short(_) | Self::Video(VideoCard { short: Some(_), .. }))
    }

    // Never a channel's own card, which only shows up for someone who looks for it.
    pub fn listed(&self) -> Option<Listed<'_>> {
        Some(match self {
            Self::Video(video) => Listed {
                title: &video.title,
                channel: video.channel.as_deref(),
                channel_id: video.channel_id.as_deref(),
                progress: video.thumbnail.progress,
                is_for_members: video.is_for_members,
                is_live: video.thumbnail.is_live,
                is_upcoming: video.is_upcoming,
                length: video.seconds,
                kind: if video.short.is_some() { ListedKind::Short } else { ListedKind::Video },
                is_music: video.is_music,
                is_from_artist: video.is_from_artist,
                is_podcast: false,
                has_products: video.has_products,
            },
            Self::Short(short) => Listed { title: &short.title, kind: ListedKind::Short, ..Listed::default() },
            Self::Playlist(playlist) => Listed {
                title: &playlist.title,
                channel: playlist.channel.as_deref(),
                channel_id: playlist.channel_id.as_deref(),
                kind: if is_mix(&playlist.id) { ListedKind::Mix } else { ListedKind::Playlist },
                is_music: playlist.is_music,
                is_from_artist: playlist.is_from_artist,
                is_podcast: playlist.is_podcast,
                ..Listed::default()
            },
            Self::Post(post) => Listed {
                title: &post.text.text,
                channel: Some(&post.author),
                channel_id: post.channel_id.as_deref(),
                is_for_members: post.is_for_members(),
                ..Listed::default()
            },
            Self::Channel(_) | Self::Game(_) => return None,
        })
    }

    pub fn subject(&self) -> Subject {
        match self {
            Self::Video(VideoCard { short: Some(link), channel_id, state, .. }) => {
                Subject::Short { link: link.clone(), channel_id: channel_id.clone(), state: state.clone() }
            }
            Self::Video(video) => video.subject(None),
            Self::Short(short) => {
                Subject::Short { link: short.link.clone(), channel_id: None, state: short.state.clone() }
            }
            Self::Playlist(playlist) => Subject::Playlist {
                id: playlist.id.clone(),
                first_video: playlist.first_video.clone(),
                state: playlist.state.clone(),
            },
            Self::Channel(channel) => Subject::Channel(channel.id.clone(), Some(channel.state.clone())),
            Self::Game(game) => Subject::Game(game.page.clone(), game.state.clone()),
            Self::Post(post) => Subject::Post(post.clone()),
        }
    }
}

// The part of every card that reacts to the mouse: a click opens it, a right click its menu.
pub fn card_frame<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    subject: &Subject,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    let (opened, asked) = (subject.clone(), subject.clone());
    div()
        .id(id)
        .group(GROUP)
        .relative()
        .cursor_pointer()
        .map(|frame| match subject.state() {
            Some(state) => frame.track_focus(state.focus(cx)),
            None => frame,
        })
        .when(margin.reach > 0.0, |frame| frame.pr(px(margin.reach)).mr(px(-margin.reach)))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(opened.clicked(cx)))))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Menu(asked.menu(event.position, cx)));
            }),
        )
        .child(
            div()
                .absolute()
                .inset(px(-margin.around))
                .top(px(-margin.top))
                .right(px(margin.reach - margin.end))
                .rounded(px(RADIUS + margin.around))
                .bg(Hsla::from(theme.chip).opacity(0.5))
                .invisible()
                .group_hover(GROUP, |style| style.visible()),
        )
        .children(subject.state().map(|state| focus_ring(state.focus(cx).clone(), theme.text.into(), margin)))
}

// Around the card that the keys are on.
pub fn focus_ring(focus: FocusHandle, color: Hsla, margin: Margin) -> impl IntoElement {
    let ring = move |bounds, (), window: &mut Window, _: &mut App| {
        if focus.is_focused(window) && window.last_input_was_keyboard() {
            let radius = px(RADIUS + margin.around);
            window.paint_quad(outline(bounds, color, BorderStyle::Solid).corner_radii(radius).border_widths(px(2.0)));
        }
    };
    canvas(|_, _, _| (), ring)
        .absolute()
        .inset(px(-margin.around))
        .top(px(-margin.top))
        .right(px(margin.reach - margin.end))
}

// For the end of the line under a card's picture. The text keeps its width, wherever the button ends.
pub fn more_below<T: EventEmitter<PageEvent>>(
    subject: &Subject,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    let over_text = MORE_ROOM + margin.reach - MORE_SIZE;
    more_button(subject, theme, cx).opacity(1.0).mr(px(-margin.reach)).ml(px(over_text))
}

// Belongs inside a `card_frame`, which shows it while the mouse is over the card.
pub fn more_button<T: EventEmitter<PageEvent>>(subject: &Subject, theme: &Theme, cx: &Context<T>) -> Stateful<Div> {
    let subject = subject.clone();
    let (hover, ring) = (theme.chip_hover, theme.text);
    focusable("more", theme)
        .flex()
        .items_center()
        .justify_center()
        .size(px(MORE_SIZE))
        .rounded_full()
        .opacity(0.0)
        .group_hover(GROUP, |style| style.opacity(1.0))
        .focus_visible(move |style| style.opacity(1.0).border_color(ring))
        .hover(move |style| style.bg(hover))
        .child(Icon::More.view(24.0, theme.text))
        .on_click(cx.listener(move |_, event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            // The card can change into something without this button.
            if let Some(state) = subject.state().filter(|_| event.is_keyboard()) {
                window.focus(&state.focus(cx).clone(), cx);
            }
            cx.emit(PageEvent::Menu(subject.menu(event.position(), cx)));
        }))
}

// A card with its text under the picture, as in a grid.
pub fn grid_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    width: f32,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    mixed_card(id, card, true, width, margin, theme, cx)
}

// Like `grid_card`, but a Short is only tall among Shorts.
pub fn mixed_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    is_among_shorts: bool,
    width: f32,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    full_card(id, card, Shape { is_among_shorts, is_compact: false, width, margin }, theme, cx)
}

// With one small line below the title.
pub fn compact_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    width: f32,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    full_card(id, card, Shape { is_among_shorts: false, is_compact: true, width, margin }, theme, cx)
}

struct Shape {
    is_among_shorts: bool,
    is_compact: bool,
    width: f32,
    margin: Margin,
}

fn full_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    Shape { is_among_shorts, is_compact, width, margin }: Shape,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    if let CardView::Post(post) = card {
        return post_tile(id, post, width, margin, theme, cx);
    }
    let subject = card.subject();
    if let Some((state, gone)) = subject.state().and_then(|state| Some((state, state.gone()?))) {
        let aspect = if card.is_short() && is_among_shorts { SHORT_ASPECT } else { VIDEO_ASPECT };
        let gone = gone_card(state, &gone, theme, cx).size_full();
        return div().id(id).flex_none().w(px(width)).h(px(width / aspect)).child(gone);
    }
    let frame = card_frame(id, &subject, margin, theme, cx).w(px(width + margin.reach)).flex_none().flex().flex_col();
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .text_color(theme.text_secondary);
    let more = more_below(&subject, margin, theme, cx).mt(px(-6.0));
    let above_text = px(if is_compact { 8.0 } else { 12.0 });
    let facts = || {
        let line = div().when(is_compact, |line| line.flex().gap_x_2().text_size(px(12.0)).line_height(px(18.0)));
        line.when(!is_compact, |line| line.flex().flex_col()).min_w_0().overflow_hidden()
    };
    match card {
        CardView::Video(video) => {
            let avatar = video.owner_picture(36.0, theme, cx).map(Styled::flex_none);
            let (name, image) = video.look(cx);
            let layer = hover_layer(&video.state, image.as_ref(), cx);
            let picture = video.thumbnail.view_of(image, width, width / VIDEO_ASPECT, theme).children(layer);
            hovering(frame, &video.state, true, cx).child(picture).child(
                div()
                    .flex()
                    .pt(above_text)
                    .children(avatar.map(|avatar| avatar.mr_3()))
                    .child(
                        beside_title(text, &name)
                            .child(title(&name, 16.0, theme))
                            .child(
                                facts().children(video.owner_line(theme, cx)).children(video.details_line(theme, cx)),
                            )
                            .children(badges(&video.badges, theme)),
                    )
                    .child(more),
            )
        }
        CardView::Short(short) => {
            let height = width / if is_among_shorts { SHORT_ASPECT } else { VIDEO_ASPECT };
            frame.child(short.thumbnail.view_of(short.picture(cx), width, height, theme)).child(
                div()
                    .flex()
                    .pt_3()
                    .child(
                        text.children((!short.title.is_empty()).then(|| title(&short.label(cx), 16.0, theme)))
                            .children(
                                short.visible_details(cx).cloned().map(|details| div().truncate().child(details)),
                            ),
                    )
                    .child(more),
            )
        }
        CardView::Playlist(playlist) => {
            // In a line of compact cards every picture starts at the same height.
            let stack = playlist.stack(width, theme, cx).when(is_compact, |stack| stack.mt(px(-STACK_HEIGHT)));
            let text = beside_title(text, &playlist.title);
            let text = text.child(title(&playlist.title, 16.0, theme)).child(playlist.text(facts(), theme, cx));
            frame.child(stack).child(div().flex().pt(above_text).child(text).child(more))
        }
        CardView::Channel(channel) => {
            let picture = (!hides(Part::ChannelPictures, cx)).then(|| avatar(channel.picture(cx), 104.0, theme));
            frame.items_center().gap_1().children(picture).child(
                text.flex_none()
                    .max_w_full()
                    .pt_2()
                    .items_center()
                    .child(
                        channel_name(&channel.label(cx), None, channel.is_verified, theme, cx)
                            .text_size(px(16.0))
                            .text_color(theme.text),
                    )
                    .children(channel.visible_details(cx).cloned().map(|details| div().truncate().child(details))),
            )
        }
        CardView::Game(game) => {
            let details = game.details.clone().filter(|_| !hides_counts(cx));
            let text = text.pt_2().child(title(&game.name, 16.0, theme));
            let text = text.children(details.map(|details| div().truncate().child(details)));
            frame.child(game.view(width, theme)).child(text)
        }
        CardView::Post(_) => frame,
    }
}

// A card with its text beside the picture, as in search results.
pub fn row_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    picture_width: f32,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    row_card_with(id, card, None, picture_width, margin, theme, cx)
}

// `below` goes under the text of a video, or beside that of a channel.
pub fn row_card_with<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    below: Option<Div>,
    picture_width: f32,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    if let CardView::Post(post) = card {
        return post_card(id, post, POST_WIDTH, theme, cx);
    }
    let subject = card.subject();
    if let Some((state, gone)) = subject.state().and_then(|state| Some((state, state.gone()?))) {
        let gone = gone_card(state, &gone, theme, cx).w(px(picture_width)).h(px(picture_width / VIDEO_ASPECT));
        return div().id(id).flex().child(gone);
    }
    let frame = card_frame(id, &subject, margin, theme, cx).flex().gap_4();
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .text_size(px(12.0))
        .line_height(px(LINE))
        .text_color(theme.text_secondary);
    let picture_height = picture_width / VIDEO_ASPECT;
    let line = |text: &SharedString| div().truncate().child(text.clone());
    // Line breaks in the text get past the clamp.
    let snippet = |text: &SharedString| {
        div().max_h(px(2.0 * LINE)).overflow_hidden().line_clamp(2).text_ellipsis().child(without_handles(text, cx))
    };
    let row = match card {
        CardView::Video(video) => {
            let (name, image) = video.look(cx);
            let layer = hover_layer(&video.state, image.as_ref(), cx);
            let picture = video.thumbnail.view_of(image, picture_width, picture_height, theme).children(layer);
            hovering(frame, &video.state, true, cx).child(picture).child(
                beside_title(text, &name)
                    .child(title(&name, 18.0, theme))
                    .children(video.details_line(theme, cx))
                    .children(video.owner_line(theme, cx).map(|owner| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_3()
                            .children(video.owner_picture(24.0, theme, cx))
                            .child(owner)
                    }))
                    .children(video.snippet.as_ref().map(snippet))
                    .children(badges(&video.badges, theme))
                    .children(below),
            )
        }
        CardView::Short(short) => frame
            .child(short.thumbnail.view_of(short.picture(cx), picture_width, picture_height, theme))
            .child(text.child(title(&short.label(cx), 18.0, theme)).children(short.visible_details(cx).map(line))),
        CardView::Playlist(playlist) => frame.child(playlist.stack(picture_width, theme, cx)).child(playlist.text(
            text.pt_2().child(title(&playlist.title, 18.0, theme)),
            theme,
            cx,
        )),
        CardView::Channel(channel) => frame
            .items_center()
            .when(!hides(Part::ChannelPictures, cx), |frame| {
                let picture = avatar(channel.picture(cx), 136.0, theme);
                frame.child(div().flex().flex_none().justify_center().w(px(picture_width)).child(picture))
            })
            .child(
                text.child(
                    channel_name(&channel.label(cx), None, channel.is_verified, theme, cx)
                        .text_size(px(18.0))
                        .line_height(px(26.0))
                        .text_color(theme.text),
                )
                .children(channel.visible_details(cx).map(line))
                .children(channel.snippet.as_ref().filter(|_| !channel.is_hidden(cx)).map(|text| snippet(text).pt_2())),
            )
            .children(below),
        CardView::Game(game) => {
            let picture = div().flex().flex_none().justify_center().w(px(picture_width));
            let details = game.details.as_ref().filter(|_| !hides_counts(cx));
            frame
                .child(picture.child(game.view(picture_width / 2.0, theme)))
                .child(text.child(title(&game.name, 18.0, theme)).children(details.map(line)))
        }
        CardView::Post(_) => frame,
    };
    row.child(more_button(&subject, theme, cx))
}

// Everything below a title starts on the side that the title is read from.
pub fn beside_title(text: Div, title: &str) -> Div {
    if is_right_to_left(title) { text.items_end() } else { text }
}

fn title(text: &SharedString, size: f32, theme: &Theme) -> Div {
    div()
        .w_full()
        .line_clamp(2)
        .text_ellipsis()
        .text_size(px(size))
        .line_height(px(size + if size > 16.0 { 8.0 } else { 6.0 }))
        .when(size <= 16.0, |title| title.font_weight(FontWeight::MEDIUM).pb(px(2.0)))
        .text_color(theme.text)
        .child(text.clone())
}

fn badges(badges: &[SharedString], theme: &Theme) -> Option<Div> {
    (!badges.is_empty()).then(|| {
        div().flex().flex_wrap().gap_1().pt_2().text_size(px(12.0)).line_height(px(18.0)).children(badges.iter().map(
            |badge| div().px_1().rounded(px(4.0)).bg(theme.chip).font_weight(FontWeight::MEDIUM).child(badge.clone()),
        ))
    })
}

pub fn channel_link<T: EventEmitter<PageEvent>>(
    id: &'static str,
    channel_id: Option<&SharedString>,
    cx: &Context<T>,
) -> Stateful<Div> {
    div().id(id).when_some(channel_id.cloned(), |link, id| {
        link.on_click(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Go(Place::channel(id.to_string())));
        }))
    })
}

pub fn channel_name<T: EventEmitter<PageEvent>>(
    name: &SharedString,
    channel_id: Option<&SharedString>,
    is_verified: bool,
    theme: &Theme,
    cx: &Context<T>,
) -> Div {
    let hover = theme.text;
    let link = channel_link("channel", channel_id, cx)
        .flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .when(channel_id.is_some(), |link| link.hover(move |style| style.text_color(hover)))
        .child(div().truncate().child(channel_label(name, channel_id, cx)))
        .when(is_verified, |link| link.child(Icon::Verified.view(12.0, theme.text_secondary)));
    div().flex().min_w_0().child(link)
}

impl PlaylistCard {
    pub fn stack(&self, width: f32, theme: &Theme, cx: &App) -> Div {
        let is_dark = theme.background.r < 0.5;
        let color = self.stack_colors.map(|[light, dark]| Hsla::from(if is_dark { dark } else { light }));
        let (far, near) = match color {
            Some(color) => (color.opacity(0.5), color),
            None => (theme.chip.into(), theme.chip_hover.into()),
        };
        let height = if self.is_square { width } else { width / VIDEO_ASPECT };
        let edge = |inset: f32, top: f32| {
            div().absolute().top(px(top)).left(px(inset)).right(px(inset)).h(px(3.0)).rounded_t(px(3.0))
        };
        div()
            .relative()
            .flex_none()
            .pt(px(STACK_HEIGHT))
            .child(edge(20.0, 0.0).bg(far))
            .child(edge(10.0, 4.0).bg(near))
            .child(self.thumbnail.view(width, height, theme, cx))
    }

    fn text<T: EventEmitter<PageEvent>>(&self, text: Div, theme: &Theme, cx: &Context<T>) -> Div {
        let label = word(if self.is_podcast { Word::FullPodcast } else { Word::FullPlaylist }, cx);
        let page = (!is_mix(&self.id)).then(|| div().flex().child(div().font_weight(FontWeight::MEDIUM).child(label)));
        text.children(self.channel.as_ref().map(|name| channel_name(name, self.channel_id.as_ref(), false, theme, cx)))
            .children(self.details.clone().map(|details| div().truncate().child(details)))
            .children(page)
    }
}

impl Thumbnail {
    pub fn of(image: Option<ImageSource>) -> Self {
        Self { image, ..Self::default() }
    }

    // A video's title and picture, which an extension can replace.
    pub fn look(&self, video_id: &str, title: &SharedString, cx: &App) -> (SharedString, Option<ImageSource>) {
        let branded = cx.global::<Extensions>().branding(video_id, title, cx);
        let new_title = branded.as_ref().and_then(|new| new.title.clone());
        let image = branded.and_then(|new| new.picture(self.is_live, cx.global::<Extensions>().tidy()));
        self.is_replaced.set(image.is_some());
        let image = image.or_else(|| self.picture(video_id, Frame::address, cx));
        (without_handles(new_title.as_ref().unwrap_or(title), cx), image)
    }

    // Not every video has the frames that can take its picture's place.
    pub fn original(&self) -> Option<ImageSource> {
        self.image.clone().filter(|_| self.is_replaced.get() || self.frame.borrow().is_some())
    }

    // The image, or a frame of the video if the user wants those. `address` is where that would be.
    fn picture(&self, video_id: &str, address: fn(Frame, &str) -> String, cx: &App) -> Option<ImageSource> {
        if hides(Part::Thumbnails, cx) {
            return None;
        }
        let Some(frame) = cx.global::<Extensions>().tidy().frame.filter(|_| !self.is_live) else {
            return self.image.clone();
        };
        let mut known = self.frame.borrow_mut();
        if known.as_ref().is_none_or(|(known, _)| *known != frame) {
            *known = Some((frame, address(frame, video_id).into()));
        }
        known.as_ref().map(|(_, picture)| picture.clone())
    }

    pub fn view(&self, width: f32, height: f32, theme: &Theme, cx: &App) -> Div {
        self.view_of(self.image.clone().filter(|_| !hides(Part::Thumbnails, cx)), width, height, theme)
    }

    pub fn view_of(&self, image: Option<ImageSource>, width: f32, height: f32, theme: &Theme) -> Div {
        let (radius, inset) = if width < LARGE { (SMALL_RADIUS, 4.0) } else { (RADIUS, 8.0) };
        let backdrop = self.backdrop.filter(|_| width > height);
        let fill = move |source: ImageSource| {
            if backdrop.is_some() {
                return img(source).size_full().aspect_ratio(width / height).object_fit(ObjectFit::Contain);
            }
            // Without a ratio, GPUI lays the picture out in its own, past the frame.
            img(source).size_full().aspect_ratio(width / height).rounded(px(radius)).object_fit(ObjectFit::Cover)
        };
        let original = self.original();
        let picture = image.map(|source| {
            let picture = fill(source);
            match original {
                Some(original) => picture.with_fallback(move || fill(original.clone()).into_any_element()),
                None => picture,
            }
        });
        let badge = self.badge.clone().map(|text| {
            let background = if self.is_live { rgb(BRAND).into() } else { black(0.6) };
            div()
                .absolute()
                .right(px(inset))
                .bottom(px(inset))
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(background)
                .text_color(white(1.0))
                .text_size(px(12.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .children(self.badge_icon.map(|icon| icon.view(12.0, white(1.0))))
                .child(text)
        });
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(radius))
            .bg(backdrop.unwrap_or(theme.chip))
            .children(picture)
            .children(badge)
            .children(self.progress.map(|progress| progress_bar(progress, radius)))
    }
}

// Each part is as tall as the thumbnail's corners are round and only coloured at the bottom, because
// GPUI can't clip to a rounded corner.
pub fn progress_bar(progress: f32, radius: f32) -> Div {
    let line = |color: Hsla| {
        let edge = 1.0 - PROGRESS_HEIGHT / (2.0 * radius);
        div().absolute().left_0().bottom_0().h(px(2.0 * radius)).rounded_bl(px(radius)).bg(linear_gradient(
            180.0,
            linear_color_stop(color.opacity(0.0), edge),
            linear_color_stop(color, edge + 0.001),
        ))
    };
    div()
        .absolute()
        .inset_0()
        .child(line(white(0.3)).w_full().rounded_br(px(radius)))
        .child(line(rgb(BRAND).into()).w(relative(progress)).when(progress > 0.97, |line| line.rounded_br(px(radius))))
}

pub fn avatar(source: Option<&ImageSource>, size: f32, theme: &Theme) -> Div {
    div().size(px(size)).flex_none().rounded_full().bg(theme.chip).children(
        source
            .cloned()
            .map(|source| img(source).size_full().aspect_square().rounded_full().object_fit(ObjectFit::Cover)),
    )
}

pub fn spinner(theme: &Theme) -> impl IntoElement + use<> {
    Icon::Spinner.view(32.0, theme.text_secondary).with_animation(
        "spinner",
        Animation::new(Duration::from_millis(900)).repeat(),
        |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
    )
}

pub fn failure<T: 'static>(
    message: impl Into<SharedString>,
    theme: &Theme,
    cx: &Context<T>,
    retry: fn(&mut T, &mut Context<T>),
) -> Div {
    prompt(message, "Try again", theme, cx, retry)
}

// For when page after page had nothing but hidden videos.
pub fn pause<T: 'static>(theme: &Theme, cx: &Context<T>, go_on: fn(&mut T, &mut Context<T>)) -> Div {
    prompt("Tidy up hid all the videos that just loaded.", word(Word::ShowMore, cx), theme, cx, go_on)
}

fn prompt<T: 'static>(
    message: impl Into<SharedString>,
    button: impl Into<SharedString>,
    theme: &Theme,
    cx: &Context<T>,
    act: fn(&mut T, &mut Context<T>),
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .text_size(px(14.0))
        .text_color(theme.text_secondary)
        .child(message.into())
        .child(
            pill("retry", theme)
                .text_color(theme.text)
                .child(button.into())
                .on_click(cx.listener(move |this, _, _, cx| act(this, cx))),
        )
}

pub fn all_hidden(theme: &Theme) -> Div {
    let text = "Tidy up hides everything here. You can change that in Settings.";
    notice("No videos to show".into(), Some(text.into()), theme)
}

pub fn notice(title: SharedString, text: Option<SharedString>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .text_center()
        .child(div().text_size(px(24.0)).line_height(px(32.0)).child(title))
        .children(text.map(|text| div().text_size(px(14.0)).text_color(theme.text_secondary).child(text)))
}
