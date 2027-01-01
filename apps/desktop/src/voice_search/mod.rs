mod model;
mod render;

use std::time::Duration;

use ferristube_voice_sys::{Heard, LANGUAGES, Language, Listener, PERMISSION_PAGE, Problem, is_supported};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{App, Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Subscription, Task, Window};

pub use self::model::{ModelStage, VoiceModel};
use crate::backend::Backend;
use crate::dialog::{FrameKey, frame_key};
use crate::motion::Presence;
use crate::preferences::{List, Preferences};
use crate::settings::Settings;

const LEVEL_INTERVAL: Duration = Duration::from_millis(33);
// How much of the way to the new loudness the picture goes at once.
const LEVEL_STEP: f32 = 0.35;
const SMALLEST_CHANGE: f32 = 0.005;

// Listens to what someone wants to search for. The microphone is only on while this is open.
pub struct VoiceDialog {
    presence: Presence,
    stage: Stage,
    words: SharedString,
    level: f32,
    listener: Option<Listener>,
    // Hears from the listener.
    work: Option<Task<()>>,
    meter: Option<Task<()>>,
    microphone: FocusHandle,
    cancel: FocusHandle,
    other: FocusHandle,
    main: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    _model: Subscription,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    // The file is missing.
    Offer,
    Loading(u64),
    LoadFailed,
    // Nobody expects a microphone to turn on by itself after a long download.
    Ready,
    Starting,
    Listening,
    // The microphone is off already.
    Finishing,
    NothingHeard,
    NoMicrophone,
    NoPermission,
    // With its name, if that is known.
    UnknownLanguage(SharedString),
    Broken,
}

pub enum VoiceEvent {
    // Whatever makes a sound has to stop.
    Listening,
    Closed,
    Search(String),
    ChooseLanguage,
}

// What the setting asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Spoken {
    LikeYouTube,
    Detect,
    One(&'static Language),
}

const DETECT: &str = "auto";

impl Spoken {
    pub fn all() -> impl Iterator<Item = Self> {
        [Self::LikeYouTube, Self::Detect].into_iter().chain(LANGUAGES.iter().map(Self::One))
    }

    pub fn chosen(settings: &Settings) -> Self {
        match settings.voice_language.as_deref() {
            None => Self::LikeYouTube,
            Some(code) => Language::with_code(code).map_or(Self::Detect, Self::One),
        }
    }

    pub fn code(self) -> Option<String> {
        match self {
            Self::LikeYouTube => None,
            Self::Detect => Some(DETECT.to_owned()),
            Self::One(language) => Some(language.code.to_owned()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::LikeYouTube => "Same as YouTube's language",
            Self::Detect => "Detect while I speak",
            Self::One(language) => language.name,
        }
    }
}

impl EventEmitter<VoiceEvent> for VoiceDialog {}

impl VoiceDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            stage: Stage::Offer,
            words: SharedString::default(),
            level: 0.0,
            listener: None,
            work: None,
            meter: None,
            microphone: cx.focus_handle(),
            cancel: cx.focus_handle(),
            other: cx.focus_handle(),
            main: cx.focus_handle(),
            back: None,
            _model: cx.observe_in(&VoiceModel::of(cx), window, |this, _, window, cx| this.follow_model(window, cx)),
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_shown() || !is_supported() {
            return;
        }
        self.back = window.focused(cx);
        self.presence.set(true);
        match VoiceModel::of(cx).read(cx).stage {
            ModelStage::Ready => self.listen(window, cx),
            ModelStage::Loading(saved) => self.enter(Stage::Loading(saved), window, cx),
            ModelStage::Unknown | ModelStage::Missing | ModelStage::Failed => self.enter(Stage::Offer, window, cx),
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_shown() {
            return;
        }
        self.presence.set(false);
        self.stop_listening();
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.emit(VoiceEvent::Closed);
        cx.notify();
    }

    fn stop_listening(&mut self) {
        self.listener = None;
        self.work = None;
        self.meter = None;
        self.level = 0.0;
    }

    fn enter(&mut self, stage: Stage, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = stage;
        // The last one is what most people want.
        if let Some(stop) = self.stops().last() {
            window.focus(stop, cx);
        }
        cx.notify();
    }

    fn follow_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_shown() {
            return;
        }
        let stage = VoiceModel::of(cx).read(cx).stage;
        match (&self.stage, stage) {
            (Stage::Loading(_), ModelStage::Loading(saved)) => {
                self.stage = Stage::Loading(saved);
                cx.notify();
            }
            (Stage::Offer | Stage::LoadFailed, ModelStage::Loading(saved)) => {
                self.enter(Stage::Loading(saved), window, cx);
            }
            (Stage::Loading(_), ModelStage::Failed) => self.enter(Stage::LoadFailed, window, cx),
            (Stage::Loading(_), ModelStage::Missing) => self.enter(Stage::Offer, window, cx),
            (Stage::Offer | Stage::Loading(_), ModelStage::Ready) => self.enter(Stage::Ready, window, cx),
            _ => {}
        }
    }

    fn download(cx: &mut Context<Self>) {
        VoiceModel::of(cx).update(cx, VoiceModel::download);
    }

    fn stop_download(cx: &mut Context<Self>) {
        VoiceModel::of(cx).update(cx, VoiceModel::stop);
    }

    fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_listening();
        self.words = SharedString::default();
        self.enter(Stage::Starting, window, cx);
        cx.emit(VoiceEvent::Listening);
        let model = VoiceModel::of(cx).read(cx).file.clone();
        let language = Self::language(cx);
        self.work = Some(cx.spawn_in(window, async move |this, cx| {
            let language = match language.await {
                Ok(language) => language,
                Err(name) => {
                    let _ = this.update_in(cx, |this, window, cx| this.enter(Stage::UnknownLanguage(name), window, cx));
                    return;
                }
            };
            let (listener, mut heard) = Listener::start(model, language);
            if this.update(cx, |this, _| this.listener = Some(listener)).is_err() {
                return;
            }
            while let Some(heard) = heard.next().await {
                if this.update_in(cx, |this, window, cx| this.on_heard(heard, window, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    // Nothing is a language that has to be found out. The error is the name of one that can't be understood.
    fn language(cx: &mut Context<Self>) -> Task<Result<Option<&'static Language>, SharedString>> {
        let settings = cx.global::<Settings>();
        let code = match Spoken::chosen(settings) {
            Spoken::Detect => return Task::ready(Ok(None)),
            Spoken::One(language) => return Task::ready(Ok(Some(language))),
            Spoken::LikeYouTube => settings.language.clone(),
        };
        let name = Preferences::of(cx).read(cx).name(List::Language, cx);
        let backend = cx.global::<Backend>().clone();
        cx.background_spawn(async move {
            let code = match code {
                Some(code) => code,
                None => {
                    let youtube = backend.youtube.clone();
                    match backend.run(async move { youtube.language().await }).await {
                        Ok(code) => code,
                        Err(error) => {
                            log::warn!("voice search doesn't know YouTube's language: {error:#}");
                            return Ok(None);
                        }
                    }
                }
            };
            Language::of_youtube(&code).map(Some).ok_or(name)
        })
    }

    fn on_heard(&mut self, heard: Heard, window: &mut Window, cx: &mut Context<Self>) {
        match heard {
            Heard::Listening => {
                self.enter(Stage::Listening, window, cx);
                self.follow_level(cx);
            }
            Heard::Words(words) => {
                self.words = words.into();
                cx.notify();
            }
            Heard::Ended => self.finish(cx),
            Heard::Done(words) => {
                self.close(window, cx);
                cx.emit(VoiceEvent::Search(words));
            }
            Heard::Failed(problem) => {
                self.stop_listening();
                let stage = match problem {
                    Problem::NothingHeard => Stage::NothingHeard,
                    Problem::NoMicrophone => Stage::NoMicrophone,
                    Problem::NoPermission => Stage::NoPermission,
                    Problem::Other(error) => {
                        log::error!("voice search stopped: {error:#}");
                        Stage::Broken
                    }
                };
                self.words = SharedString::default();
                self.enter(stage, window, cx);
            }
        }
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if let Some(listener) = &self.listener {
            listener.finish();
        }
        self.meter = None;
        self.level = 0.0;
        self.stage = Stage::Finishing;
        cx.notify();
    }

    fn follow_level(&mut self, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        self.meter = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LEVEL_INTERVAL).await;
                let followed = this.update(cx, |this, cx| {
                    let change = this.listener.as_ref().map_or(0.0, Listener::level) - this.level;
                    if change.abs() > SMALLEST_CHANGE {
                        this.level += change * LEVEL_STEP;
                        cx.notify();
                    }
                });
                if followed.is_err() {
                    return;
                }
            }
        }));
    }

    fn press_microphone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.stage {
            Stage::Listening => self.finish(cx),
            Stage::NothingHeard => self.listen(window, cx),
            _ => {}
        }
    }

    fn open_permissions(cx: &App) {
        cx.open_url(PERMISSION_PAGE);
    }

    fn choose_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(VoiceEvent::ChooseLanguage);
    }

    // Where Tab goes, in order.
    fn stops(&self) -> Vec<&FocusHandle> {
        match self.stage {
            Stage::Starting | Stage::Finishing => vec![&self.cancel],
            Stage::Listening | Stage::NothingHeard => vec![&self.cancel, &self.microphone],
            Stage::NoPermission => vec![&self.cancel, &self.other, &self.main],
            _ => vec![&self.cancel, &self.main],
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match frame_key(event, &self.stops(), window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None => return,
        }
        cx.stop_propagation();
    }
}
