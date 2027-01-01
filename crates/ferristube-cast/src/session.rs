use std::collections::VecDeque;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::Result;
use ferristube_link::{Playback, Queue, VideoId};
use futures::FutureExt;
use futures::future::{BoxFuture, OptionFuture};
use reqwest::Client;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::command::Command;
use crate::finder::Door;
use crate::frames::Frames;
use crate::lounge::{Channel, Fault, Lounge, QUIET};
use crate::message::Message;
use crate::problem::Problem;
use crate::screen::ScreenId;
use crate::state::State;
use crate::tv::Stage;
use crate::{chromecast, dial};

const MAX_WAITING: usize = 64;
// How long YouTube on the TV may take until it says hello.
const SCREEN_PATIENCE: Duration = Duration::from_secs(15);
// What the person pressed this long ago isn't wanted any more.
const STALE: Duration = Duration::from_secs(15);
const LAST_WORDS: Duration = Duration::from_secs(4);
const FIRST_TRIES: u32 = 3;
const LOST_PATIENCE: Duration = Duration::from_secs(180);
const LONGEST_PAUSE: Duration = Duration::from_secs(20);
// A connection that held this long was a good one.
const STEADY: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_secs(2);
const MAX_SHORT: u32 = 6;
// No TV has more to say than this.
const BETWEEN: Duration = Duration::from_millis(50);

pub enum Aim {
    Screen(ScreenId),
    // It was connected before, so the person is told that it comes back.
    Again(ScreenId),
    Door(Door),
}

pub enum Update {
    // Which one it is, once a TV on the network has said it.
    Screen(ScreenId),
    Now {
        stage: Stage,
        playback: Option<Playback>,
        has_answered: bool,
        queue: Queue,
        has_volume: bool,
        can_skip_ad: bool,
    },
    // Nothing went wrong if the person ended it.
    Ended(Option<Problem>),
}

// What has to wait until the video plays.
struct Later {
    video: VideoId,
    commands: Vec<Command>,
}

enum Ending {
    // The person is done.
    Stopped,
    Closed,
    Fault(Fault),
}

// The connection to one TV, from opening YouTube there to the end. It's over once nobody can send it commands.
pub struct Session {
    pub lounge: Arc<Lounge>,
    pub local: Client,
    pub commands: Receiver<Command>,
    pub updates: Sender<Update>,
    state: State,
    stage: Stage,
    waiting: VecDeque<(Command, Instant)>,
    later: Option<Later>,
    was_connected: bool,
}

impl Session {
    pub fn new(lounge: Arc<Lounge>, local: Client, commands: Receiver<Command>, updates: Sender<Update>) -> Self {
        Self {
            lounge,
            local,
            commands,
            updates,
            state: State::new(),
            stage: Stage::Connecting,
            waiting: VecDeque::new(),
            later: None,
            was_connected: false,
        }
    }

    pub async fn run(mut self, aim: Aim) {
        let problem = self.go(aim).await.err();
        let _ = self.updates.send(Update::Ended(problem)).await;
    }

    async fn tell(&self) {
        let _ = self
            .updates
            .send(Update::Now {
                stage: self.stage,
                playback: self.state.playback(),
                has_answered: self.state.has_answered,
                queue: self.state.queue(),
                has_volume: self.state.has_volume(),
                can_skip_ad: self.state.can_skip_ad(),
            })
            .await;
    }

    fn take(&mut self, command: Command) {
        if let Command::Open(start) = &command {
            self.state.expect(start);
            let captions = start.captions.clone();
            let captions = captions.map(|language| Command::Captions { video: start.video, language: Some(language) });
            let speed = (start.speed != 1.0).then_some(Command::Speed(start.speed));
            self.later = Some(Later { video: start.video, commands: speed.into_iter().chain(captions).collect() });
            // They were about what played before.
            self.waiting.clear();
        }
        if let Some((last, since)) = self.waiting.back_mut()
            && command.replaces(last)
        {
            (*last, *since) = (command, Instant::now());
        } else if self.waiting.len() < MAX_WAITING {
            self.waiting.push_back((command, Instant::now()));
        }
    }

    // Nothing if the person is done before it is.
    async fn meanwhile<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        let mut work = pin!(work);
        loop {
            tokio::select! {
                done = &mut work => return Some(done),
                command = self.commands.recv() => self.take(command?),
            }
        }
    }

    async fn go(&mut self, aim: Aim) -> Result<(), Problem> {
        if matches!(aim, Aim::Again(_)) {
            self.was_connected = true;
            self.stage = Stage::Reconnecting;
        }
        self.tell().await;
        let is_new = matches!(aim, Aim::Door(_));
        let screen = match aim {
            Aim::Screen(screen) | Aim::Again(screen) => screen,
            Aim::Door(Door::Chromecast(address)) => match self.meanwhile(chromecast::open_youtube(address)).await {
                Some(screen) => screen?,
                None => return Ok(()),
            },
            Aim::Door(Door::Dial(youtube)) => {
                let (local, lounge) = (self.local.clone(), self.lounge.clone());
                match self.meanwhile(async move { dial::open_youtube(&local, &lounge, &youtube).await }).await {
                    Some(screen) => screen?,
                    None => return Ok(()),
                }
            }
        };
        if is_new {
            let _ = self.updates.send(Update::Screen(screen.clone())).await;
        }
        let mut token = None;
        let mut tries = 0;
        let mut lost_at = None;
        loop {
            let (lounge, known, of) = (self.lounge.clone(), token.clone(), screen.clone());
            let connect = async move {
                let token = match known {
                    Some(token) => token,
                    None => lounge.token(&of).await?,
                };
                Ok((token.clone(), lounge.connect(token).await?))
            };
            let mut connect = pin!(connect);
            let Some(connected) = self.meanwhile(connect.as_mut()).await else {
                // YouTube would keep a connection that nobody has said goodbye to.
                if let Ok(Ok((_, (channel, _)))) = timeout(LAST_WORDS, connect).await {
                    let _ = timeout(LAST_WORDS, self.lounge.leave(&channel)).await;
                }
                return Ok(());
            };
            let fault = match connected {
                Ok((key, (channel, messages))) => {
                    token = Some(key);
                    let since = Instant::now();
                    let fault = match self.serve(Arc::new(channel), messages).await {
                        Ending::Stopped => return Ok(()),
                        Ending::Closed if self.was_connected => return Err(Problem::Closed),
                        Ending::Closed => return Err(Problem::TvOff),
                        Ending::Fault(fault) => fault,
                    };
                    if since.elapsed() >= STEADY {
                        (tries, lost_at) = (0, None);
                    }
                    fault
                }
                Err(fault) => fault,
            };
            let is_offline = matches!(fault, Fault::Broken(_));
            match fault {
                Fault::Expired => token = None,
                // It may be the key as well.
                Fault::Unbound if tries > 0 => token = None,
                Fault::Unbound => {}
                Fault::Refused(status) => {
                    log::warn!("YouTube refuses the connection to the TV: {status}");
                    return Err(Problem::Refused);
                }
                Fault::Broken(error) => log::warn!("the connection to the TV broke: {error:#}"),
            }
            tries += 1;
            if !self.was_connected && tries >= FIRST_TRIES {
                return Err(if is_offline { Problem::Offline } else { Problem::Refused });
            }
            if lost_at.get_or_insert_with(Instant::now).elapsed() >= LOST_PATIENCE {
                return Err(Problem::Lost);
            }
            if self.was_connected {
                self.stage = Stage::Reconnecting;
                self.tell().await;
            }
            let pause = Duration::from_millis(500) * 2u32.saturating_pow(tries.min(8));
            if self.meanwhile(sleep(pause.min(LONGEST_PAUSE))).await.is_none() {
                return Ok(());
            }
        }
    }

    async fn serve(&mut self, connection: Arc<Channel>, first: Vec<Message>) -> Ending {
        self.state.has_screen = None;
        self.state.has_answered = false;
        first.iter().for_each(|message| self.state.hear(message));
        let (heard, mut hears) = channel(8);
        // Ends with this function.
        let mut listener = JoinSet::new();
        listener.spawn({
            let (lounge, connection) = (self.lounge.clone(), connection.clone());
            async move {
                let fault = listen(&lounge, &connection, &heard).await;
                let _ = heard.send(Err(fault)).await;
            }
        });
        self.waiting.push_front((Command::Ask, Instant::now()));
        let mut sending: Option<(Command, BoxFuture<'static, Result<(), Fault>>)> = None;
        let mut last_words: Option<Instant> = None;
        let mut without_screen: Option<Instant> = None;
        loop {
            if self.state.is_closed {
                return Ending::Closed;
            }
            if self.state.has_screen == Some(false) {
                without_screen.get_or_insert_with(|| Instant::now() + SCREEN_PATIENCE);
            } else {
                without_screen = None;
                if self.stage != Stage::Connected {
                    log::info!("connected to the TV");
                    self.stage = Stage::Connected;
                    self.was_connected = true;
                }
            }
            self.tell().await;
            while sending.is_none()
                && without_screen.is_none()
                && let Some((command, since)) = self.waiting.pop_front()
            {
                if since.elapsed() > STALE && !matches!(command, Command::Open(_)) {
                    continue;
                }
                let (lounge, connection, sent) = (self.lounge.clone(), connection.clone(), command.clone());
                sending = Some((command, async move { lounge.command(&connection, &sent).await }.boxed()));
            }
            if last_words.is_some() && sending.is_none() {
                break;
            }
            let answer = OptionFuture::from(sending.as_mut().map(|(_, answer)| answer));
            tokio::select! {
                command = self.commands.recv(), if last_words.is_none() => match command {
                    Some(command) => self.take(command),
                    None => last_words = Some(Instant::now() + LAST_WORDS),
                },
                Some(answer) = answer => {
                    let (command, _) = sending.take().expect("it has just answered");
                    let is_kept = match &answer {
                        Ok(()) => false,
                        Err(Fault::Refused(status)) => {
                            log::warn!("YouTube doesn't pass on a command to the TV: {status}");
                            false
                        }
                        // It never got there.
                        Err(Fault::Expired | Fault::Unbound) => true,
                        Err(Fault::Broken(_)) => command.is_repeatable(),
                    };
                    if is_kept {
                        self.waiting.push_front((command, Instant::now()));
                    }
                    match answer {
                        Ok(()) | Err(Fault::Refused(_)) => {}
                        Err(_) if last_words.is_some() => break,
                        Err(fault) => return Ending::Fault(fault),
                    }
                }
                said = hears.recv() => match said {
                    Some(Ok(messages)) => {
                        messages.iter().for_each(|message| self.state.hear(message));
                        if let Some(later) = self.later.take_if(|later| self.state.is_playing(later.video)) {
                            later.commands.into_iter().for_each(|command| self.take(command));
                        }
                    }
                    Some(Err(_)) | None if last_words.is_some() => break,
                    Some(Err(fault)) => {
                        // Nobody will hear whether the command arrived.
                        if let Some((command, _)) = sending.filter(|(command, _)| command.is_repeatable()) {
                            self.waiting.push_front((command, Instant::now()));
                        }
                        return Ending::Fault(fault);
                    }
                    None => return Ending::Fault(Fault::Unbound),
                },
                () = sleep_until(without_screen.unwrap_or_else(Instant::now)), if without_screen.is_some() => {
                    return Ending::Closed;
                }
                () = sleep_until(last_words.unwrap_or_else(Instant::now)), if last_words.is_some() => break,
            }
        }
        let _ = timeout(LAST_WORDS, self.lounge.leave(&connection)).await;
        Ending::Stopped
    }
}

// Asks for messages, again and again, as long as YouTube knows the connection.
async fn listen(lounge: &Lounge, channel: &Channel, heard: &Sender<Result<Vec<Message>, Fault>>) -> Fault {
    let mut short = 0;
    loop {
        let since = Instant::now();
        let mut answer = match lounge.listen(channel).await {
            Ok(answer) => answer,
            Err(fault) => return fault,
        };
        let mut frames = Frames::default();
        // An end without a word is the usual one, and so is an error in the middle.
        while let Ok(Ok(Some(part))) = timeout(QUIET, answer.chunk()).await {
            if let Err(error) = frames.push(&part) {
                return Fault::Broken(error);
            }
            loop {
                let mut messages = match frames.next() {
                    Ok(Some(messages)) => messages,
                    Ok(None) => break,
                    Err(error) => return Fault::Broken(error),
                };
                let last = channel.heard.load(Ordering::Relaxed);
                messages.retain(|message| message.id > last);
                let Some(newest) = messages.iter().map(|message| message.id).max() else { continue };
                channel.heard.store(newest, Ordering::Relaxed);
                if heard.send(Ok(messages)).await.is_err() {
                    return Fault::Unbound;
                }
                sleep(BETWEEN).await;
            }
        }
        short = if since.elapsed() < SHORT { short + 1 } else { 0 };
        if short > MAX_SHORT {
            return Fault::Unbound;
        }
        sleep(Duration::from_millis(250) * short).await;
    }
}

pub fn commands() -> (Sender<Command>, Receiver<Command>) {
    channel(MAX_WAITING)
}
