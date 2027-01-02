use ferristube_innertube::{DismissalKind, EditFailure, LikeStatus, Target};
use ferristube_links_sys::{CAN_SHARE, share};
use ferristube_text as text;
use gpui::{ClipboardItem, Context, SharedString};

use super::short::{Short, ShortEvent};
use crate::account::Deed;
use crate::destination::{Destination, PageEvent};
use crate::rating::rate;

impl Short {
    pub(super) fn needs(deed: Deed, cx: &mut Context<Self>) {
        cx.emit(ShortEvent::Page(PageEvent::Needs(deed)));
    }

    pub(super) fn go(to: Destination, cx: &mut Context<Self>) {
        cx.emit(ShortEvent::Page(PageEvent::Go(to)));
    }

    pub(super) fn follow(&mut self, target: &Target, cx: &mut Context<Self>) {
        match target {
            // A time in the description or a comment.
            Target::Video { video_id, start } if *video_id == self.link.video_id => self.seek(*start, cx),
            _ => Self::go(Destination::of(target), cx),
        }
    }

    pub(super) fn rate(&mut self, wanted: LikeStatus, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return Self::needs(if wanted == LikeStatus::Liked { Deed::Like } else { Deed::Dislike }, cx);
        };
        let Some(about) = &mut self.about else { return };
        let after = if about.like_status == wanted { LikeStatus::None } else { wanted };
        about.like_status = after;
        if after == LikeStatus::Liked {
            about.pop.start();
        }
        let clicks = about.ratings.clone();
        let sent = rate(&clicks, &self.backend, who, self.id.clone(), after, cx);
        self.count_your_dislike();
        cx.spawn(async move |this, cx| {
            let Some(rated) = sent.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(about) = this.about.as_mut().filter(|about| about.ratings.is(&clicks)) {
                    about.like_status = rated.value;
                    this.count_your_dislike();
                }
                if let Some(trouble) = rated.trouble {
                    this.say(trouble, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn address(&self, site: &str) -> String {
        format!("https://{site}/shorts/{}", self.link.video_id)
    }

    pub(super) fn share(&mut self, cx: &mut Context<Self>) {
        let address = self.address("youtube.com");
        if !CAN_SHARE {
            cx.write_to_clipboard(ClipboardItem::new_string(address));
            return self.say(text::common::LINK_COPIED.get(), cx);
        }
        let title = self.about.as_ref().map(|about| about.texts.plain_title.clone());
        if let Err(error) = share(title.as_deref(), &address) {
            log::warn!("sharing: {error:#}");
            self.say(text::shorts::SHARE_FAILED.get(), cx);
        }
    }

    // The website asks for the reason.
    pub(super) fn report(&mut self, cx: &mut Context<Self>) {
        self.set_playing(false, cx);
        Self::go(Destination::Outside(self.address("www.youtube.com")), cx);
    }

    // The page moves on to the next Short once YouTube knows.
    pub(super) fn dismiss(&mut self, kind: DismissalKind, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return Self::needs(Deed::Dismiss, cx) };
        let dismissals = self.about.iter().flat_map(|about| &about.dismissals);
        let Some(dismissal) = dismissals.into_iter().find(|dismissal| dismissal.kind == kind).cloned() else { return };
        let (youtube, token) = (self.backend.youtube.clone(), dismissal.token);
        let sent = self.backend.run(async move { Ok(youtube.send_feedback(&who, &[token]).await) });
        let done = dismissal.done.map_or_else(|| text::shorts::REMOVED.get().into(), SharedString::from);
        cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| match result {
                Ok(_) => {
                    this.say(done, cx);
                    cx.emit(ShortEvent::Dismissed);
                }
                Err(failure) => {
                    log::warn!("a Short wasn't removed: {failure}");
                    let text = match failure {
                        EditFailure::Refused(_) => text::phone::NOT_SAVED,
                        EditFailure::Unclear(_) => text::phone::NO_ANSWER,
                    };
                    this.say(text.get(), cx);
                }
            });
        })
        .detach();
    }
}
