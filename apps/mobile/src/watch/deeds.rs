use std::rc::Rc;

use ferristube_innertube::{EditFailure, LikeStatus, SaveOption, SubscribeAction};
use ferristube_ui::icons::Icon;
use gpui::{App, Context, SharedString, Window};

use super::{Watch, WatchEvent};
use crate::account::Deed;
use crate::sheet::{Entry, Menu};

// What changes something in the person's account. The page shows it at once, and takes it back if YouTube refuses.
impl Watch {
    pub(super) fn rate(&mut self, wanted: LikeStatus, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            let deed = if wanted == LikeStatus::Liked { Deed::Like } else { Deed::Dislike };
            return cx.emit(WatchEvent::Needs(deed));
        };
        let (Some(details), Some(video)) = (&mut self.details, &self.video) else { return };
        let after = if details.like_status == wanted { LikeStatus::None } else { wanted };
        details.like_status = after;
        let clicks = details.ratings.clone();
        let (backend, id) = (self.backend.clone(), video.id.clone());
        self.count_your_dislike();
        let mut turn = clicks.take_turn();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent = backend.run(async move { Ok(youtube.rate(&who, &id, after).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                // A later tap says itself how it went.
                let Some(settled) = clicks.settle(result.is_ok().then_some(after)) else { return };
                if let Some(details) = this.details.as_mut().filter(|details| details.ratings.is(&clicks)) {
                    details.like_status = settled.value;
                    this.count_your_dislike();
                }
                if let Err(failure) = result {
                    log::warn!("the rating wasn't saved: {failure}");
                    let text = match failure {
                        EditFailure::Refused(_) => "Your rating wasn't saved. Try again.",
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether your rating was saved."
                        }
                    };
                    cx.emit(WatchEvent::Say(text.into()));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn subscribe(&mut self, cx: &mut Context<Self>) {
        if !self.backend.youtube.account().is_signed_in() {
            return cx.emit(WatchEvent::Needs(Deed::Subscribe));
        }
        let Some(details) = &self.details else { return };
        match details.creators.as_slice() {
            [] => {}
            [creator] if creator.is_subscribed => {
                let act = self.changing(creator.id.clone(), false, cx);
                let title = Some(format!("Unsubscribe from {}?", creator.name).into());
                let entries = vec![Entry::new(Icon::Unsubscribe, "Unsubscribe", act)];
                cx.emit(WatchEvent::Menu(Menu { title, entries, ..Menu::default() }));
            }
            [creator] => {
                let id = creator.id.clone();
                self.change_subscription(id, true, cx);
            }
            several => {
                let entries = several.iter().map(|creator| {
                    let act = self.changing(creator.id.clone(), !creator.is_subscribed, cx);
                    let entry = Entry::person(creator.name.clone(), creator.avatar.clone(), act);
                    entry.set_to(if creator.is_subscribed { "Unsubscribe" } else { "Subscribe" })
                });
                let entries = entries.collect();
                cx.emit(WatchEvent::Menu(Menu { title: Some("Channels".into()), entries, ..Menu::default() }));
            }
        }
    }

    fn changing(
        &self,
        channel: String,
        is_wanted: bool,
        cx: &Context<Self>,
    ) -> Rc<impl Fn(&mut Window, &mut App) + use<>> {
        let this = cx.weak_entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.change_subscription(channel.clone(), is_wanted, cx));
        })
    }

    fn show_subscription(&mut self, channel: &str, is_subscribed: bool, is_busy: bool) {
        let creators = self.details.iter_mut().flat_map(|details| &mut details.creators);
        for creator in creators.filter(|creator| creator.id == channel) {
            creator.is_subscribed = is_subscribed;
            creator.is_busy = is_busy;
        }
    }

    fn change_subscription(&mut self, channel: String, is_wanted: bool, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        let mut creators = self.details.iter().flat_map(|details| &details.creators);
        if !creators.any(|creator| creator.id == channel && !creator.is_busy) {
            return;
        }
        self.show_subscription(&channel, is_wanted, true);
        let (youtube, id) = (self.backend.youtube.clone(), channel.clone());
        let action = if is_wanted { SubscribeAction::Subscribe } else { SubscribeAction::Unsubscribe };
        let sent = self.backend.run(async move { Ok(youtube.change_subscription(&who, &id, action).await) });
        cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                this.show_subscription(&channel, is_wanted == result.is_ok(), false);
                if let Err(failure) = result {
                    log::warn!("the subscription wasn't changed: {failure}");
                    let text = match failure {
                        EditFailure::Refused(_) => "Your subscription wasn't changed. Try again.",
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether your subscription was changed."
                        }
                    };
                    cx.emit(WatchEvent::Say(text.into()));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // Asks which playlist. Also for a video in a list.
    pub fn save(&mut self, video: SharedString, cx: &mut Context<Self>) {
        if !self.backend.youtube.account().is_signed_in() {
            return cx.emit(WatchEvent::Needs(Deed::Save));
        }
        let (youtube, id) = (self.backend.youtube.clone(), video.clone());
        let options = self.backend.run(async move { youtube.save_options(&id).await });
        self.saving = Some(cx.spawn(async move |this, cx| {
            let options = options.await;
            let _ = this.update(cx, |this, cx| match options {
                Ok(options) if options.is_empty() => {
                    cx.emit(WatchEvent::Say("You have no playlists yet.".into()));
                }
                Ok(options) => {
                    let entries = options.into_iter().map(|option| this.save_entry(&video, option, cx)).collect();
                    let title = Some("Save video to...".into());
                    cx.emit(WatchEvent::Menu(Menu { title, entries, ..Menu::default() }));
                }
                Err(error) => {
                    log::warn!("the playlists didn't load: {error:#}");
                    cx.emit(WatchEvent::Say("Your playlists didn't load. Try again.".into()));
                }
            });
        }));
    }

    fn save_entry(&self, video: &SharedString, option: SaveOption, cx: &Context<Self>) -> Entry {
        let SaveOption { playlist, title, is_saved } = option;
        let (this, video, name) = (cx.weak_entity(), video.clone(), title.clone());
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.set_saved(video.clone(), playlist.clone(), title.clone(), !is_saved, cx);
            });
        };
        Entry::choice(name, is_saved, Rc::new(act))
    }

    fn set_saved(&self, video: SharedString, playlist: String, title: String, is_wanted: bool, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move { Ok(youtube.set_saved(&who, &playlist, &video, is_wanted).await) });
        cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            if let Err(failure) = &result {
                log::warn!("a playlist wasn't changed: {failure}");
            }
            let text = match result {
                Ok(()) if is_wanted => format!("Saved to {title}"),
                Ok(()) => format!("Removed from {title}"),
                Err(EditFailure::Refused(_)) => format!("{title} wasn't changed. Try again."),
                Err(EditFailure::Unclear(_)) => {
                    format!("YouTube didn't answer, so it's unclear whether {title} was changed.")
                }
            };
            let _ = this.update(cx, |_, cx| cx.emit(WatchEvent::Say(text.into())));
        })
        .detach();
    }
}
