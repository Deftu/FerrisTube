use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use ferristube_backend::{Word, unless_offline, word};
use ferristube_innertube::{EditFailure, LikeStatus, SaveOption, SubscribeAction};
use ferristube_phone_sys::{Haptic, haptic};
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::like_motion::LikeFilm;
use gpui::{App, Context, SharedString, Window};
use log::Level;

use super::{Watch, WatchEvent};
use crate::account::Deed;
use crate::own_playlists::{OwnPlaylists, Request, Wish, Words};
use crate::playlist_form::create_playlist;
use crate::rating::rate;
use crate::sheet::{Entry, Menu};
use crate::tools::hides;

// Tells the sheets that ask for a playlist apart, also from those about a download, which count from 1.
static SHEETS: AtomicU64 = AtomicU64::new(1 << 32);

// What changes something in the person's account. The page shows it at once, and takes it back if YouTube refuses.
impl Watch {
    pub fn rating(&self) -> LikeStatus {
        self.details.as_ref().map_or(LikeStatus::None, |details| details.like_status)
    }

    // While a like plays what YouTube has for it.
    pub fn like_film(&self, is_on_dark: bool, cx: &App) -> Option<LikeFilm> {
        let details = self.details.as_ref().filter(|_| !hides(Part::LikeButtons, cx))?;
        details.like_motion.film(is_on_dark, cx).filter(|_| details.like_status == LikeStatus::Liked)
    }

    pub fn rate(&mut self, wanted: LikeStatus, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            let deed = if wanted == LikeStatus::Liked { Deed::Like } else { Deed::Dislike };
            return cx.emit(WatchEvent::Needs(deed));
        };
        let (Some(details), Some(video)) = (&mut self.details, &self.video) else { return };
        let after = if details.like_status == wanted { LikeStatus::None } else { wanted };
        details.like_status = after;
        details.like_motion.press(after == LikeStatus::Liked, cx);
        if after != LikeStatus::None {
            self.rated = Some((after, cx.animation_clock()));
            haptic(Haptic::Confirm);
        }
        let clicks = details.ratings.clone();
        let sent = rate(&clicks, &self.backend, who, video.id.clone(), after, cx);
        self.count_your_dislike();
        cx.spawn(async move |this, cx| {
            let Some(rated) = sent.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(details) = this.details.as_mut().filter(|details| details.ratings.is(&clicks)) {
                    details.like_status = rated.value;
                    this.count_your_dislike();
                }
                if let Some(trouble) = rated.trouble {
                    cx.emit(WatchEvent::Say(trouble));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // The picture beside the title shows several channels, and only the person knows which one they want.
    pub(super) fn offer_channels(&self, cx: &mut Context<Self>) {
        let Some(details) = &self.details else { return };
        let entries = details.creators.iter().map(|creator| {
            let (this, id) = (cx.weak_entity(), creator.id.clone());
            let open = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.open_channel(&id, cx));
            };
            Entry::person(creator.name.clone(), creator.avatar.clone(), Rc::new(open))
        });
        let entries = entries.collect();
        cx.emit(WatchEvent::Menu(Menu { title: Some(text::watch::MAKERS.get().into()), entries, ..Menu::default() }));
    }

    // Everyone who made the video together.
    pub(super) fn offer_creators(&mut self, cx: &mut Context<Self>) {
        if !self.backend.youtube.account().is_signed_in() {
            return cx.emit(WatchEvent::Needs(Deed::Subscribe));
        }
        let Some(details) = &self.details else { return };
        let entries = details.creators.iter().map(|creator| {
            let act = self.changing(creator.id.clone(), !creator.is_subscribed, cx);
            let entry = Entry::person(creator.name.clone(), creator.avatar.clone(), act);
            entry.set_to(word(if creator.is_subscribed { Word::Unsubscribe } else { Word::Subscribe }, cx))
        });
        let entries = entries.collect();
        cx.emit(WatchEvent::Menu(Menu { title: Some(text::watch::MAKERS.get().into()), entries, ..Menu::default() }));
    }

    pub fn save_this(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.video.as_ref().map(|video| video.id.clone()) {
            self.save(id, cx);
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
        let menu = Menu {
            id: Some(SHEETS.fetch_add(1, Ordering::Relaxed)),
            title: Some(text::playlist::SAVE_VIDEO_TO.get().into()),
            ..Menu::default()
        };
        cx.emit(WatchEvent::Menu(Menu { is_waiting: true, ..menu.clone() }));
        let (backend, id) = (self.backend.clone(), video.clone());
        let settled = OwnPlaylists::of(cx).update(cx, OwnPlaylists::settled);
        self.saving = Some(cx.spawn(async move |this, cx| {
            let _ = settled.await;
            let youtube = backend.youtube.clone();
            let options = backend.run(async move { youtube.save_options(&id).await }).await;
            let _ = this.update(cx, |this, cx| {
                let menu = match options {
                    Ok(options) => {
                        let note = options.is_empty().then(|| text::playlist::NONE_YET.get().into());
                        let videos = vec![video.to_string()];
                        let create = move |window: &mut Window, cx: &mut App| {
                            create_playlist(videos.clone(), window, cx);
                        };
                        let new = Entry::new(Icon::Add, text::playlist::CREATE.get(), Rc::new(create));
                        let entries = options.into_iter().map(|option| this.save_entry(&video, option, cx));
                        Menu { note, entries: entries.chain([new]).collect(), ..menu }
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "the playlists didn't load: {error:#}");
                        let this = cx.weak_entity();
                        let again = move |_: &mut Window, cx: &mut App| {
                            let _ = this.update(cx, |this, cx| this.save(video.clone(), cx));
                        };
                        let entries = vec![Entry::new(Icon::Replay, text::common::TRY_AGAIN.get(), Rc::new(again))];
                        Menu { note: Some(text::playlist::OWN_NOT_LOADED.get().into()), entries, ..menu }
                    }
                };
                // Nothing comes up any more if the person has closed it meanwhile.
                cx.emit(WatchEvent::Renew(menu));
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
        let success = match is_wanted {
            true => text::playlist::saved_to(&title),
            false => text::playlist::removed_from(&title),
        };
        let words = Words { wish: Wish::Change, success: Some(success.into()) };
        let request = Request::Save { video: video.to_string(), is_wanted };
        OwnPlaylists::of(cx).update(cx, |all, cx| all.send(who, playlist, request, words, cx));
    }
}
