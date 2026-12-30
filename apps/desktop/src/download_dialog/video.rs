use ferristube_downloads::{
    AudioChoice, AudioOffer, CaptionChoice, CaptionOffer, Choice, Offer, Problem, ProblemKind, Quality,
};
use ferristube_ui::downloads::megabytes;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, SharedString, Stateful, Task, Window, div, px};

use super::{Chosen, DownloadDialog, Form, Stops, usual};
use crate::cards::spinner;
use crate::downloads::{DownloadList, VideoOrder};
use crate::form::{dropdown, menu, menu_entry};
use crate::streamer::shown_title;
use crate::theme::Theme;

pub struct VideoForm {
    order: VideoOrder,
    answer: Answer,
    load: Option<Task<()>>,
    quality: Option<Quality>,
    // An `AudioOffer::track`.
    audio: Option<String>,
    // `CaptionOffer::id`s.
    captions: Vec<String>,
    open: Option<Menu>,
    // The entry of the open menu that the keys are on.
    pointed: usize,
}

enum Answer {
    Loading,
    Ready(Offer),
    Failed(Problem),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Audio,
    Captions,
}

impl VideoForm {
    pub fn new(order: VideoOrder, list: &Entity<DownloadList>, cx: &mut Context<DownloadDialog>) -> Self {
        let mut this = Self {
            order,
            answer: Answer::Loading,
            load: None,
            quality: None,
            audio: None,
            captions: Vec::new(),
            open: None,
            pointed: 0,
        };
        this.load(list, cx);
        this
    }

    pub fn load(&mut self, list: &Entity<DownloadList>, cx: &mut Context<DownloadDialog>) {
        self.answer = Answer::Loading;
        let id = match self.order.video_id.parse() {
            Ok(id) => id,
            Err(problem) => {
                self.answer = Answer::Failed(problem);
                return;
            }
        };
        let mut offers = list.read(cx).downloads().offer(id);
        self.load = Some(cx.spawn(async move |this, cx| {
            while let Some(offer) = offers.recv().await {
                let is_there = this.update(cx, |this, cx| {
                    if let Form::Video(form) = &mut this.form {
                        form.receive(offer);
                        cx.notify();
                    }
                });
                if is_there.is_err() {
                    break;
                }
            }
        }));
    }

    fn receive(&mut self, offer: Result<Offer, Problem>) {
        let offer = match offer {
            Ok(offer) => offer,
            // Only a size is missing if the list is already there.
            Err(problem) if self.has_offer() => {
                log::warn!("not every size of a video is known: {problem}");
                return;
            }
            Err(problem) => {
                self.answer = Answer::Failed(problem);
                return;
            }
        };
        if !self.has_offer() {
            let videos = offer.videos.iter().filter(|video| !video.is_premium);
            let videos = videos.map(|video| (Quality::Exact(video.label.clone()), video.quality));
            self.quality = usual(videos).or(Some(Quality::AudioOnly));
            let audio = offer.audios.iter().find(|audio| audio.is_default).or(offer.audios.first());
            self.audio = audio.and_then(|audio| audio.track.clone());
            self.captions = audio.map(|audio| audio.captions.clone()).unwrap_or_default();
        }
        self.answer = Answer::Ready(offer);
    }

    pub fn stop(&mut self) {
        self.load = None;
        self.open = None;
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.answer, Answer::Failed(_))
    }

    // Asking again gives the same answer.
    pub fn is_refused(&self) -> bool {
        matches!(&self.answer, Answer::Failed(problem) if matches!(problem.kind, ProblemKind::Live | ProblemKind::NoStreams))
    }

    // What YouTube says before a video on a sensitive topic. It can be downloaded once the person agrees.
    pub fn is_warned(&self) -> bool {
        matches!(&self.answer, Answer::Failed(problem) if problem.kind == ProblemKind::Warning)
    }

    pub fn video_id(&self) -> &str {
        &self.order.video_id
    }

    pub fn has_offer(&self) -> bool {
        matches!(self.answer, Answer::Ready(_))
    }

    pub fn has_audio_menu(&self) -> bool {
        matches!(&self.answer, Answer::Ready(offer) if offer.audios.len() > 1)
    }

    pub fn has_captions_menu(&self) -> bool {
        matches!(&self.answer, Answer::Ready(offer) if !offer.captions.is_empty())
    }

    fn choice(&self, quality: Quality) -> Choice {
        Choice {
            quality,
            audio: self.audio.clone().map_or(AudioChoice::Default, AudioChoice::Track),
            captions: CaptionChoice::These(self.captions.clone()),
        }
    }

    pub fn chosen(&self) -> Option<Chosen> {
        let Answer::Ready(offer) = &self.answer else { return None };
        let mut order = self.order.clone();
        if order.title.is_empty() {
            order.title = offer.title.clone().into();
        }
        let choice = self.choice(self.quality.clone()?);
        Some(Chosen { orders: vec![order], choice, playlist: None })
    }

    // The same choice for videos that have other qualities and languages.
    pub fn remembered_quality(&self, choice: &Choice) -> Quality {
        match (&choice.quality, &self.answer) {
            (Quality::Exact(label), Answer::Ready(offer)) => {
                let video = offer.videos.iter().find(|video| video.label == *label);
                video.map_or(Quality::UpTo(u32::MAX), |video| Quality::UpTo(video.quality))
            }
            (other, _) => other.clone(),
        }
    }

    // Nothing if the track that was chosen doesn't say it.
    pub fn takes_original_audio(&self) -> Option<bool> {
        let audio = self.audio().filter(|_| self.has_audio_menu())?;
        (audio.is_original != audio.is_default).then_some(audio.is_original)
    }

    fn audio(&self) -> Option<&AudioOffer> {
        let Answer::Ready(offer) = &self.answer else { return None };
        offer.audios.iter().find(|audio| audio.track == self.audio)
    }

    fn qualities(&self) -> impl Iterator<Item = Quality> {
        let videos = match &self.answer {
            Answer::Ready(offer) => &offer.videos[..],
            _ => &[],
        };
        videos.iter().map(|video| Quality::Exact(video.label.clone())).chain([Quality::AudioOnly])
    }

    pub fn step(&mut self, is_down: bool) {
        let qualities: Vec<_> = self.qualities().collect();
        let now = qualities.iter().position(|quality| Some(quality) == self.quality.as_ref()).unwrap_or(0);
        let next = if is_down { (now + 1).min(qualities.len() - 1) } else { now.saturating_sub(1) };
        self.quality = qualities.into_iter().nth(next);
    }

    fn pick_audio(&mut self, index: usize) {
        let Answer::Ready(offer) = &self.answer else { return };
        let Some(audio) = offer.audios.get(index) else { return };
        self.audio = audio.track.clone();
        self.captions = audio.captions.clone();
    }

    // The first entry is "None".
    fn toggle_captions(&mut self, entry: usize) {
        let Answer::Ready(offer) = &self.answer else { return };
        let Some(index) = entry.checked_sub(1) else {
            self.captions.clear();
            return;
        };
        let Some(id) = offer.captions.get(index).map(|captions| &captions.id) else { return };
        match self.captions.iter().position(|chosen| chosen == id) {
            Some(at) => drop(self.captions.remove(at)),
            None => self.captions.push(id.clone()),
        }
    }

    // Returns false for keys that a menu has no use for.
    pub fn on_key(&mut self, key: &str, stops: &Stops, window: &mut Window, _: &mut Context<DownloadDialog>) -> bool {
        let Answer::Ready(offer) = &self.answer else { return false };
        let count = match self.open {
            Some(Menu::Audio) => offer.audios.len(),
            Some(Menu::Captions) => offer.captions.len() + 1,
            None => {
                let menu = match () {
                    () if stops.audio.is_focused(window) => Menu::Audio,
                    () if stops.captions.is_focused(window) => Menu::Captions,
                    () => return false,
                };
                if key == "down" || key == "up" {
                    self.open(menu);
                    return true;
                }
                return false;
            }
        };
        match key {
            "down" => self.pointed = (self.pointed + 1) % count,
            "up" => self.pointed = (self.pointed + count - 1) % count,
            "enter" | "space" => {
                self.pick(self.pointed);
                // The press would open it again.
                window.prevent_default();
            }
            "escape" | "tab" => self.open = None,
            _ => return false,
        }
        true
    }

    fn open(&mut self, menu: Menu) {
        self.open = Some(menu);
        let Answer::Ready(offer) = &self.answer else { return };
        self.pointed = match menu {
            Menu::Audio => offer.audios.iter().position(|audio| audio.track == self.audio).unwrap_or(0),
            Menu::Captions => 0,
        };
    }

    fn pick(&mut self, entry: usize) {
        match self.open {
            Some(Menu::Audio) => {
                self.pick_audio(entry);
                self.open = None;
            }
            Some(Menu::Captions) => self.toggle_captions(entry),
            None => {}
        }
    }

    fn captions_text(&self, offer: &Offer) -> SharedString {
        let mut chosen = offer.captions.iter().filter(|captions| self.captions.contains(&captions.id));
        match (chosen.next(), chosen.count()) {
            (None, _) => "None".into(),
            (Some(captions), 0) => captions.name.clone().into(),
            (Some(_), more) => format!("{} languages", more + 1).into(),
        }
    }
}

impl DownloadDialog {
    pub(super) fn render_video(
        &self,
        form: &VideoForm,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let offer = match &form.answer {
            Answer::Loading => {
                let wait = self.frame_qualities(theme).py_6().items_center().child(spinner(theme));
                return wait.into_any_element();
            }
            Answer::Failed(problem) => {
                let message: SharedString = problem.message.clone().into();
                // The keys work only while what has the focus is drawn.
                let message = div().track_focus(&self.stops.qualities).text_color(theme.text_secondary).child(message);
                return message.into_any_element();
            }
            Answer::Ready(offer) => offer,
        };
        let qualities = form.qualities().enumerate().map(|(index, quality)| {
            let size = offer.size(&form.choice(quality.clone())).map(|size| megabytes(size).into());
            let is_chosen = form.quality.as_ref() == Some(&quality);
            let name = match &quality {
                Quality::Exact(label) => label.clone().into(),
                _ => "Audio only".into(),
            };
            self.render_quality(index, name, size, is_chosen, theme).on_click(cx.listener(move |this, _, _, cx| {
                if let Form::Video(form) = &mut this.form {
                    form.quality = Some(quality.clone());
                    cx.notify();
                }
            }))
        });
        let title: SharedString =
            if form.order.title.is_empty() { offer.title.clone().into() } else { form.order.title.clone() };
        let title = shown_title(&title, form.order.is_public, cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().line_clamp(2).text_ellipsis().text_color(theme.text_secondary).child(title))
            .child(self.frame_qualities(theme).children(qualities))
            .when(form.has_audio_menu(), |view| {
                let chosen = form.audio().map(audio_name).unwrap_or_default();
                let button = self.render_dropdown(Menu::Audio, "download-audio", chosen, theme, cx);
                let entries = || {
                    let audios = offer.audios.iter().enumerate();
                    audios
                        .map(|(index, audio)| {
                            self.render_entry(form, index, audio_name(audio), audio.track == form.audio, theme, cx)
                        })
                        .collect()
                };
                let button = button.track_focus(&self.stops.audio);
                view.child(self.render_line("Audio track", form, Menu::Audio, button, entries, theme, window, cx))
            })
            .when(form.has_captions_menu(), |view| {
                let chosen = form.captions_text(offer);
                let button = self.render_dropdown(Menu::Captions, "download-captions", chosen, theme, cx);
                let entries = || {
                    let none = self.render_entry(form, 0, "None".into(), form.captions.is_empty(), theme, cx);
                    let captions = offer.captions.iter().zip(1..).map(|(captions, index): (&CaptionOffer, usize)| {
                        let is_chosen = form.captions.contains(&captions.id);
                        self.render_entry(form, index, captions.name.clone().into(), is_chosen, theme, cx)
                    });
                    [none].into_iter().chain(captions).collect()
                };
                let button = button.track_focus(&self.stops.captions);
                view.child(self.render_line("Captions", form, Menu::Captions, button, entries, theme, window, cx))
            })
            .child(self.render_remember(theme, cx))
            .into_any_element()
    }

    fn render_dropdown(
        &self,
        menu: Menu,
        id: &'static str,
        chosen: SharedString,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let chosen = div().flex_1().min_w_0().truncate().child(chosen);
        dropdown(id, "", theme).child(chosen).flex_row_reverse().on_click(cx.listener(move |this, _, _, cx| {
            if let Form::Video(form) = &mut this.form {
                if form.open == Some(menu) {
                    form.open = None
                } else {
                    form.open(menu)
                }
                cx.notify();
            }
        }))
    }

    fn render_entry(
        &self,
        form: &VideoForm,
        index: usize,
        name: SharedString,
        is_chosen: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        menu_entry(index, name, is_chosen, theme).when(form.pointed == index, |entry| entry.bg(theme.chip)).on_click(
            cx.listener(move |this, _, _, cx| {
                if let Form::Video(form) = &mut this.form {
                    form.pointed = index;
                    form.pick(index);
                    cx.notify();
                }
            }),
        )
    }

    #[expect(clippy::too_many_arguments, reason = "everything the line shows")]
    fn render_line(
        &self,
        name: &'static str,
        form: &VideoForm,
        kind: Menu,
        button: Stateful<Div>,
        entries: impl FnOnce() -> Vec<Stateful<Div>>,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let menu = (form.open == Some(kind)).then(|| {
            let this = cx.weak_entity();
            menu(entries(), theme, window, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Form::Video(form) = &mut this.form {
                        form.open = None;
                        cx.notify();
                    }
                });
            })
        });
        div()
            .px_2()
            .min_h(px(44.0))
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .child(name)
            .child(div().relative().flex_none().child(button).children(menu))
    }
}

fn audio_name(audio: &AudioOffer) -> SharedString {
    audio.name.clone().or_else(|| audio.language.clone()).unwrap_or_else(|| "Default".into()).into()
}
