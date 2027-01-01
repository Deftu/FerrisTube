use ferristube_backend::{Word, word};
use ferristube_innertube::{EditFailure, LikeStatus, SubscribeAction, Target};
use ferristube_tidy::Part;
use gpui::Context;

use super::short_view::{ShortEvent, ShortView};
use crate::browser::open_in_browser;
use crate::context_menu::Action;
use crate::extensions::{Extensions, hides};
use crate::library::{Subscribed, Subscriptions, on_rating};
use crate::navigation::{PageEvent, Place};
use crate::share_dialog::Shared;
use crate::watch_page::rating;

const SITE: &str = "https://www.youtube.com";

impl ShortView {
    pub(super) fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    pub(super) fn go(&self, place: Place, cx: &mut Context<Self>) {
        cx.emit(ShortEvent::Page(PageEvent::Go(place)));
    }

    pub fn follow(&mut self, target: &Target, cx: &mut Context<Self>) {
        match (Place::of(target), target) {
            (Some(Place::Video { video_id, start, .. }), _) if video_id == self.link.video_id => self.seek(start, cx),
            (Some(place), _) => self.go(place, cx),
            (None, Target::Web(url)) => open_in_browser(url, cx),
            (None, _) => {}
        }
    }

    pub(super) fn toggle_like(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            self.tell("Sign in to like this Short.", cx);
            return;
        };
        let Some(about) = &mut self.about else { return };
        let after = if about.like_status == LikeStatus::Liked { LikeStatus::None } else { LikeStatus::Liked };
        about.like_status = after;
        if after == LikeStatus::Liked {
            about.pop.start();
        }
        let clicks = about.ratings.clone();
        let (backend, video_id) = (self.backend.clone(), self.link.video_id.clone());
        let mut turn = clicks.take_turn();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let sent = backend.run({
                let (youtube, video_id) = (backend.youtube.clone(), video_id.clone());
                async move { Ok(youtube.rate(&who, &video_id, after).await) }
            });
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            cx.update(on_rating);
            // A later click says itself how it went.
            let Some(settled) = clicks.settle(result.is_ok().then_some(after)) else { return };
            // The Short may be gone by now.
            if settled.has_changed {
                cx.update(|cx| cx.global::<Extensions>().rated(&video_id, rating(settled.value)));
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(about) = this.about.as_mut().filter(|about| about.ratings.is(&clicks)) {
                    about.like_status = settled.value;
                }
                if let Err(failure) = result {
                    log::warn!("the like wasn't saved: {failure}");
                    let notice = match failure {
                        EditFailure::Refused(_) => "Your like wasn't saved. Try again.",
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether your like was saved."
                        }
                    };
                    this.tell(notice, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn toggle_subscription(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            self.tell(word(Word::SignInToSubscribe, cx), cx);
            return;
        };
        let Some(about) = &mut self.about else { return };
        let is_wanted = !about.is_subscribed;
        about.is_subscribed = is_wanted;
        let action = if is_wanted { SubscribeAction::Subscribe } else { SubscribeAction::Unsubscribe };
        let (clicks, channel) = (about.subscriptions.clone(), about.channel_id.clone());
        let (mut turn, backend) = (clicks.take_turn(), self.backend.clone());
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let sent = backend.run({
                let (youtube, channel) = (backend.youtube.clone(), channel.clone());
                async move { Ok(youtube.change_subscription(&who, &channel, action).await) }
            });
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            cx.update(|cx| Subscriptions::report(channel, is_wanted, &result, cx));
            let Some(settled) = clicks.settle(result.is_ok().then_some(is_wanted)) else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(about) = this.about.as_mut().filter(|about| about.subscriptions.is(&clicks)) {
                    about.is_subscribed = settled.value;
                }
                if let Err(failure) = result {
                    log::warn!("the subscription wasn't changed: {failure}");
                    let notice = match failure {
                        EditFailure::Refused(_) => "Your subscription wasn't changed. Try again.",
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether your subscription was changed."
                        }
                    };
                    this.tell(notice, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // Also after a change from another place.
    pub(super) fn on_subscribed(&mut self, news: &Subscribed, cx: &mut Context<Self>) {
        let about = self.about.as_mut().filter(|about| about.channel_id == news.channel);
        let Some((about, is_subscribed)) = about.zip(news.is_subscribed) else { return };
        about.subscriptions.learn(is_subscribed);
        if !about.subscriptions.is_waiting() {
            about.is_subscribed = is_subscribed;
            cx.notify();
        }
    }

    pub(super) fn share(&mut self, cx: &mut Context<Self>) {
        let shared = Shared::short(&self.link.video_id);
        cx.emit(ShortEvent::Page(PageEvent::Act(Action::Share(shared))));
    }

    // Making a Short needs the website.
    pub(super) fn remix(&mut self, cx: &mut Context<Self>) {
        self.set_playing(false, cx);
        open_in_browser(&self.page_url(), cx);
    }

    pub(super) fn page_url(&self) -> String {
        format!("{SITE}/shorts/{}", self.link.video_id)
    }

    pub(super) fn has_comments_button(cx: &Context<Self>) -> bool {
        !hides(Part::Comments, cx)
    }
}
