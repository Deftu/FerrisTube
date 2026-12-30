use std::sync::Arc;

use anyhow::Result;
use ferristube_innertube::{CaptionTrack, Captions, Player};
use ferristube_ui::captions::{
    CaptionChoice, CaptionLook, CaptionState, CaptionStore, Captioned, LookOption, SavedCaptions,
};
use futures::FutureExt;
use futures::future::BoxFuture;
use gpui::{App, Context};

use super::feedback::Feedback;
use super::view::{PlayerView, Stage};
use crate::icons::Icon;
use crate::settings::Settings;
use crate::shortcuts::Shortcut;

impl CaptionStore for Settings {
    fn captions(&self) -> &SavedCaptions {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut SavedCaptions {
        &mut self.captions
    }

    fn save(&self, cx: &App) {
        Self::save(self, cx);
    }
}

// The keys that change the captions.
pub trait CaptionKeys: Captioned {
    fn feedback_mut(&mut self) -> &mut Feedback;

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
}

impl CaptionKeys for PlayerView {
    fn feedback_mut(&mut self) -> &mut Feedback {
        &mut self.feedback
    }
}

impl Captioned for PlayerView {
    type Store = Settings;

    fn captions(&self) -> &CaptionState {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut CaptionState {
        &mut self.captions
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
        if let Some(choice) = self.captions.shown() {
            return Some(choice.track.clone());
        }
        let tracks = &self.content.as_ref()?.player.captions;
        Some(CaptionChoice::suggest(tracks, self.audio_track(), &cx.global::<Settings>().captions, true)?.track)
    }

    // For this video only. Does nothing if it has no such track.
    pub(super) fn show_captions(&mut self, wanted: Option<(&str, Option<&str>)>, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let tracks = &content.player.captions;
        let choice = match wanted {
            None => None,
            Some((id, translation)) => {
                let track = tracks.for_audio(self.audio_track()).find(|track| track.id == id);
                let translation = translation.map(|code| tracks.translations.iter().find(|it| it.code == code));
                let (Some(track), None | Some(Some(_))) = (track, translation) else { return };
                let translation = translation.flatten().map(|language| (language.code.clone(), language.name.clone()));
                Some(CaptionChoice { track: track.clone(), translation })
            }
        };
        self.captions.show_once(choice);
        self.follow_captions(cx);
    }

    pub(super) fn caption_look(cx: &App) -> &CaptionLook {
        &cx.global::<Settings>().captions.look
    }
}
