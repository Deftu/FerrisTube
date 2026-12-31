mod body;
mod buttons;
mod pictures;
mod poll;
mod tile;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ferristube_backend::Translation;
use ferristube_innertube::{Attachment, LikeStatus, MemberBadge, Post, PostActions, PostLink, ReportForm, RichText};
use gpui::{App, ImageSource, Pixels, Point, SharedString, TextSpot};

pub use self::body::{POST_GAP, POST_WIDTH, post_card};
use self::pictures::Pictures;
use self::poll::PollView;
pub use self::tile::{TILE_HEIGHT, TILE_WIDTH, post_tile};
use crate::card_state::CardState;
use crate::cards::CardView;
use crate::context_menu::ContextMenu;
use crate::find::{Texts, tell_card};
use crate::motion::Pop;
use crate::navigation::Place;
use crate::share_dialog::Shared;
use crate::streamer::{channel_label, is_hidden_channel, without_handles};

const PADDING: f32 = 16.0;
const RADIUS: f32 = 12.0;

// A post with everything a frame needs, and what this person has done to it.
pub struct PostCard {
    pub link: PostLink,
    pub author: SharedString,
    pub channel_id: Option<SharedString>,
    pub text: RichText,
    pub translation: Option<RefCell<Translation>>,
    pub actions: PostActions,
    pub report: Option<ReportForm>,
    pub state: Rc<CardState>,
    pub rating: Cell<LikeStatus>,
    // While a change is on its way to YouTube.
    pub is_busy: Cell<bool>,
    pub pop: RefCell<Pop>,
    pub poll: Option<PollView>,
    avatar: Option<ImageSource>,
    is_verified: bool,
    member: Option<MemberBadge>,
    audience: Option<SharedString>,
    published: Option<SharedString>,
    plain: SharedString,
    pictures: Option<Pictures>,
    attached: Option<CardView>,
    shared: Option<Rc<PostCard>>,
    likes: Option<SharedString>,
    comments: Option<SharedString>,
    is_unfolded: Cell<bool>,
    is_long: Cell<bool>,
}

#[derive(Clone, Copy)]
pub enum PostDeed {
    Rate(LikeStatus),
    // For the choice at that place.
    Vote(usize),
    Translate,
}

impl From<Post> for PostCard {
    fn from(post: Post) -> Self {
        let (mut pictures, mut attached, mut poll) = (None, None, None);
        match post.attachment {
            Some(Attachment::Pictures(found)) => pictures = Some(Pictures::new(found)),
            Some(Attachment::Video(video)) => attached = Some(CardView::Video((*video).into())),
            Some(Attachment::Playlist(playlist)) => attached = Some(CardView::Playlist((*playlist).into())),
            Some(Attachment::Poll(found)) => poll = Some(PollView::new(found)),
            None => {}
        }
        Self {
            link: post.link,
            author: post.author.into(),
            channel_id: post.channel_id.map(Into::into),
            plain: SharedString::from(post.text.text.clone()),
            text: post.text,
            translation: post.translate.map(|offer| RefCell::new(offer.into())),
            actions: post.actions,
            report: post.report,
            state: Rc::default(),
            rating: Cell::new(post.rating),
            is_busy: Cell::default(),
            pop: RefCell::default(),
            poll,
            avatar: post.avatar.map(Into::into),
            is_verified: post.is_verified,
            member: post.member,
            audience: post.audience.map(Into::into),
            published: post.published.map(Into::into),
            pictures,
            attached,
            shared: post.shared.map(|post| Rc::new((*post).into())),
            likes: post.likes.map(Into::into),
            comments: post.comments.map(Into::into),
            is_unfolded: Cell::default(),
            is_long: Cell::default(),
        }
    }
}

impl PostCard {
    // As others may see them.
    pub fn author_label(&self, cx: &App) -> SharedString {
        channel_label(&self.author, self.channel_id.as_ref(), cx)
    }

    pub fn author_picture(&self, cx: &App) -> Option<&ImageSource> {
        self.avatar.as_ref().filter(|_| !is_hidden_channel(self.channel_id.as_ref(), cx))
    }

    pub fn place(&self) -> Place {
        Place::Post(self.link.clone())
    }

    pub fn shared(&self) -> Shared {
        Shared::link(self.link.url())
    }

    // The original, or the translation.
    fn shown_text(&self) -> RichText {
        let translation = self.translation.as_ref().and_then(|translation| translation.borrow().shown().cloned());
        translation.unwrap_or_else(|| self.text.clone())
    }

    pub fn is_for_members(&self) -> bool {
        self.audience.is_some()
    }

    pub fn menu(&self, position: Point<Pixels>) -> ContextMenu {
        let menu = ContextMenu::link(position, self.link.url());
        let menu = if self.plain.is_empty() { menu } else { menu.with_text(self.plain.to_string()) };
        menu.with_report(self.report.clone())
    }

    pub fn tell(&self, spot: TextSpot, texts: &mut Texts, cx: &App) {
        texts.add_at(spot, &self.author_label(cx));
        texts.add_at(spot, &without_handles(&self.shown_text().text.into(), cx));
        if let Some(card) = &self.attached {
            tell_card(card, spot, texts, cx);
        }
        if let Some(shared) = &self.shared {
            shared.tell(spot, texts, cx);
        }
    }

    pub fn unfold(&self) {
        self.is_unfolded.set(true);
    }
}
