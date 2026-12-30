mod preview;
mod shown;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};
use ferristube_extension::Value;
use ferristube_overlay::{Choices, INFO, PORT, Picture, Playing, Server, StartError, TitleFile, free_port, new_key};
use futures::AsyncReadExt;
use gpui::http_client::{AsyncBody, HttpClient};
use gpui::{App, Global, Task};
use tokio::time::timeout;

pub use self::preview::preview;
use self::shown::Shown;
use crate::backend::Backend;
use crate::discord::{Moment, Shareable, Source};
use crate::extensions::Extensions;
use crate::secrets::Secrets;
use crate::settings::{Folders, Settings};
use crate::streamer::Streamer;

// Kept with the sign-in, so that it's neither in the settings file nor in a backup.
const KEY: &str = "key";
const PATIENCE: Duration = Duration::from_secs(10);
pub const LARGEST_PICTURE: u64 = 2 << 20;

// Tells OBS and other programs what plays. Observe it as a global to hear whether they can ask for it.
pub struct Overlay {
    // Nothing while it's switched off.
    choices: Option<Choices>,
    // What the server has, or is about to have.
    wanted: Option<(u16, Arc<str>)>,
    server: Option<Server>,
    state: Status,
    start: Option<Task<()>>,
    shown: Option<Shown>,
    // Counts up, so that the page asks for each one.
    pictures: u64,
    picture: Option<Task<()>>,
    file: TitleFile,
    written: Option<String>,
    // Empties the file when the page fades out.
    fade: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    Starting,
    Ready,
    // Another program has the port. This one is free.
    Taken(Option<u16>),
    // Its address couldn't be read, or something else went wrong.
    Failed,
}

impl Global for Overlay {}

impl Overlay {
    pub fn start(cx: &mut App) {
        let file = TitleFile::new(cx.global::<Folders>().settings.with_file_name("now-playing.txt"));
        cx.set_global(Self {
            choices: None,
            wanted: None,
            server: None,
            state: Status::Off,
            start: None,
            shown: None,
            pictures: 0,
            picture: None,
            file,
            written: None,
            fade: None,
        });
        cx.observe_global::<Extensions>(Self::follow).detach();
        cx.observe_global::<Secrets>(Self::follow).detach();
        cx.observe_global::<Streamer>(Self::disguise).detach();
        cx.on_app_quit(|cx| {
            Self::write_title(None, cx);
            async {}
        })
        .detach();
        Secrets::load(INFO.id, KEY, cx);
        // An observer only hears what happens after this function, and a new key comes back through one.
        cx.defer(Self::follow);
    }

    fn follow(cx: &mut App) {
        let choices = cx.global::<Extensions>().overlay().copied();
        let key = cx.global::<Secrets>().get(INFO.id, KEY);
        let this = cx.global::<Self>();
        let was = this.choices;
        let Some(new) = choices else {
            if was.is_some() {
                Self::stop(cx);
            }
            return;
        };
        let has_problem = cx.global::<Secrets>().problem(INFO.id, KEY).is_some();
        if key.is_none() && cx.global::<Secrets>().is_known(INFO.id, KEY) && !has_problem {
            // This comes back here with the key.
            return Self::renew(cx);
        }
        let wanted = key.map(|key| (new.port, key));
        if was == choices && this.wanted == wanted {
            return;
        }
        let is_moved = this.wanted != wanted;
        let this = cx.global_mut::<Self>();
        this.choices = choices;
        if is_moved {
            this.wanted = wanted;
            Self::open(cx);
        } else if let Some(server) = &this.server {
            server.show_look(new.look);
        }
        if has_problem && cx.global::<Self>().wanted.is_none() {
            cx.global_mut::<Self>().state = Status::Failed;
        }
        if was.is_none_or(|was| was.look.has_picture != new.look.has_picture) {
            Self::load_picture(cx);
        }
        Self::update_title(cx);
    }

    // For when Streamer mode turns on or off.
    fn disguise(cx: &mut App) {
        let Some(mut shown) = cx.global_mut::<Self>().shown.take() else { return };
        shown.disguise(cx);
        let this = cx.global_mut::<Self>();
        if let Some(server) = &this.server {
            server.show(Some(shown.playing.clone()));
        }
        this.shown = Some(shown);
        Self::update_title(cx);
    }

    fn stop(cx: &mut App) {
        Self::write_title(None, cx);
        let this = cx.global_mut::<Self>();
        this.choices = None;
        this.wanted = None;
        this.server = None;
        this.state = Status::Off;
        this.start = None;
        this.shown = None;
        this.picture = None;
        this.fade = None;
    }

    // Also once more, after another program has given the port back.
    pub fn open(cx: &mut App) {
        let this = cx.global_mut::<Self>();
        // The same port can only be taken again once it's free.
        this.server = None;
        this.start = None;
        let (Some((port, key)), Some(choices)) = (this.wanted.clone(), this.choices) else { return };
        this.state = Status::Starting;
        let started = cx.global::<Backend>().run(async move {
            Ok(match Server::start(port, key, choices.look).await {
                Ok(server) => Ok(server),
                Err(StartError::Taken) => Err(Status::Taken(free_port(port).await)),
                Err(StartError::Other(error)) => {
                    log::error!("the overlay didn't start: {error}");
                    Err(Status::Failed)
                }
            })
        });
        let start = cx.spawn(async move |cx| {
            let started = started.await.unwrap_or(Err(Status::Failed));
            cx.update(|cx| {
                let this = cx.global_mut::<Self>();
                this.start = None;
                match started {
                    Ok(server) => {
                        if let Some(choices) = this.choices {
                            server.show_look(choices.look);
                        }
                        server.show(this.shown.as_ref().map(|shown| shown.playing.clone()));
                        this.server = Some(server);
                        this.state = Status::Ready;
                        Self::load_picture(cx);
                    }
                    Err(state) => this.state = state,
                }
            });
        });
        cx.global_mut::<Self>().start = Some(start);
    }

    // The old address stops working.
    pub fn renew(cx: &mut App) {
        Secrets::save(INFO.id, KEY, new_key(), cx);
    }

    pub fn take_port(port: u16, cx: &mut App) {
        let port = Value::Choice(port.to_string());
        Extensions::change(&INFO, |choices| choices.options.set(PORT, port), cx);
        cx.global::<Settings>().save(cx);
    }

    pub fn status(&self) -> Status {
        self.state
    }

    // Never on screen, because whoever knows it can see what plays.
    pub fn address(&self) -> Option<String> {
        let (port, key) = self.wanted.as_ref()?;
        Some(format!("http://127.0.0.1:{port}/{key}/"))
    }

    pub fn title_file(&self) -> &TitleFile {
        &self.file
    }

    pub fn choices(&self) -> Option<&Choices> {
        self.choices.as_ref()
    }

    fn load_picture(cx: &mut App) {
        let this = cx.global_mut::<Self>();
        this.picture = None;
        if let Some(server) = &this.server {
            server.show_picture(None);
        }
        let has_picture = this.choices.is_some_and(|choices| choices.look.has_picture) && this.server.is_some();
        let Some(video_id) = this.shown.as_ref().filter(|_| has_picture).map(|shown| shown.video_id.clone()) else {
            return;
        };
        this.pictures += 1;
        let number = this.pictures;
        let client = cx.http_client();
        let address = format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg");
        let loaded =
            cx.global::<Backend>().run(async move { timeout(PATIENCE, load_picture(&*client, &address)).await? });
        let task = cx.spawn(async move |cx| {
            let loaded = loaded.await;
            cx.update(|cx| {
                let picture = match loaded {
                    Ok(bytes) => Picture::new(number, bytes),
                    Err(error) => {
                        log::warn!("the overlay has no picture: {error:#}");
                        None
                    }
                };
                if let Some(server) = &cx.global::<Self>().server {
                    server.show_picture(picture);
                }
            });
        });
        cx.global_mut::<Self>().picture = Some(task);
    }

    fn update_title(cx: &mut App) {
        let this = cx.global::<Self>();
        let (shown, choices) = (this.shown.as_ref().map(|shown| shown.playing.clone()), this.choices);
        let writes = choices.is_some_and(|choices| choices.writes_title);
        let fade = match (&shown, choices.and_then(|choices| choices.look.fades_after)) {
            (Some(playing), Some(seconds)) if playing.is_paused && writes => {
                let wait = Duration::from_secs(seconds.into());
                Some(cx.spawn(async move |cx| {
                    cx.background_executor().timer(wait).await;
                    cx.update(|cx| Self::write_title(None, cx));
                }))
            }
            _ => None,
        };
        cx.global_mut::<Self>().fade = fade;
        Self::write_title(shown.filter(|_| writes), cx);
    }

    // Nothing empties the file, if there is something in it.
    fn write_title(playing: Option<Playing>, cx: &mut App) {
        let this = cx.global::<Self>();
        let title = playing.map(|playing| playing.title);
        let writes = this.choices.is_some_and(|choices| choices.writes_title);
        // A file that this start hasn't touched can still have a title from one that was cut off.
        let is_same = this.written.as_deref() == Some(title.as_deref().unwrap_or_default());
        if is_same || (!writes && this.written.is_none()) {
            return;
        }
        let (file, title) = (this.file.clone(), title.unwrap_or_default());
        cx.global_mut::<Self>().written = Some(title.clone());
        let backend = cx.global::<Backend>();
        backend.finish(backend.run_blocking(move || file.write(&title)));
    }
}

pub async fn load_picture(client: &dyn HttpClient, address: &str) -> Result<Vec<u8>> {
    let mut response = client.get(address, AsyncBody::empty(), true).await?;
    ensure!(response.status().is_success(), "the answer was {}", response.status());
    let mut picture = Vec::new();
    response.body_mut().take(LARGEST_PICTURE).read_to_end(&mut picture).await?;
    Ok(picture)
}

// Cheap enough for every tick of a player. `now` is where it is and whether it's paused, or nothing if there is
// nothing to show.
pub fn show(source: Source, now: Option<(&Shareable, Moment, bool)>, cx: &mut App) {
    let this = cx.global::<Overlay>();
    if this.choices.is_none() {
        return;
    }
    // Whoever opened a Short from a link may be the only one who knows it.
    let Some((video, moment, is_paused)) = now.filter(|(video, ..)| video.is_named) else {
        if this.shown.as_ref().is_some_and(|shown| shown.source == source) {
            let this = cx.global_mut::<Overlay>();
            this.shown = None;
            this.picture = None;
            if let Some(server) = &this.server {
                server.show(None);
            }
            Overlay::update_title(cx);
        }
        return;
    };
    if this.shown.as_ref().is_some_and(|shown| shown.is_still(video, moment, is_paused)) {
        return;
    }
    let is_other = this.shown.as_ref().is_none_or(|shown| shown.video_id != video.video_id);
    let shown = Shown::new(source, video, moment, is_paused, cx);
    let this = cx.global_mut::<Overlay>();
    if let Some(server) = &this.server {
        if is_other {
            server.show_picture(None);
        }
        server.show(Some(shown.playing.clone()));
    }
    this.shown = Some(shown);
    if is_other {
        Overlay::load_picture(cx);
    }
    Overlay::update_title(cx);
}
