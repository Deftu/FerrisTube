use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_backend::devices::tv::{
    Answers, Keys, PLAY_ON_TV, Sent, UNLISTED, UNLISTED_TITLE, Verdict, ask_audience, explain, judge_one, refusal,
    start_cast, taken_from,
};
use ferristube_backend::{Word, unless_offline, word};
use ferristube_cast::{
    Cast, Command as TvCommand, Connection, Event, Finder, Mdns, Problem, Search, Ssdp, Stage, Start, Tv, TvCode, TvId,
};
use ferristube_innertube::Audience;
use ferristube_link::{Command, Phase, Playback, Queue, VideoId};
use ferristube_phone_sys::Hearing;
use ferristube_ui::icons::Icon;
use gpui::{App, Context, Global, SharedString, Task, Window};
use log::Level;

use super::{ComputerEvent, Computers, Elsewhere, Setup, Target};
use crate::settings::Settings;
use crate::sheet::{Entry, Menu, Sheet};

// Until it says that there may be none.
const SEARCH_PATIENCE: Duration = Duration::from_secs(8);
// Most lost connections are there again before this, and nobody has to hear of them.
const TROUBLE_AFTER: Duration = Duration::from_secs(3);
// How long a TV may take to begin with what it was given while nobody looks at the app.
const START_TIME: Duration = Duration::from_secs(8);
// So long after the person asked for another video, it's theirs. So close to its end, a video makes room by itself.
const TURN_TIME: Duration = Duration::from_secs(10);
const END: Duration = Duration::from_secs(4);

// What TVs are found by, in place of the phone's own network.
pub struct TvFinders(pub Vec<Arc<dyn Finder>>);

impl Global for TvFinders {}

fn finders(cx: &App) -> Vec<Arc<dyn Finder>> {
    match cx.try_global::<TvFinders>() {
        Some(TvFinders(finders)) => finders.clone(),
        // Whoever replaces the network for the computers doesn't want the real one for TVs.
        None if cx.has_global::<Setup>() => Vec::new(),
        None => vec![Arc::new(Mdns), Arc::new(Ssdp { only: None })],
    }
}

// What goes to a TV once it's there, and once it's known who can see it. Until then it plays on here.
struct Wish {
    tv: TvId,
    answers: Answers,
    check: Option<Task<()>>,
}

// What a yes to unlisted videos goes on with.
#[derive(Clone)]
enum Again {
    // With what is open here.
    Cast(TvId),
    // A video by itself, and what to say once it's there.
    Send { tv: TvId, video: VideoId, command: TvCommand, done: Option<SharedString> },
}

pub enum Linking {
    Asking,
    Linked(TvId),
    Failed(SharedString),
}

// A TV that is connected, or about to be, and plays nothing.
pub struct IdleTv {
    pub name: SharedString,
    pub is_connecting: bool,
}

// Where the list of TVs stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Looking {
    // Only the network around the phone can be searched.
    NoNetwork,
    Early,
    Late,
}

// The TVs whose YouTube app plays what this phone sends. One at a time is controlled from here.
#[derive(Default)]
pub struct Tvs {
    cast: Option<Cast>,
    has_finders: bool,
    run: Option<Task<()>>,
    pub is_damaged: bool,
    all: Arc<[Tv]>,
    now: Option<Arc<Connection>>,
    wish: Option<Wish>,
    sent: Sent,
    keys: Keys,
    // How many sheets with TVs are open.
    lists: usize,
    // The phone's Wi-Fi passes over what is meant for all devices, unless somebody listens.
    search: Option<(Search, Hearing)>,
    is_late: bool,
    patience: Option<Task<()>>,
    // The person was last busy with the TV, and not with a video here.
    is_followed: bool,
    playing_here: Option<VideoId>,
    // A video that is open here already didn't start after the person chose the TV.
    was_just_joined: bool,
    // Nobody sees the app, and the TV plays on without it.
    is_resting: bool,
    lets_go: Option<Task<()>>,
    trouble: Option<Task<()>>,
    // What nobody could read while the app was away.
    unread: Option<SharedString>,
    turned_at: Option<Instant>,
    pub linking: Option<Linking>,
}

impl Computers {
    pub(super) fn connect_tvs(&mut self, cx: &mut Context<Self>) {
        let finders = finders(cx);
        self.tvs.has_finders = !finders.is_empty();
        let cast = start_cast(&self.backend, self.setup.store.clone(), finders);
        self.tvs.run = Some(cx.spawn(async move |this, cx| {
            let mut events = match cast.await {
                Ok((cast, events)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.tvs.cast = Some(cast);
                        this.settle_search(cx);
                    });
                    events
                }
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Error), "the linked TVs didn't load: {error:#}");
                    let _ = this.update(cx, |this, cx| {
                        this.tvs.is_damaged = true;
                        cx.notify();
                    });
                    return;
                }
            };
            while let Some(event) = events.recv().await {
                if this.update(cx, |this, cx| this.on_tv_event(event, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    // For a list that can't be read any more.
    pub fn forget_tvs(&mut self, cx: &mut Context<Self>) {
        let store = self.setup.store.clone();
        let reset = self.backend.run_blocking(move || Cast::reset(&*store));
        self.tvs.run = Some(cx.spawn(async move |this, cx| {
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
                    cx.emit(ComputerEvent::Say("That didn't work. Try again.".into()));
                }
            });
        }));
    }

    fn on_tv_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Tvs(all) => self.tvs.all = all,
            Event::Linked(tv) => self.end_linking(Linking::Linked(tv)),
            Event::NotLinked(problem) => self.end_linking(Linking::Failed(explain(problem, None))),
            Event::NotSaved => self.say_of_tv("Your TVs weren't saved. This change is gone after a restart.", cx),
            Event::Connection(now) => self.follow_tv(now, cx),
            Event::Ended { tv, problem } => self.on_tv_gone(&tv, problem, cx),
        }
        cx.notify();
    }

    fn follow_tv(&mut self, mut now: Arc<Connection>, cx: &mut Context<Self>) {
        let before = self.tvs.now.take().filter(|before| before.tv.id == now.tv.id);
        // What it played before shows until it has said what it plays now.
        if let Some(before) = before.as_deref().filter(|_| now.playback.is_none() && !now.has_answered) {
            let Connection { playback, queue, has_volume, .. } = before.clone();
            now = Arc::new(Connection { playback, queue, has_volume, ..Connection::clone(&now) });
        }
        let name = SharedString::from(now.tv.name.to_string());
        if before.as_deref().is_some_and(|before| self.is_taken_over(before, &now)) {
            self.say_of_tv(format!("Somebody else picked a video on {name}"), cx);
        }
        if now.stage != Stage::Reconnecting {
            self.tvs.trouble = None;
        } else if self.tvs.trouble.is_none() {
            self.tvs.trouble = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TROUBLE_AFTER).await;
                let _ = this.update(cx, |this, cx| {
                    this.say_of_tv(format!("The connection to {name} is gone. Trying again..."), cx);
                });
            }));
        }
        let playing: Vec<_> = now.playback.iter().map(|playback| playback.video.id).collect();
        self.tvs.now = Some(now);
        // Anyone in the room can have started it, so the account isn't told.
        self.look_up(&playing, true, cx);
        self.go_on_with_wish(cx);
    }

    fn is_taken_over(&self, before: &Connection, now: &Connection) -> bool {
        let (Some(was), Some(is)) = (&before.playback, &now.playback) else { return false };
        let is_over = was.phase == Phase::Ended || was.length.is_some_and(|all| was.position_now() + END >= all);
        let is_own_turn = self.tvs.turned_at.is_some_and(|at| at.elapsed() < TURN_TIME);
        let was_there = before.has_answered && before.stage == Stage::Connected;
        was_there && self.tvs.sent.has(was.video.id) && !self.tvs.sent.has(is.video.id) && !is_over && !is_own_turn
    }

    fn on_tv_gone(&mut self, tv: &Tv, problem: Option<Problem>, cx: &mut Context<Self>) {
        // Another one may be on its way already.
        if self.tvs.now.as_ref().is_some_and(|now| now.tv.id == tv.id) {
            self.tvs.now = None;
            self.tvs.trouble = None;
            self.tvs.is_resting = false;
        }
        if let Some(problem) = problem {
            self.tvs.wish = None;
            self.say_of_tv(explain(problem, Some(&tv.name)), cx);
        }
    }

    fn say_of_tv(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if self.presence.is_on_screen() {
            cx.emit(ComputerEvent::Say(text));
        } else {
            self.tvs.unread = Some(text);
        }
    }

    // The linked ones first, and then those that were found while a list was open.
    pub fn tvs(&self) -> &[Tv] {
        &self.tvs.all
    }

    pub fn tv_state(&self, tv: &Tv) -> Option<&'static str> {
        let now = self.tvs.now.as_ref().filter(|now| now.tv.id == tv.id)?;
        Some(if now.stage == Stage::Connected { "Connected" } else { "Connecting..." })
    }

    pub fn has_tv(&self) -> bool {
        self.tvs.now.is_some()
    }

    pub fn tv_name(&self, id: TvId) -> SharedString {
        let tv = self.tvs.all.iter().find(|tv| tv.id == id);
        tv.map_or_else(|| "The TV".into(), |tv| tv.name.to_string().into())
    }

    // A video can go there without waiting for the TV.
    pub(super) fn connected_tv(&self) -> Option<(Target, SharedString)> {
        let tv = &self.tvs.now.as_ref()?.tv;
        Some((Target::Tv(tv.id), self.tv_name(tv.id)))
    }

    fn shown_tv(&self, has_own_video: bool) -> Option<&Connection> {
        self.tvs.now.as_deref().filter(|_| self.tvs.is_followed || !has_own_video)
    }

    pub(super) fn tv_elsewhere(&self, has_own_video: bool) -> Option<Elsewhere> {
        let now = self.shown_tv(has_own_video)?;
        let playback = now.playback.clone()?;
        let video = self.titles.get(playback.video.id);
        Some(Elsewhere {
            target: Target::Tv(now.tv.id),
            name: self.tv_name(now.tv.id),
            title: video.map(|video| video.title.clone()),
            picture: video.and_then(|video| video.thumbnail.clone()),
            playback,
            queue: Arc::new(now.queue.clone()),
            is_chosen: true,
            is_connecting: now.stage != Stage::Connected,
            has_volume: now.has_volume,
            can_skip_ad: now.can_skip_ad,
        })
    }

    pub fn idle_tv(&self, has_own_video: bool) -> Option<IdleTv> {
        let now = self.shown_tv(has_own_video).filter(|now| now.playback.is_none())?;
        Some(IdleTv { name: self.tv_name(now.tv.id), is_connecting: now.stage != Stage::Connected })
    }

    pub(super) fn tv_queue(&self, tv: TvId) -> Option<&Queue> {
        self.tvs.now.as_ref().filter(|now| now.tv.id == tv).map(|now| &now.queue)
    }

    pub(super) fn tv_playback(&self) -> Option<&Playback> {
        self.tvs.now.as_ref()?.playback.as_ref()
    }
}

// Finding them, and linking one by its code.
impl Computers {
    // To call once for each sheet that opens, with `stop_looking_for_tvs` after it.
    pub fn look_for_tvs(&mut self, cx: &mut Context<Self>) {
        self.tvs.lists += 1;
        self.settle_search(cx);
    }

    pub fn stop_looking_for_tvs(&mut self, cx: &mut Context<Self>) {
        self.tvs.lists = self.tvs.lists.saturating_sub(1);
        self.settle_search(cx);
    }

    pub(super) fn settle_search(&mut self, cx: &mut Context<Self>) {
        let is_seen = self.tvs.lists > 0 && self.presence.is_on_screen();
        let is_wanted = is_seen && self.presence.is_on_network() && self.tvs.has_finders;
        if is_wanted == self.tvs.search.is_some() {
            return;
        }
        self.tvs.is_late = false;
        self.tvs.patience = None;
        self.tvs.search = self.tvs.cast.as_ref().filter(|_| is_wanted).map(|cast| (cast.search(), Hearing::start()));
        if self.tvs.search.is_some() {
            self.tvs.patience = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SEARCH_PATIENCE).await;
                let _ = this.update(cx, |this, cx| {
                    this.tvs.is_late = true;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    pub fn looking(&self) -> Looking {
        match self.presence.is_on_network() {
            false => Looking::NoNetwork,
            true if self.tvs.is_late => Looking::Late,
            true => Looking::Early,
        }
    }

    // Returns false for what can't be a code.
    pub fn link_tv(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let (Some(cast), Some(code)) = (&self.tvs.cast, TvCode::parse(text)) else { return false };
        cast.link(code);
        self.tvs.linking = Some(Linking::Asking);
        cx.notify();
        true
    }

    // Nobody waits for it any more if that was closed.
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

    pub fn remove_tv(&self, tv: TvId) {
        if let Some(cast) = &self.tvs.cast {
            cast.remove(tv);
        }
    }
}

// Playing there.
impl Computers {
    // Shows and controls what the TV plays already.
    pub fn join_tv(&mut self, tv: TvId, cx: &mut Context<Self>) {
        self.tvs.is_followed = true;
        self.tvs.was_just_joined = true;
        self.connect_tv(tv, cx);
    }

    fn connect_tv(&mut self, tv: TvId, cx: &mut Context<Self>) {
        self.choice.choose(None);
        if let Some(cast) = &self.tvs.cast {
            cast.connect(tv);
        }
        cx.notify();
    }

    // `doubtful` are the videos that nobody here knows to be public, with the open one.
    pub fn cast(&mut self, tv: TvId, doubtful: Vec<VideoId>, cx: &mut Context<Self>) {
        self.tvs.wish = Some(Wish { tv, answers: Answers::default(), check: None });
        self.connect_tv(tv, cx);
        self.ask_about(doubtful, cx);
        if self.tvs.now.as_ref().is_none_or(|now| now.tv.id != tv) {
            self.say_of_tv(format!("Connecting to {}...", self.tv_name(tv)), cx);
        }
        self.go_on_with_wish(cx);
    }

    // Until these are answered, nothing goes to the TV.
    pub fn ask_about(&mut self, doubtful: Vec<VideoId>, cx: &mut Context<Self>) {
        let Some(wish) = &mut self.tvs.wish else { return };
        wish.answers.expect(&doubtful);
        let check = ask_audience(&self.backend, doubtful, false);
        wish.check = Some(cx.spawn(async move |this, cx| {
            let answers = check.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if let Some(wish) = &mut this.tvs.wish {
                    wish.answers.learn(answers);
                    wish.check = None;
                    this.go_on_with_wish(cx);
                }
            });
        }));
    }

    fn go_on_with_wish(&self, cx: &mut Context<Self>) {
        let Some(wish) = self.tvs.wish.as_ref().filter(|wish| wish.check.is_none()) else { return };
        let is_there = |now: &Arc<Connection>| now.stage == Stage::Connected && now.tv.id == wish.tv;
        if self.tvs.now.as_ref().is_some_and(is_there) {
            cx.emit(ComputerEvent::TvReady);
        }
    }

    // Whether what is open here still has to go to a TV.
    pub fn has_wish(&self) -> bool {
        self.tvs.wish.is_some()
    }

    // Nothing while no video waits for a TV.
    pub fn judge(&self, open: VideoId, doubtful: &[VideoId], is_shown_as_public: bool, cx: &App) -> Option<Verdict> {
        let sends_unlisted = cx.global::<Settings>().unlisted_on_tv;
        Some(self.tvs.wish.as_ref()?.answers.judge(open, doubtful, is_shown_as_public, sends_unlisted))
    }

    // It's only sent after a yes, and then all of it begins anew.
    pub fn ask_about_unlisted(&mut self, cx: &mut Context<Self>) {
        let Some(tv) = self.tvs.wish.as_ref().map(|wish| wish.tv) else { return };
        self.drop_wish(cx);
        Self::confirm_unlisted(Again::Cast(tv), cx);
    }

    fn confirm_unlisted(again: Again, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let play = move |_: &mut Window, cx: &mut App| {
            Settings::change(|settings| settings.unlisted_on_tv = true, cx);
            let _ = this.update(cx, |this, cx| match again.clone() {
                Again::Cast(tv) => this.send_to(Target::Tv(tv), cx),
                Again::Send { tv, video, command, done } => this.send_when_allowed(tv, video, command, done, cx),
            });
        };
        let menu = Menu {
            title: Some(UNLISTED_TITLE.get().into()),
            note: Some(UNLISTED.get().into()),
            entries: vec![
                Entry::new(Icon::Devices, PLAY_ON_TV.get(), Rc::new(play)),
                Entry::new(Icon::Close, word(Word::Cancel, cx), Rc::new(|_, _| {})),
            ],
            ..Menu::default()
        };
        Sheet::ask(menu, cx);
    }

    // The person wants it to stay here. A TV that was only connected for it is let go.
    pub fn drop_wish(&mut self, cx: &mut Context<Self>) {
        if self.tvs.wish.take().is_some() && (self.tv_playback().is_none() || !self.tvs.is_followed) {
            self.leave_tv(cx);
        }
        self.settle_tv(cx);
    }

    pub fn keep_off_tv(&mut self, audience: Audience, cx: &mut Context<Self>) {
        self.say_of_tv(refusal(audience), cx);
        self.drop_wish(cx);
    }

    // Everything in it has to be allowed there.
    pub fn start_on_tv(&mut self, start: Start, cx: &mut Context<Self>) {
        self.tvs.wish = None;
        self.tvs.is_followed = true;
        self.tvs.sent.note([start.video].into_iter().chain(start.queue.videos.iter().map(|video| video.id)));
        self.send_to_tv(TvCommand::Open(start));
        if !self.presence.is_on_screen() {
            self.tvs.lets_go = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(START_TIME).await;
                let _ = this.update(cx, |this, cx| this.settle_tv(cx));
            }));
        }
        cx.notify();
    }

    fn send_to_tv(&self, command: TvCommand) {
        if let Some(cast) = &self.tvs.cast {
            cast.command(command);
        }
    }

    // Only after YouTube has said who can see it. Then it says `done`.
    fn send_when_allowed(
        &self,
        tv: TvId,
        video: VideoId,
        command: TvCommand,
        done: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let answers = ask_audience(&self.backend, vec![video], false);
        cx.spawn(async move |this, cx| {
            let answers = answers.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                // Another one may be connected by now, or none.
                if this.tvs.now.as_ref().is_none_or(|now| now.tv.id != tv) {
                    return;
                }
                match judge_one(video, answers, cx.global::<Settings>().unlisted_on_tv) {
                    Verdict::Goes(_) => {}
                    Verdict::Confirm => {
                        return Self::confirm_unlisted(Again::Send { tv, video, command, done }, cx);
                    }
                    Verdict::Stays(audience) => return this.say_of_tv(refusal(audience), cx),
                    Verdict::LookUp(_) => return,
                }
                if let TvCommand::Open(start) = command {
                    return this.start_on_tv(start, cx);
                }
                this.tvs.sent.note([video]);
                this.send_to_tv(command);
                if let Some(done) = done {
                    this.say_of_tv(done, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn play_on_tv(&mut self, tv: TvId, video: VideoId, cx: &mut Context<Self>) {
        // What the TV has in its queue is there for everybody already.
        let place = self.tv_queue(tv).and_then(|queue| queue.videos.iter().position(|queued| queued.id == video));
        if let Some((place, queue)) = place.zip(self.tv_queue(tv).cloned()) {
            let queue = Queue { current: Some(place), next: place + 1, ..queue };
            return self.start_on_tv(Start { queue, ..Start::video(video) }, cx);
        }
        self.send_when_allowed(tv, video, TvCommand::Open(Start::video(video)), None, cx);
    }

    pub(super) fn queue_on_tv(&mut self, tv: TvId, video: VideoId, is_next: bool, cx: &mut Context<Self>) {
        let name = self.tv_name(tv);
        let (command, done) = match is_next {
            true => (TvCommand::PlayNext(video), format!("Plays next on {name}")),
            false => (TvCommand::AddToQueue(video), format!("Added to the queue on {name}")),
        };
        self.send_when_allowed(tv, video, command, Some(done.into()), cx);
    }

    pub(super) fn command_tv(&mut self, command: &Command) {
        if matches!(command, Command::Next { .. } | Command::Previous { .. }) {
            self.tvs.turned_at = Some(Instant::now());
        }
        let volume = self.tv_playback().map_or(0, |playback| playback.volume);
        if let Some(command) = self.tvs.keys.translate(command, volume) {
            self.send_to_tv(command);
        }
    }

    pub fn skip_ad_on_tv(&self) {
        self.send_to_tv(TvCommand::SkipAd);
    }

    // The TV stops, and this phone goes on.
    pub(super) fn take_from_tv(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.tvs.now.clone() else { return };
        let Some(playback) = now.playback.as_ref().map(taken_from) else { return };
        self.send_to_tv(TvCommand::Pause);
        self.leave_tv(cx);
        // A TV that was only given one video would empty the queue here.
        let queue = Some(now.queue.clone()).filter(|queue| queue.videos.len() > 1);
        cx.emit(ComputerEvent::GoOn { playback, queue });
    }

    // It plays on.
    pub fn leave_tv(&mut self, cx: &mut Context<Self>) {
        if let Some(cast) = &self.tvs.cast {
            cast.disconnect();
        }
        self.tvs.now = None;
        self.tvs.wish = None;
        self.tvs.trouble = None;
        self.tvs.is_followed = false;
        self.tvs.is_resting = false;
        cx.notify();
    }
}

// When the phone is there for the TV.
impl Computers {
    // Whoever starts a video here is done with the TV for now. It comes back once nothing is open here.
    pub(super) fn note_own_video(&mut self, playback: Option<&Playback>) {
        let playing = playback.filter(|playback| playback.phase.is_active()).map(|playback| playback.video.id);
        if playing != self.tvs.playing_here {
            self.tvs.playing_here = playing;
            self.tvs.is_followed &= playing.is_none() || self.tvs.was_just_joined;
        }
        self.tvs.was_just_joined = false;
    }

    // Lets go of the TV once nobody sees the app, and is there again at once afterwards. What is still on its way there
    // arrives first.
    pub(super) fn settle_tv(&mut self, cx: &mut Context<Self>) {
        let is_on_screen = self.presence.is_on_screen();
        if is_on_screen {
            self.tvs.lets_go = None;
            if let Some(unread) = self.tvs.unread.take() {
                cx.emit(ComputerEvent::Say(unread));
            }
        }
        let is_resting = !is_on_screen && self.tvs.now.is_some() && self.tvs.wish.is_none();
        if is_resting == self.tvs.is_resting {
            return;
        }
        self.tvs.is_resting = is_resting;
        self.tvs.trouble = None;
        if let Some(cast) = &self.tvs.cast {
            if is_resting { cast.rest() } else { cast.wake() }
        }
    }

    // The connection of the last network would only be given up after a long silence.
    pub(super) fn renew_tv(&self) {
        if let Some(cast) = self.tvs.cast.as_ref().filter(|_| self.tvs.now.is_some() && !self.tvs.is_resting) {
            cast.rest();
            cast.wake();
        }
    }
}
