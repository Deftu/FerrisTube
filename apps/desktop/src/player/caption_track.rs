use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use ferristube_innertube::{CaptionLanguage, CaptionTrack, CaptionTracks, Captions, Player};
use futures::FutureExt;
use futures::future::BoxFuture;
use gpui::{App, Context, SharedString, Task};
use reqwest::Error as RequestError;

use super::caption_look::{CaptionLook, LookOption, SavedCaptions};
use super::captions::Overlay;
use super::feedback::Feedback;
use super::view::{PlayerView, Stage};
use crate::backend::Backend;
use crate::icons::Icon;
use crate::motion::{APPEAR, Transition, VANISH};
use crate::settings::Settings;
use crate::shortcuts::Shortcut;

const SAMPLE: &str = "Captions look like this";
const SAMPLE_TIME: Duration = Duration::from_secs(3);
const FAILURE_TIME: Duration = Duration::from_secs(5);
const SHOW_LINE: Duration = Duration::from_millis(250);
const HIDE_LINE: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
pub struct CaptionChoice {
    pub track: CaptionTrack,
    // The code and the name of a language.
    pub translation: Option<(String, String)>,
}

// A line of the list to pick captions from.
pub struct CaptionRow {
    pub name: SharedString,
    // Nothing is for "Off".
    pub choice: Option<CaptionChoice>,
    pub is_chosen: bool,
}

// Which captions show, and the ones that are loaded.
pub struct CaptionState {
    pub overlay: Rc<RefCell<Overlay>>,
    pub is_on: bool,
    // Of the line under the button.
    pub line: Transition,
    // Picked in the menu, for this video.
    picked: Option<CaptionChoice>,
    shown: Option<CaptionChoice>,
    loaded: Option<(CaptionChoice, Arc<Captions>)>,
    load: Option<Task<()>>,
    note: Option<Task<()>>,
}

impl CaptionChoice {
    pub fn name(&self) -> String {
        match &self.translation {
            Some((_, language)) => format!("{} >> {language}", self.track.name),
            None => self.track.name.clone(),
        }
    }

    fn is_same(&self, other: &Self) -> bool {
        self.track.id == other.track.id && self.translation == other.translation
    }

    // What fits the person's last choice, and what YouTube suggests otherwise.
    fn suggest(
        tracks: &CaptionTracks,
        audio: Option<&str>,
        saved: &SavedCaptions,
        takes_auto_generated: bool,
    ) -> Option<Self> {
        let of = |track: &CaptionTrack| Self { track: track.clone(), translation: None };
        let is_fine = |track: &&CaptionTrack| takes_auto_generated || !track.is_auto_generated;
        let default = tracks.default_for(audio).filter(is_fine).or_else(|| tracks.for_audio(audio).find(is_fine))?;
        let Some(wanted) = saved.language.as_deref() else { return Some(of(default)) };
        let find = |is_wanted: &dyn Fn(&str) -> bool| {
            let known = || tracks.for_audio(audio).filter(is_fine).filter(|track| is_wanted(&track.language));
            known().find(|track| !track.is_auto_generated).or_else(|| known().next())
        };
        // Any kind of English will do for someone who picked British English.
        let base = |language: &str| language.split('-').next().unwrap_or_default().to_owned();
        let wanted_base = base(wanted);
        if let Some(track) = find(&|language| language == wanted).or_else(|| find(&|it| base(it) == wanted_base)) {
            return Some(of(track));
        }
        let translation = tracks
            .translations
            .iter()
            .find(|language| saved.is_translated && default.is_translatable && language.code == wanted);
        let translation = translation.map(|language| (language.code.clone(), language.name.clone()));
        Some(Self { translation, ..of(default) })
    }
}

impl CaptionState {
    pub fn new(look: CaptionLook) -> Self {
        Self {
            overlay: Rc::new(RefCell::new(Overlay::new(look))),
            is_on: false,
            line: Transition::at(0.0),
            picked: None,
            shown: None,
            loaded: None,
            load: None,
            note: None,
        }
    }

    // For another video.
    pub fn clear(&mut self) {
        self.overlay.borrow_mut().clear();
        self.is_on = false;
        self.picked = None;
        self.shown = None;
        self.loaded = None;
        self.load = None;
        self.note = None;
    }

    // Nothing while they are off.
    pub fn choice(&self) -> Option<&CaptionChoice> {
        self.shown.as_ref().filter(|_| self.is_on)
    }

    pub fn rows(&self, tracks: &CaptionTracks, audio: Option<&str>) -> Vec<CaptionRow> {
        let current = self.choice();
        let mut rows = vec![CaptionRow { name: "Off".into(), choice: None, is_chosen: current.is_none() }];
        rows.extend(tracks.for_audio(audio).map(|track| CaptionRow {
            name: track.name.clone().into(),
            choice: Some(CaptionChoice { track: track.clone(), translation: None }),
            is_chosen: current.is_some_and(|it| it.track.id == track.id && it.translation.is_none()),
        }));
        let translated = current.filter(|choice| choice.translation.is_some());
        rows.extend(translated.map(|choice| CaptionRow {
            name: choice.name().into(),
            choice: Some(choice.clone()),
            is_chosen: true,
        }));
        rows
    }

    // What the current ones could be translated into. The website offers it once captions are on.
    pub fn translations(&self, tracks: &CaptionTracks) -> Vec<CaptionRow> {
        let Some(current) = self.choice().filter(|choice| choice.track.is_translatable) else { return Vec::new() };
        let chosen = current.translation.as_ref().map(|(code, _)| code);
        let row = |language: &CaptionLanguage| CaptionRow {
            name: language.name.clone().into(),
            is_chosen: chosen == Some(&language.code),
            choice: Some(CaptionChoice {
                track: current.track.clone(),
                translation: Some((language.code.clone(), language.name.clone())),
            }),
        };
        tracks.translations.iter().map(row).collect()
    }

    fn hide_note(&mut self) {
        if self.note.take().is_some() {
            self.overlay.borrow_mut().set_note(None);
        }
    }
}

// A view with a video that can have captions.
pub trait Captioned: Sized + 'static {
    fn captions(&self) -> &CaptionState;
    fn captions_mut(&mut self) -> &mut CaptionState;
    fn feedback_mut(&mut self) -> &mut Feedback;
    // The video, once it's there, and the audio track it plays.
    fn captioned(&self) -> Option<(&Arc<Player>, Option<&str>)>;
    // Whether the video itself is on screen, and not an ad before it.
    fn shows_captions(&self) -> bool;
    fn on_captions(&mut self, cx: &mut Context<Self>);

    fn captions_on_disk(&self, _id: &str, _cx: &Context<Self>) -> Option<BoxFuture<'static, Result<Captions>>> {
        None
    }

    fn has_captions(&self) -> bool {
        self.captioned().is_some_and(|(player, audio)| player.captions.for_audio(audio).next().is_some())
    }

    // Once the video starts, so that nothing loads during an ad.
    fn start_captions(&mut self, cx: &mut Context<Self>) {
        let Some((player, audio)) = self.captioned() else { return };
        let (tracks, saved) = (&player.captions, &cx.global::<Settings>().captions);
        let mut is_on = self.has_captions() && saved.is_on.unwrap_or_else(|| tracks.is_on_for(audio));
        let mut picked = None;
        if is_on && !saved.includes_auto_generated {
            picked = CaptionChoice::suggest(tracks, audio, saved, false);
            is_on = picked.is_some();
        }
        let state = self.captions_mut();
        state.is_on = is_on;
        state.picked = picked;
        self.follow_captions(cx);
    }

    // Another audio track can have other captions.
    fn follow_audio_track(&mut self, cx: &mut Context<Self>) {
        if !self.shows_captions() {
            return;
        }
        let Some((player, audio)) = self.captioned() else { return };
        let is_gone = self
            .captions()
            .picked
            .as_ref()
            .is_some_and(|picked| !player.captions.for_audio(audio).any(|track| track.id == picked.track.id));
        let has_captions = self.has_captions();
        let state = self.captions_mut();
        state.picked.take_if(|_| is_gone);
        state.is_on &= has_captions;
        self.follow_captions(cx);
    }

    // Loads what has to show now, unless it's there already.
    fn follow_captions(&mut self, cx: &mut Context<Self>) {
        let Some((player, audio)) = self.captioned() else { return };
        let (tracks, state) = (&player.captions, self.captions());
        let wanted = if state.is_on {
            let saved = &cx.global::<Settings>().captions;
            state.picked.clone().or_else(|| CaptionChoice::suggest(tracks, audio, saved, true))
        } else {
            tracks.forced_for(audio).map(|track| CaptionChoice { track: track.clone(), translation: None })
        };
        let line = if state.is_on { (1.0, SHOW_LINE, APPEAR) } else { (0.0, HIDE_LINE, VANISH) };
        let state = self.captions_mut();
        state.line.go(line.0, line.1, line.2);
        cx.notify();
        let is_same = match (&wanted, &state.shown) {
            (Some(wanted), Some(shown)) => wanted.is_same(shown),
            (None, None) => true,
            _ => false,
        };
        if is_same {
            return;
        }
        state.load = None;
        state.shown = wanted.clone();
        let loaded = state.loaded.as_ref();
        let loaded = loaded.filter(|(choice, _)| wanted.as_ref().is_some_and(|wanted| wanted.is_same(choice)));
        let captions = loaded.map(|(_, captions)| captions.clone());
        let is_loaded = captions.is_some();
        state.overlay.borrow_mut().set_captions(captions);
        if let Some(wanted) = wanted.filter(|_| !is_loaded) {
            self.load_captions(wanted, cx);
        }
    }

    fn load_captions(&mut self, choice: CaptionChoice, cx: &mut Context<Self>) {
        let Some((player, _)) = self.captioned() else { return };
        let backend = cx.global::<Backend>();
        let (youtube, player, wanted) = (backend.youtube.clone(), player.clone(), choice.clone());
        let saved = self.captions_on_disk(&wanted.track.id, cx);
        let load = backend.run(async move {
            if let Some(saved) = saved {
                return saved.await;
            }
            let language = wanted.translation.as_ref().map(|(code, _)| code.as_str());
            youtube.captions(&player, &wanted.track, language).await
        });
        self.captions_mut().load = Some(cx.spawn(async move |this, cx| {
            let captions = load.await;
            let _ = this.update(cx, |this, cx| {
                let state = this.captions_mut();
                state.load = None;
                match captions {
                    Ok(captions) => {
                        let captions = Arc::new(captions);
                        state.overlay.borrow_mut().set_captions(Some(captions.clone()));
                        state.loaded = Some((choice, captions));
                    }
                    Err(error) => this.on_failed_captions(&error, cx),
                }
                this.on_captions(cx);
            });
        }));
    }

    fn on_failed_captions(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        log::warn!("the captions didn't load: {error:#}");
        // Nobody asked for the ones that show while captions are off.
        if !self.captions().is_on {
            return;
        }
        let is_offline = error
            .chain()
            .any(|cause| cause.downcast_ref::<RequestError>().is_some_and(|error| error.status().is_none()));
        let message = if is_offline {
            "The captions didn't load. Check your connection and try again."
        } else {
            "YouTube didn't send the captions for this video."
        };
        // Off only for now: the next video tries again.
        let state = self.captions_mut();
        state.is_on = false;
        state.picked = None;
        state.shown = None;
        self.follow_captions(cx);
        self.show_caption_note(message, FAILURE_TIME, cx);
    }

    fn show_caption_note(&mut self, text: &str, time: Duration, cx: &mut Context<Self>) {
        let state = self.captions_mut();
        state.overlay.borrow_mut().set_note(Some(text));
        state.note = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| {
                this.captions_mut().hide_note();
                cx.notify();
            });
        }));
        cx.notify();
    }

    // Nothing switches them off.
    fn pick_captions(&mut self, choice: Option<CaptionChoice>, cx: &mut Context<Self>) {
        let state = self.captions_mut();
        state.hide_note();
        state.is_on = choice.is_some();
        if choice.is_some() {
            state.picked.clone_from(&choice);
        }
        let saved = &mut cx.global_mut::<Settings>().captions;
        saved.is_on = Some(choice.is_some());
        if let Some(choice) = &choice {
            let translation = choice.translation.as_ref().map(|(code, _)| code.clone());
            saved.is_translated = translation.is_some();
            saved.language = Some(translation.unwrap_or_else(|| choice.track.language.clone()));
        }
        cx.global::<Settings>().save(cx);
        self.follow_captions(cx);
    }

    fn toggle_captions(&mut self, cx: &mut Context<Self>) {
        if !self.shows_captions() || !self.has_captions() {
            return;
        }
        let state = self.captions_mut();
        state.hide_note();
        state.is_on = !state.is_on;
        cx.global_mut::<Settings>().captions.is_on = Some(state.is_on);
        cx.global::<Settings>().save(cx);
        self.follow_captions(cx);
    }

    // Returns false for keys that captions don't use.
    fn on_caption_key(&mut self, shortcut: Shortcut, is_held: bool, cx: &mut Context<Self>) -> bool {
        let is_ready = self.shows_captions() && self.has_captions();
        let (option, is_up, starts_over) = match shortcut {
            Shortcut::Captions if is_held => return true,
            Shortcut::Captions => {
                self.toggle_captions(cx);
                if is_ready {
                    self.feedback_mut().show(Icon::Captions, None);
                }
                return true;
            }
            Shortcut::CaptionOpacity => (LookOption::Opacity, true, true),
            Shortcut::CaptionWindow => (LookOption::WindowOpacity, true, true),
            Shortcut::LargerCaptions => (LookOption::Size, true, false),
            Shortcut::SmallerCaptions => (LookOption::Size, false, false),
            _ => return false,
        };
        if is_ready {
            self.change_look(|look| look.step(option, is_up, starts_over), cx);
        }
        true
    }

    fn change_look(&mut self, change: impl FnOnce(&mut CaptionLook), cx: &mut Context<Self>) {
        let look = &mut cx.global_mut::<Settings>().captions.look;
        change(look);
        let look = look.clone();
        self.captions().overlay.borrow_mut().set_look(look);
        cx.global::<Settings>().save(cx);
        self.show_caption_note(SAMPLE, SAMPLE_TIME, cx);
    }

    // Redraws when a caption or a word starts or ends.
    fn pass_captions(&self, position: f64, cx: &mut Context<Self>) {
        if self.shows_captions() && self.captions().overlay.borrow_mut().advance(position) {
            cx.notify();
        }
    }
}

impl Captioned for PlayerView {
    fn captions(&self) -> &CaptionState {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut CaptionState {
        &mut self.captions
    }

    fn feedback_mut(&mut self) -> &mut Feedback {
        &mut self.feedback
    }

    fn captioned(&self) -> Option<(&Arc<Player>, Option<&str>)> {
        Some((&self.content.as_ref()?.player, self.audio_track()))
    }

    fn shows_captions(&self) -> bool {
        matches!(self.stage, Stage::Video) && self.content.is_some()
    }

    fn on_captions(&mut self, cx: &mut Context<Self>) {
        self.wake(cx);
    }

    fn captions_on_disk(&self, id: &str, cx: &Context<Self>) -> Option<BoxFuture<'static, Result<Captions>>> {
        Some(self.saved_captions(id, cx)?.boxed())
    }
}

impl PlayerView {
    // What shows, or what would if they were on.
    pub(super) fn default_caption_track(&self, cx: &App) -> Option<CaptionTrack> {
        if let Some(choice) = &self.captions.shown {
            return Some(choice.track.clone());
        }
        let tracks = &self.content.as_ref()?.player.captions;
        Some(CaptionChoice::suggest(tracks, self.audio_track(), &cx.global::<Settings>().captions, true)?.track)
    }

    // For this video only. Does nothing if it has no such track.
    pub(super) fn show_captions(&mut self, wanted: Option<(&str, Option<&str>)>, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let tracks = &content.player.captions;
        self.captions.picked = match wanted {
            None => None,
            Some((id, translation)) => {
                let track = tracks.for_audio(self.audio_track()).find(|track| track.id == id);
                let translation = translation.map(|code| tracks.translations.iter().find(|it| it.code == code));
                let (Some(track), None | Some(Some(_))) = (track, translation) else { return };
                let translation = translation.flatten().map(|language| (language.code.clone(), language.name.clone()));
                Some(CaptionChoice { track: track.clone(), translation })
            }
        };
        self.captions.is_on = wanted.is_some();
        self.follow_captions(cx);
    }

    pub(super) fn caption_look(cx: &App) -> &CaptionLook {
        &cx.global::<Settings>().captions.look
    }
}
