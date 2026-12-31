use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_backend::devices::has_volume;
use ferristube_cast::{
    Cast, Command, Connection, Event, Finder, MAX_LINKED, Problem, Search, Settings, Stage, Start, Tv, TvCode, TvId,
};
use ferristube_innertube::Audience;
use ferristube_link::{Command as LinkCommand, Device, DeviceId, Playback, Queue, VideoId};
use ferristube_streamer::Cover;
use futures::StreamExt;
use futures::stream::iter;
use gpui::{App, Context, SharedString, Task};
use tokio::time::timeout;

use super::{DeviceEvent, Devices, Row};
use crate::streamer::covers;

const LOUNGE: &str = "https://www.youtube.com/api/lounge/";
// What a TV shows while this app is connected. The name of the computer is nobody's business there.
const NAME: &str = "FerrisTube";
const CHECKS_AT_ONCE: usize = 4;
const CHECK_PATIENCE: Duration = Duration::from_secs(6);
// Until it says that there may be none.
const SEARCH_PATIENCE: Duration = Duration::from_secs(8);
const SETTLED: Duration = Duration::from_millis(500);
const NOT_PUBLIC: &str = "Only public videos can go to a TV. This one is private or unlisted.";
const UNSURE: &str = "FerrisTube couldn't find out whether this video is public, so it stays here. Try again.";
const MOST_SENT: usize = 1000;

// Where a video can play instead of on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Device(DeviceId),
    Tv(TvId),
}

// What plays somewhere else, for the bar.
pub struct Elsewhere {
    pub target: Target,
    // Nothing while a TV is only connected.
    pub playback: Option<Playback>,
    pub is_connecting: bool,
    pub has_volume: bool,
    pub can_skip_ad: bool,
}

// What goes to a TV once it's known who can see it. What is open here also waits until the TV is connected.
struct Wanted {
    tv: TvId,
    // Another TV plays it, and not this computer.
    is_on_tv: bool,
    // For the videos that nobody here knew to be public.
    answers: HashMap<VideoId, Audience>,
    check: Option<Task<()>>,
}

impl Elsewhere {
    pub(super) fn on(device: &Device) -> Option<Self> {
        Some(Self {
            target: Target::Device(device.id),
            playback: Some(device.playback.clone()?),
            is_connecting: false,
            has_volume: has_volume(device),
            can_skip_ad: false,
        })
    }
}

pub enum Linking {
    Asking,
    Linked(TvId),
    Failed(SharedString),
}

#[derive(Default)]
pub struct Tvs {
    cast: Option<Cast>,
    finders: Vec<Arc<dyn Finder>>,
    start: Option<Task<()>>,
    is_damaged: bool,
    all: Arc<[Tv]>,
    now: Option<Arc<Connection>>,
    wanted: Option<Wanted>,
    // These were public when they went to a TV from here.
    sent: HashSet<VideoId>,
    searching_since: Option<Instant>,
    // When the list of TVs changed.
    moved_at: Option<Instant>,
    linking: Option<Linking>,
    // Before it was muted from here. TVs only take a volume.
    loudness: u8,
}

// Exists as long as the list of TVs is on screen, and the network is searched for them that long.
pub struct TvSearch {
    _search: Option<Search>,
    _patience: Task<()>,
}

impl TvSearch {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let devices = Devices::of(cx);
        let search = devices.update(cx, |devices, _| {
            let search = devices.tvs.cast.as_ref().filter(|_| !devices.tvs.finders.is_empty()).map(Cast::search);
            devices.tvs.searching_since = search.as_ref().map(|_| Instant::now());
            search
        });
        cx.on_release(|_, cx| Devices::of(cx).update(cx, |devices, _| devices.tvs.searching_since = None)).detach();
        let patience = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_PATIENCE).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
        Self { _search: search, _patience: patience }
    }
}

impl Devices {
    // Without a finder, only TVs that are linked by a code can be reached.
    pub fn start_tvs(finders: Vec<Arc<dyn Finder>>, cx: &mut App) {
        Self::of(cx).update(cx, |this, cx| {
            this.tvs.finders = finders;
            this.connect_tvs(cx);
        });
    }

    fn connect_tvs(&mut self, cx: &mut Context<Self>) {
        let settings = Settings {
            name: NAME.into(),
            client: self.backend.youtube.client().clone(),
            lounge: LOUNGE.parse().expect("the address is a constant"),
            finders: self.tvs.finders.clone(),
        };
        let store = self.setup.store.clone();
        let cast = self.backend.run(async move { Cast::start(store, settings).await });
        self.tvs.start = Some(cx.spawn(async move |this, cx| {
            let mut events = match cast.await {
                Ok((cast, events)) => {
                    let _ = this.update(cx, |this, _| this.tvs.cast = Some(cast));
                    events
                }
                Err(error) => {
                    log::error!("the linked TVs didn't load: {error:#}");
                    let _ = this.update(cx, |this, cx| {
                        this.tvs.is_damaged = true;
                        cx.notify();
                    });
                    return;
                }
            };
            while let Some(event) = events.recv().await {
                if this.update(cx, |this, cx| this.on_tv_event(event, cx)).is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn take_cast(&mut self) -> Option<Cast> {
        self.tvs.cast.take()
    }

    pub fn are_tvs_damaged(&self) -> bool {
        self.tvs.is_damaged
    }

    // For a list that can't be read any more.
    pub fn forget_tvs(&mut self, cx: &mut Context<Self>) {
        let store = self.setup.store.clone();
        let reset = self.backend.run_blocking(move || Cast::reset(&*store));
        self.tvs.start = Some(cx.spawn(async move |this, cx| {
            let reset = reset.await;
            let _ = this.update(cx, |this, cx| match reset {
                Ok(()) => {
                    this.tvs.is_damaged = false;
                    // Its task takes the place of this one, which is over.
                    this.connect_tvs(cx);
                    cx.notify();
                }
                Err(error) => {
                    log::error!("the linked TVs weren't reset: {error:#}");
                    cx.emit(DeviceEvent::Notice("That didn't work. Try again.".into()));
                }
            });
        }));
    }

    fn on_tv_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Tvs(all) => {
                self.tvs.all = all;
                self.tvs.moved_at = Some(Instant::now());
            }
            Event::Linked(tv) => self.end_linking(Linking::Linked(tv)),
            Event::NotLinked(problem) => {
                self.end_linking(Linking::Failed(explain(problem, "the TV")));
            }
            Event::NotSaved => cx.emit(DeviceEvent::Notice(
                "The list of your TVs wasn't saved, so this change is gone after a restart.".into(),
            )),
            Event::Connection(connection) => {
                self.tvs.now = Some(connection);
                self.look_up_titles(cx);
                self.go_on_with_tv(cx);
            }
            Event::Ended { tv, problem } => {
                // Another one may be on its way already.
                if self.tvs.now.as_ref().is_some_and(|now| now.tv.id == tv.id) {
                    self.tvs.now = None;
                }
                if let Some(problem) = problem {
                    self.tvs.wanted = None;
                    cx.emit(DeviceEvent::Notice(explain(problem, &self.tv_name(tv.id, cx))));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn tv_playback(&self) -> Option<&Playback> {
        self.tvs.now.as_ref()?.playback.as_ref()
    }

    // The TV that is connected or being connected.
    pub fn tv(&self) -> Option<TvId> {
        self.tvs.now.as_ref().map(|now| now.tv.id)
    }

    pub(super) fn tv_on_bar(&self) -> Option<Elsewhere> {
        let now = self.tvs.now.as_ref()?;
        Some(Elsewhere {
            target: Target::Tv(now.tv.id),
            playback: now.playback.clone(),
            is_connecting: now.stage != Stage::Connected,
            has_volume: now.has_volume,
            can_skip_ad: now.can_skip_ad,
        })
    }

    pub(super) fn tv_name(&self, id: TvId, cx: &App) -> SharedString {
        let Some(place) = self.tvs.all.iter().position(|tv| tv.id == id) else { return "The TV".into() };
        match covers(Cover::Account, cx) {
            false => self.tvs.all[place].name.to_string().into(),
            true => format!("TV {}", place + 1).into(),
        }
    }

    // The linked ones first, and then those that were found on the network while the list was open.
    pub fn tv_rows(&self, cx: &App) -> Vec<Row> {
        let row = |tv: &Tv| {
            let now = self.tvs.now.as_ref().filter(|now| now.tv.id == tv.id);
            let state = match now.map(|now| (now.stage, &now.playback)) {
                None if tv.is_linked => "Linked".into(),
                None => "On your network".into(),
                Some((Stage::Connecting, _)) => "Connecting".into(),
                Some((Stage::Reconnecting, _)) => "Connecting again".into(),
                Some((Stage::Connected, playback)) => self.playback_state(playback.as_ref(), cx),
            };
            Row {
                id: Target::Tv(tv.id),
                name: self.tv_name(tv.id, cx),
                state,
                is_connected: now.is_some(),
                can_play: true,
            }
        };
        self.tvs.all.iter().map(row).collect()
    }

    pub fn linked_tvs(&self) -> impl Iterator<Item = TvId> {
        self.tvs.all.iter().filter(|tv| tv.is_linked).map(|tv| tv.id)
    }

    // Whether it's still early enough to expect more TVs. Nothing while nobody looks for them.
    pub fn expects_tvs(&self) -> Option<bool> {
        self.tvs.searching_since.map(|since| since.elapsed() < SEARCH_PATIENCE)
    }

    // Too short ago for a click to be meant for what is under the mouse now.
    pub fn has_just_moved(&self) -> bool {
        self.tvs.searching_since.is_some() && self.tvs.moved_at.is_some_and(|at| at.elapsed() < SETTLED)
    }

    pub fn ask_to_link(&self, cx: &mut Context<Self>) {
        cx.emit(DeviceEvent::Link(None));
    }

    pub fn ask_to_rename(&self, tv: TvId, cx: &mut Context<Self>) {
        cx.emit(DeviceEvent::Link(Some(tv)));
    }

    pub fn linking(&self) -> Option<&Linking> {
        self.tvs.linking.as_ref()
    }

    // Returns false for something that can't be a code.
    pub fn link_tv(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let (Some(cast), Some(code)) = (&self.tvs.cast, TvCode::parse(text)) else { return false };
        cast.link(code);
        self.tvs.linking = Some(Linking::Asking);
        cx.notify();
        true
    }

    pub fn stop_linking(&mut self) {
        self.tvs.linking = None;
    }

    // Nobody waits for it any more if the window was closed.
    fn end_linking(&mut self, linking: Linking) {
        if self.tvs.linking.is_some() {
            self.tvs.linking = Some(linking);
        }
    }

    pub fn rename_tv(&self, tv: TvId, name: &str) {
        if let Some(cast) = &self.tvs.cast {
            cast.rename(tv, name.to_owned());
        }
    }

    pub(super) fn remove_tv(&self, tv: TvId) {
        if let Some(cast) = &self.tvs.cast {
            cast.remove(tv);
        }
    }

    // Goes on there with what is open here, once the TV is there. Until then it plays on here. `doubtful` are the
    // videos that nobody knows to be public.
    pub fn cast(&mut self, tv: TvId, doubtful: Vec<VideoId>, cx: &mut Context<Self>) {
        self.tvs.wanted = Some(Wanted { tv, is_on_tv: false, answers: HashMap::new(), check: None });
        self.join(tv, cx);
        self.ask_about(doubtful, cx);
        self.go_on_with_tv(cx);
    }

    // Until these are answered, nothing goes to the TV. No answer in time counts as one too.
    pub fn ask_about(&mut self, doubtful: Vec<VideoId>, cx: &mut Context<Self>) {
        let Some(wanted) = &mut self.tvs.wanted else { return };
        if doubtful.is_empty() {
            return;
        }
        // What a TV plays can be somebody else's.
        let is_signed_out = wanted.is_on_tv;
        wanted.answers.extend(doubtful.iter().map(|&id| (id, Audience::Unknown)));
        let youtube = self.backend.youtube.clone();
        let check = self.backend.run(async move {
            let cards = iter(doubtful).map(|id| {
                let youtube = youtube.clone();
                async move {
                    let card = match is_signed_out {
                        true => youtube.video_card_signed_out(id.as_str()).await,
                        false => youtube.video_card(id.as_str()).await,
                    };
                    (id, card.map_or(Audience::Unknown, |card| card.audience))
                }
            });
            let mut cards = cards.buffer_unordered(CHECKS_AT_ONCE);
            let mut answers = Vec::new();
            let _ = timeout(CHECK_PATIENCE, async {
                while let Some(answer) = cards.next().await {
                    answers.push(answer);
                }
            })
            .await;
            Ok(answers)
        });
        wanted.check = Some(cx.spawn(async move |this, cx| {
            let answers = check.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if let Some(wanted) = &mut this.tvs.wanted {
                    wanted.answers.extend(answers);
                    wanted.check = None;
                    this.go_on_with_tv(cx);
                }
            });
        }));
    }

    // Nothing for a video that YouTube wasn't asked about.
    pub fn audience_of(&self, video: VideoId) -> Option<Audience> {
        self.tvs.wanted.as_ref()?.answers.get(&video).copied()
    }

    // Whether what is open here still has to go to a TV.
    pub fn has_wish(&self) -> bool {
        self.tvs.wanted.as_ref().is_some_and(|wanted| !wanted.is_on_tv)
    }

    pub fn drop_wish(&mut self) {
        self.tvs.wanted = None;
    }

    // Shows and controls what the TV plays already.
    pub fn join(&mut self, tv: TvId, cx: &mut Context<Self>) {
        self.choose(None);
        self.has_keys = true;
        if let Some(cast) = &self.tvs.cast {
            cast.connect(tv);
        }
        cx.notify();
    }

    // Takes what one TV plays to another one.
    pub fn move_to_tv(&mut self, tv: TvId, cx: &mut Context<Self>) {
        let Some(now) = self.tvs.now.as_ref().filter(|now| now.playback.is_some()) else { return self.join(tv, cx) };
        let playing = now.playback.as_ref().map(|playback| playback.video.id);
        let all = playing.into_iter().chain(now.queue.videos.iter().map(|video| video.id));
        let doubtful: Vec<_> = all.filter(|id| !self.tvs.sent.contains(id)).collect();
        self.tvs.wanted = Some(Wanted { tv, is_on_tv: true, answers: HashMap::new(), check: None });
        self.ask_about(doubtful, cx);
        self.go_on_with_tv(cx);
    }

    fn finish_move(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.tvs.now.clone() else { return self.drop_wish() };
        let Some(playback) = &now.playback else { return self.drop_wish() };
        let video = playback.video.id;
        // It can have gone on to its next one meanwhile.
        if !self.tvs.sent.contains(&video) {
            match self.audience_of(video) {
                None => return self.ask_about(vec![video], cx),
                Some(Audience::Everyone) => {}
                Some(audience) => return self.keep_off_tv(audience, cx),
            }
        }
        let may_go = |id: VideoId| self.tvs.sent.contains(&id) || self.audience_of(id) == Some(Audience::Everyone);
        let start = Start {
            video,
            position: playback.position_now(),
            queue: part_of(now.queue.clone(), video, may_go),
            speed: playback.speed,
            captions: None,
        };
        let Some(wanted) = self.tvs.wanted.take() else { return };
        self.send_to_tv(Command::Pause);
        self.join(wanted.tv, cx);
        self.start_on_tv(start);
    }

    fn go_on_with_tv(&mut self, cx: &mut Context<Self>) {
        let Some(wanted) = self.tvs.wanted.as_ref().filter(|wanted| wanted.check.is_none()) else { return };
        if wanted.is_on_tv {
            return self.finish_move(cx);
        }
        let is_there = |now: &Arc<Connection>| now.stage == Stage::Connected && now.tv.id == wanted.tv;
        if self.tvs.now.as_ref().is_some_and(is_there) {
            cx.emit(DeviceEvent::TvReady);
        }
    }

    // Everything in it has to be public.
    pub fn start_on_tv(&mut self, start: Start) {
        self.tvs.wanted = None;
        if self.tvs.sent.len() > MOST_SENT {
            self.tvs.sent.clear();
        }
        self.tvs.sent.insert(start.video);
        self.tvs.sent.extend(start.queue.videos.iter().map(|video| video.id));
        self.has_keys = true;
        self.send_to_tv(Command::Open(start));
    }

    pub fn keep_off_tv(&mut self, audience: Audience, cx: &mut Context<Self>) {
        let is_on_tv = self.tvs.wanted.take().is_some_and(|wanted| wanted.is_on_tv);
        cx.emit(DeviceEvent::Notice(refusal(audience).into()));
        // It was only connected for this video.
        if !is_on_tv && self.tv_playback().is_none() {
            self.leave_tv(cx);
        }
    }

    fn send_to_tv(&self, command: Command) {
        if let Some(cast) = &self.tvs.cast {
            cast.command(command);
        }
    }

    // Only after YouTube has said that everyone can see it.
    pub(super) fn send_video_to_tv(&self, tv: TvId, video: VideoId, command: Command, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let card = self.backend.run(async move { youtube.video_card(video.as_str()).await });
        cx.spawn(async move |this, cx| {
            let audience = card.await.map_or(Audience::Unknown, |card| card.audience);
            let _ = this.update(cx, |this, cx| {
                if audience != Audience::Everyone {
                    return cx.emit(DeviceEvent::Notice(refusal(audience).into()));
                }
                // Another one may be connected by now, or none.
                if this.tv() != Some(tv) {
                    return;
                }
                if let Command::Open(start) = command {
                    return this.start_on_tv(start);
                }
                this.tvs.sent.insert(video);
                this.send_to_tv(command);
                cx.emit(DeviceEvent::Notice(format!("Added to the queue on {}", this.tv_name(tv, cx)).into()));
            });
        })
        .detach();
    }

    pub(super) fn command_tv(&mut self, command: &LinkCommand) {
        let command = match command {
            LinkCommand::Play => Command::Play,
            LinkCommand::Pause => Command::Pause,
            LinkCommand::Seek { position, .. } => Command::Seek(*position),
            LinkCommand::Next { .. } => Command::Next,
            LinkCommand::Previous { .. } => Command::Previous,
            LinkCommand::Volume { percent } => Command::Volume(*percent),
            LinkCommand::Mute { is_muted: true } => {
                self.tvs.loudness = self.tv_playback().map_or(0, |playback| playback.volume);
                Command::Volume(0)
            }
            LinkCommand::Mute { is_muted: false } => {
                // Only its own remote control can take back its own mute, but setting a volume often does.
                let volume = self.tv_playback().map_or(0, |playback| playback.volume);
                Command::Volume([volume, self.tvs.loudness, 20].into_iter().find(|&volume| volume > 0).unwrap_or(20))
            }
            _ => return,
        };
        self.send_to_tv(command);
    }

    pub fn skip_ad_on_tv(&self) {
        self.send_to_tv(Command::SkipAd);
    }

    // The TV stops, and this computer goes on.
    pub(super) fn take_from_tv(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.tvs.now.clone() else { return };
        let Some(playback) = &now.playback else { return };
        // Of a live stream, TVs count from a moment that nobody here knows. It goes on where it is now.
        let position = playback.length.map_or(Duration::ZERO, |_| playback.position_now());
        let playback = Playback { position, at: Instant::now(), ..playback.clone() };
        self.send_to_tv(Command::Pause);
        self.leave_tv(cx);
        // A TV that was only given one video would empty the queue here.
        let queue = Some(now.queue.clone()).filter(|queue| queue.videos.len() > 1);
        cx.emit(DeviceEvent::GoOn { playback, queue });
    }

    // It plays on.
    pub fn leave_tv(&mut self, cx: &mut Context<Self>) {
        if let Some(cast) = &self.tvs.cast {
            cast.disconnect();
        }
        self.tvs.now = None;
        self.tvs.wanted = None;
        cx.notify();
    }
}

fn refusal(audience: Audience) -> &'static str {
    if audience == Audience::Few { NOT_PUBLIC } else { UNSURE }
}

// Without the videos that may not go there.
pub fn part_of(queue: Queue, playing: VideoId, may_go: impl Fn(VideoId) -> bool) -> Queue {
    let next = queue.videos.iter().take(queue.next).filter(|video| may_go(video.id)).count();
    let videos: Vec<_> = queue.videos.into_iter().filter(|video| may_go(video.id)).collect();
    let current = videos.iter().position(|video| video.id == playing);
    Queue { videos, current, next }
}

fn explain(problem: Problem, name: &str) -> SharedString {
    let text = match problem {
        Problem::Offline => "YouTube can't be reached. Check your connection and try again.".into(),
        Problem::WrongCode => "This code doesn't work. Check it, or get a new one on the TV.".into(),
        Problem::TvOff => format!("YouTube isn't open on {name}. Open it there and try again."),
        Problem::NotReached => format!("{name} doesn't answer. Try again."),
        Problem::NotOpened => format!("{name} didn't open YouTube. Open it there yourself and try again."),
        Problem::Refused => format!("YouTube didn't allow a connection to {name}."),
        Problem::Lost => format!("The connection to {name} was lost."),
        Problem::Closed => format!("YouTube was closed on {name}."),
        Problem::TooMany => format!("You have {MAX_LINKED} linked TVs already. Remove one first."),
    };
    text.into()
}
