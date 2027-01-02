use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_link::{Video as SharedVideo, VideoId};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use gpui::{App, Entity, Global, SharedString, WeakEntity, Window};

use crate::computers::{Computers, Target};
use crate::notice::Notice;
use crate::player::Player;
use crate::queue_view::QueueView;
use crate::sheet::Entry;
use crate::trailer::MainPlayer;
use crate::video::Video;

// Where a video can go from any of its menus.
pub struct Places {
    pub computers: WeakEntity<Computers>,
    pub queue: WeakEntity<QueueView>,
}

impl Global for Places {}

impl Places {
    pub fn computers(cx: &App) -> Option<Entity<Computers>> {
        cx.try_global::<Self>()?.computers.upgrade()
    }
}

// The phone's own queue.
pub fn open_queue(cx: &mut App) {
    let queue = cx.try_global::<Places>().and_then(|places| places.queue.upgrade());
    if let Some(queue) = queue {
        queue.update(cx, |queue, cx| queue.open(None, cx));
    }
}

pub fn queue_entry(player: &Player, cx: &App) -> Option<Entry> {
    let count = player.queue().read(cx).entries().len();
    let open = |_: &mut Window, cx: &mut App| open_queue(cx);
    (count > 0).then(|| Entry::new(Icon::Playlist, text::queue::TITLE.get(), Rc::new(open)).set_to(count.to_string()))
}

// For the menu of a video.
pub fn play_entries(video: &Rc<Video>, cx: &App) -> Vec<Entry> {
    let Some(id) = VideoId::new(&video.id).filter(|_| !video.is_unavailable) else { return Vec::new() };
    // Its queue is meant then, and downloads never go to a TV.
    if video.is_download && controlled(cx).is_some_and(|(_, target)| matches!(target, Target::Tv(_))) {
        return Vec::new();
    }
    let entry = |icon, name: SharedString, is_next: bool| {
        let video = video.clone();
        Entry::new(icon, name, Rc::new(move |_: &mut Window, cx: &mut App| add(&video, id, is_next, cx)))
    };
    let mut entries = vec![
        entry(Icon::Next, text::queue::PLAY_NEXT.get().into(), true),
        entry(Icon::AddToQueue, word(Word::AddToQueue, cx), false),
    ];
    entries.extend(device_entries(video, cx));
    entries
}

pub fn device_entries(video: &Video, cx: &App) -> Vec<Entry> {
    // A download can be one that YouTube doesn't have any more.
    let (Some(id), Some(computers), false) = (VideoId::new(&video.id), Places::computers(cx), video.is_download) else {
        return Vec::new();
    };
    let shared = SharedVideo { id, is_short: video.short.is_some() };
    let entries = computers.read(cx).places().into_iter().map(|(target, name)| {
        let computers = computers.downgrade();
        let play = move |_: &mut Window, cx: &mut App| {
            let _ = computers.update(cx, |computers, cx| computers.play_on(target, shared, cx));
        };
        Entry::new(Icon::Devices, text::devices::play_on(&name), Rc::new(play))
    });
    entries.collect()
}

// What the person controls right now, whose queue they mean then.
fn controlled(cx: &App) -> Option<(Entity<Computers>, Target)> {
    let computers = Places::computers(cx)?;
    let there = computers.read(cx).elsewhere(true).filter(|there| there.is_chosen)?;
    Some((computers, there.target))
}

fn add(video: &Rc<Video>, id: VideoId, is_next: bool, cx: &mut App) {
    if let Some((computers, target)) = controlled(cx) {
        let video = SharedVideo { id, is_short: false };
        return computers.update(cx, |computers, cx| computers.queue_on(target, video, is_next, cx));
    }
    let Some(player) = cx.try_global::<MainPlayer>().and_then(|player| player.0.upgrade()) else { return };
    let Some(playing) = player.read(cx).video().cloned() else {
        // With nothing before it, it's its turn.
        return player.update(cx, |player, cx| player.open(video.clone(), 0.0, cx));
    };
    let queue = player.read(cx).queue().clone();
    let text = queue.update(cx, |queue, cx| queue.add(video.clone(), is_next, Some(playing), cx));
    Notice::offer(text, text::queue::OPEN.get(), Rc::new(|_, cx| open_queue(cx)), cx);
}
