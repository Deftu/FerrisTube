mod on_air;
mod picture;
mod press;

use std::time::Instant;

use ferristube_backend::devices::seconds;
use ferristube_media_sys::{Buttons, Controls, Media};
use futures::StreamExt;
use gpui::{Context, Entity, SharedString, Subscription, Task, WeakEntity, Window};

pub use self::on_air::{Airing, OnAir, Words};
pub use self::picture::Cover;
pub use self::press::Key;
use crate::devices::{Devices, Elsewhere};
use crate::extensions::Extensions;
use crate::player::PlayerView;
use crate::root::Root;
use crate::settings::{Folders, Settings};
use crate::shorts_page::{ShortChanged, ShortsPage};
use crate::streamer::Streamer;
use crate::watch_page::WatchPage;

// In seconds. A smaller jump is only the clock being read at another moment, or a short wait for the network.
const JUMP: f64 = 0.75;
const LONG_WAIT: f64 = 2.0;

// Tells the system what plays here, and does what its buttons and the media keys ask for. Until something has played,
// they belong to other programs.
pub struct MediaControls {
    root: WeakEntity<Root>,
    player: Entity<PlayerView>,
    page: Entity<WatchPage>,
    shorts: Entity<ShortsPage>,
    controls: Option<Controls>,
    // The system said no once, and would again.
    has_failed: bool,
    told: Option<Told>,
    // The video's own title, until the page knows more.
    title: SharedString,
    has_next: bool,
    picture: Option<Task<()>>,
    presses: Option<Task<()>>,
    _subscriptions: [Subscription; 8],
}

// What the system was told last. It counts on from there, so it only hears about what is different.
struct Told {
    video_id: String,
    words: Words,
    state: State,
    position: f64,
    at: Instant,
    // Of Streamer mode, by which the words were chosen.
    revision: u64,
}

#[derive(Clone, Copy, PartialEq)]
struct State {
    is_live: bool,
    is_playing: bool,
    length: Option<f64>,
    speed: f64,
    buttons: Buttons,
}

impl MediaControls {
    pub fn new(
        root: WeakEntity<Root>,
        (player, page, shorts): (Entity<PlayerView>, Entity<WatchPage>, Entity<ShortsPage>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe_in(&player, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_in(&page, window, |this, page, window, cx| {
                this.has_next = page.read(cx).next_place(cx).is_some();
                this.follow(window, cx);
            }),
            cx.observe_in(&shorts, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe_in(&shorts, window, |this, _, _: &ShortChanged, window, cx| this.follow(window, cx)),
            cx.observe_in(&Devices::of(cx), window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_global_in::<Settings>(window, Self::follow),
            cx.observe_global_in::<Streamer>(window, Self::follow),
            cx.observe_global_in::<Extensions>(window, Self::follow),
        ];
        Self {
            root,
            player,
            page,
            shorts,
            controls: None,
            has_failed: false,
            told: None,
            title: SharedString::default(),
            has_next: false,
            picture: None,
            presses: None,
            _subscriptions: subscriptions,
        }
    }

    // Goes with every change of the player, so nothing is made for the system before something is different.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Controls::IS_SUPPORTED || self.has_failed {
            return;
        }
        if !cx.global::<Settings>().media_controls {
            return self.let_go();
        }
        let (player, page, shorts) = (self.player.clone(), self.page.clone(), self.shorts.clone());
        let (player, page, shorts) = (player.read(cx), page.read(cx), shorts.read(cx));
        let is_short = shorts.is_open();
        let revision = cx.global::<Streamer>().revision();
        // While another device has the video, the keys go there, so this has to say what plays there.
        let there = Devices::of(cx).read(cx).with_keys();
        let there = there.and_then(|Elsewhere { target, playback, .. }| Some((target, playback?)));
        let airing = match &there {
            Some((_, playback)) => OnAir::Video(Airing::there(playback)),
            None if is_short => shorts.on_air(cx),
            None => player.on_air(),
        };
        let airing = match airing {
            OnAir::Nothing => return self.let_go(),
            OnAir::Loading { is_playing } => return self.wait(is_playing, revision),
            OnAir::Video(airing) => airing,
        };
        if self.told.is_none() && !airing.is_heard {
            return;
        }
        if self.title != airing.title {
            self.title = airing.title.to_owned().into();
        }
        let words = match &there {
            Some((target, playback)) => Words::there(*target, playback, cx),
            None if is_short => shorts.words(&self.title, cx),
            None => page.words(airing.video_id, &self.title, cx),
        };
        let has_neighbours = !airing.is_ad;
        let state = State {
            is_live: airing.is_live,
            is_playing: airing.is_playing,
            length: airing.length,
            speed: airing.speed,
            buttons: Buttons {
                has_next: has_neighbours && if is_short || there.is_some() { airing.has_next } else { self.has_next },
                has_previous: has_neighbours && airing.has_previous,
                can_seek: airing.can_seek,
            },
        };
        if let Some(told) = self.told.as_mut().filter(|told| told.is_still(&airing, &words, state)) {
            told.revision = revision;
            return;
        }
        let cover = words.cover;
        let told = self.told.as_ref();
        let has_same_picture = told.is_some_and(|told| told.video_id == airing.video_id && told.words.cover == cover);
        let video_id = match self.told.take() {
            Some(told) if told.video_id == airing.video_id => told.video_id,
            _ => airing.video_id.to_owned(),
        };
        let told = Told { video_id, words, state, position: airing.position, at: Instant::now(), revision };
        let media = told.media();
        if self.controls.is_none() && !self.start(window, cx) {
            return;
        }
        let Some(controls) = &self.controls else { return };
        // The old one mustn't stand beside a new title, and one that is covered now has to go first.
        if !has_same_picture {
            controls.show_picture(None);
            self.picture = None;
        }
        controls.show(media);
        if !has_same_picture && let Some(cover) = cover {
            let load = cover.load(&told.video_id, player.offline(), cx);
            self.picture = Some(cx.spawn(async move |this, cx| {
                let picture = load.await;
                let _ = this.update(cx, |this, _| {
                    if let (Some(controls), Some(picture)) = (&this.controls, picture) {
                        controls.show_picture(Some(picture));
                    }
                });
            }));
        }
        self.told = Some(told);
    }

    fn start(&mut self, window: &Window, cx: &Context<Self>) -> bool {
        let folder = cx.global::<Folders>().cache.join("media-controls");
        let (controls, mut presses) = match Controls::start(Some(window), folder) {
            Ok(started) => started,
            Err(error) => {
                log::warn!("there are no media keys: {error:#}");
                self.has_failed = true;
                return false;
            }
        };
        self.controls = Some(controls);
        self.presses = Some(cx.spawn(async move |this, cx| {
            while let Some(press) = presses.next().await {
                let Ok(root) = this.read_with(cx, |this, _| this.root.clone()) else { return };
                let _ = root.update(cx, |root, cx| root.on_media_press(press, cx));
            }
        }));
        true
    }

    // The next video is on its way. The last one stays until then, so that the keys don't go elsewhere in between.
    fn wait(&mut self, is_playing: bool, revision: u64) {
        let (Some(told), Some(controls)) = (&mut self.told, &self.controls) else { return };
        // Nobody can say any more what others may read of that one.
        if told.revision != revision {
            return self.let_go();
        }
        if told.state.is_playing != is_playing {
            told.position = told.position_now();
            told.at = Instant::now();
            told.state.is_playing = is_playing;
            controls.show(told.media());
        }
    }

    // Gives the media keys back to other programs, until something plays again.
    pub fn let_go(&mut self) {
        self.picture = None;
        if self.told.take().is_some()
            && let Some(controls) = &self.controls
        {
            controls.clear();
        }
    }
}

impl Told {
    fn media(&self) -> Media {
        let State { is_live, is_playing, length, speed, buttons } = self.state;
        Media {
            title: self.words.title.to_string(),
            channel: self.words.channel.as_ref().map(ToString::to_string),
            is_live,
            is_playing,
            position: seconds(self.position),
            length: length.map(seconds),
            speed,
            buttons,
        }
    }

    // As the system counts on.
    fn position_now(&self) -> f64 {
        let passed = if self.state.is_playing { self.at.elapsed().as_secs_f64() * self.state.speed } else { 0.0 };
        let now = self.position + passed;
        self.state.length.map_or(now, |length| now.min(length))
    }

    fn is_still(&self, airing: &Airing, words: &Words, state: State) -> bool {
        let off = (self.position_now() - airing.position).abs();
        // It stands still while it waits for the network. That isn't worth telling for each short wait.
        let slack = if airing.is_playing && !airing.is_heard { LONG_WAIT } else { JUMP };
        self.state == state
            && self.video_id == airing.video_id
            && self.words == *words
            // Nobody sees where something without a length is.
            && (state.length.is_none() || off < slack)
    }
}
