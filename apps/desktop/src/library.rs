use ferristube_innertube::EditFailure;
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, SharedString, Subscription};

const LIKED_VIDEOS: &str = "LL";

// Counts the changes to the person's playlists, so that a page which was loaded before one knows that it's old.
#[derive(Default)]
struct Library {
    changes: u64,
    // They only change one playlist.
    ratings: u64,
}

impl Global for Library {}

pub fn library_changes(cx: &mut App) -> u64 {
    cx.default_global::<Library>().changes
}

pub fn changes_of_playlist(id: &str, cx: &mut App) -> u64 {
    let library = cx.default_global::<Library>();
    library.changes + if id == LIKED_VIDEOS { library.ratings } else { 0 }
}

pub fn on_library_change(cx: &mut App) {
    cx.default_global::<Library>().changes += 1;
}

pub fn on_rating(cx: &mut App) {
    cx.default_global::<Library>().ratings += 1;
}

// Tells every part of the app about the channels that the person subscribes to or leaves.
#[derive(Default)]
pub struct Subscriptions {
    // As in `Library`.
    pub changes: u64,
}

#[derive(Clone)]
pub struct Subscribed {
    pub channel: SharedString,
    // Nothing if YouTube didn't say whether it made the change.
    pub is_subscribed: Option<bool>,
}

struct Shared(Entity<Subscriptions>);

impl Global for Shared {}

impl EventEmitter<Subscribed> for Subscriptions {}

impl Subscriptions {
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(Shared(known)) = cx.try_global() {
            return known.clone();
        }
        let new = cx.new(|_| Self::default());
        cx.set_global(Shared(new.clone()));
        new
    }

    pub fn follow<T: 'static>(
        cx: &mut Context<T>,
        mut then: impl FnMut(&mut T, &Subscribed, &mut Context<T>) + 'static,
    ) -> Subscription {
        let news = Self::of(cx);
        cx.subscribe(&news, move |this, _, news, cx| then(this, news, cx))
    }

    // Has to be called with every answer to a change. `is_wanted` is what was asked for.
    pub fn report(channel: SharedString, is_wanted: bool, answer: &Result<(), EditFailure>, cx: &mut App) {
        let is_subscribed = match answer {
            Ok(()) => Some(is_wanted),
            Err(EditFailure::Unclear(_)) => None,
            Err(EditFailure::Refused(_)) => return,
        };
        Self::of(cx).update(cx, |this, cx| {
            this.changes += 1;
            cx.emit(Subscribed { channel, is_subscribed });
        });
    }
}
