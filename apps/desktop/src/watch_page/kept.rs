use std::mem::replace;

use gpui::prelude::*;
use gpui::{App, Context, Entity, SharedString, Subscription, point, px};

use super::context::ContextPanel;
use super::details::Details;
use super::related::RelatedView;
use super::saved::Origin;
use super::{GAP, TOP_BAR, WatchPage};
use crate::comments_view::{CommentsEvent, CommentsView};
use crate::discord::Shareable;
use crate::navigation::PageEvent;
use crate::shelf::{Filling, HasShelf};
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};

pub(super) struct Parts {
    pub comments: Entity<CommentsView>,
    pub related: Entity<RelatedView>,
    pub context: Entity<ContextPanel>,
    pub subscribe: Entity<SubscribeButton>,
    pub subscriptions: [Subscription; 4],
}

// What was on the page of a video, for whoever comes back to it.
pub(super) struct Kept {
    video_id: SharedString,
    playlist: Option<String>,
    parts: Parts,
    details: Details,
    owner: Option<(SharedString, SharedString)>,
    shareable: Option<Shareable>,
    is_description_open: bool,
}

impl HasShelf for WatchPage {
    fn filling(&self, cx: &App) -> Filling {
        self.kept.filling(|kept| !kept.parts.comments.read(cx).has_draft(cx))
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.kept.drop_page(used);
    }
}

impl Parts {
    pub fn new(cx: &mut Context<WatchPage>) -> Self {
        let comments = cx.new(CommentsView::new);
        let related = cx.new(RelatedView::new);
        let context = cx.new(ContextPanel::new);
        let subscribe = cx.new(SubscribeButton::new);
        let subscriptions = [
            cx.subscribe(&comments, |this, _, event, cx| match event {
                CommentsEvent::Open(target) => this.follow(target, cx),
                CommentsEvent::Notice(text) => cx.emit(PageEvent::Notice(text.clone())),
                CommentsEvent::Menu(menu) => cx.emit(PageEvent::Menu(menu.clone())),
                CommentsEvent::SignIn => cx.emit(PageEvent::SignIn),
                CommentsEvent::Reveal(top) => {
                    let offset = this.scroll.offset();
                    this.scroll.set_offset(point(offset.x, offset.y - *top + px(TOP_BAR + GAP)));
                    cx.notify();
                }
            }),
            cx.subscribe(&related, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&context, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&subscribe, |this, _, event, cx| match event {
                SubscribeEvent::Page(event) => cx.emit(event.clone()),
                SubscribeEvent::Changed { channel, is_subscribed } => {
                    this.show_subscription(channel, *is_subscribed, cx);
                }
            }),
        ];
        Self { comments, related, context, subscribe, subscriptions }
    }
}

impl WatchPage {
    // Goes before another video takes the page.
    pub(super) fn keep(&mut self, cx: &mut Context<Self>) {
        let can_keep = self.origin == Origin::YouTube && self.comment_load.is_none() && !self.is_outdated;
        let Some(details) = self.details.take_if(|_| can_keep) else { return };
        let parts = self.change_parts(Parts::new(cx));
        let kept = Kept {
            video_id: self.video_id.clone(),
            playlist: self.playlist_id.clone(),
            parts,
            details,
            owner: self.owner.take(),
            shareable: self.shareable.take(),
            is_description_open: self.is_description_open,
        };
        self.kept.take(|other| other.video_id == kept.video_id && other.playlist == kept.playlist);
        self.kept.push(kept);
    }

    // Opens a video with everything that was on its page. Returns false if that isn't there any more.
    pub fn come_back(&mut self, video_id: &str, playlist: Option<&String>, cx: &mut Context<Self>) -> bool {
        self.keep(cx);
        let is_it = |kept: &Kept| *kept.video_id == *video_id && kept.playlist.as_ref() == playlist;
        let Some(kept) = self.kept.take(is_it) else { return false };
        // YouTube still has to say what plays next, what the chat is, and what else may have changed.
        self.open(video_id.to_owned(), playlist.cloned(), cx);
        self.change_parts(kept.parts);
        self.details = Some(kept.details);
        self.owner = kept.owner;
        self.shareable = kept.shareable;
        self.is_description_open = kept.is_description_open;
        self.is_back = true;
        cx.notify();
        true
    }

    // For when it's someone else's, or in another language, also what is on the page now.
    pub fn forget_kept(&mut self) {
        self.kept.clear();
        self.is_outdated = true;
    }

    fn change_parts(&mut self, new: Parts) -> Parts {
        let Parts { comments, related, context, subscribe, subscriptions } = new;
        Parts {
            comments: replace(&mut self.comments, comments),
            related: replace(&mut self.related, related),
            context: replace(&mut self.context, context),
            subscribe: replace(&mut self.subscribe, subscribe),
            subscriptions: replace(&mut self._parts, subscriptions),
        }
    }
}
