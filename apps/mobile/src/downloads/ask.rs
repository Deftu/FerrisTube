use std::rc::Rc;

use ferristube_backend::downloads::SavedDownloads;
use ferristube_backend::{Word, word};
use ferristube_downloads::{AudioChoice, AudioOffer, Choice, Offer, Problem, ProblemKind, Quality, Request};
use ferristube_phone_sys::ask_for_notifications;
use ferristube_text as text;
use ferristube_ui::downloads::{megabytes, menu_label};
use ferristube_ui::icons::Icon;
use gpui::{App, Context, SharedString, Task, Window};

use super::{DownloadEvent, DownloadList};
use crate::account::Deed;
use crate::settings::Settings;
use crate::sheet::{Act, Entry, Menu};
use crate::video::Video;

// What the open sheet asks about.
pub struct Asking {
    video: Rc<Video>,
    offer: Option<Offer>,
    // An `AudioOffer::track` that was picked.
    audio: Option<String>,
    // Stops the search for the sizes once it's dropped.
    _load: Option<Task<()>>,
}

// Not for a live stream or a premiere, whose length is a word.
pub fn can_download(video: &Video) -> bool {
    let has_length = |length: &SharedString| length.starts_with(char::is_numeric);
    !video.is_live && (video.short.is_some() || video.badge.as_ref().is_none_or(has_length))
}

// For the menu of a video.
pub fn download_entry(video: &Rc<Video>, cx: &App) -> Option<Entry> {
    let list = DownloadList::of(cx);
    let item = list.read(cx).known().find(&video.id);
    if item.is_none() && !can_download(video) {
        return None;
    }
    let (icon, label) = menu_label(item.map(AsRef::as_ref));
    let video = video.clone();
    let ask = move |_: &mut Window, cx: &mut App| DownloadList::of(cx).update(cx, |list, cx| list.ask(&video, cx));
    Some(Entry::new(icon, label, Rc::new(ask)))
}

impl DownloadList {
    pub(super) fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, cx));
        })
    }

    // What to download, or what to do with the download there is.
    pub fn ask(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        if !self.known.can_order(&video.id) {
            return self.open_options(video, true, cx);
        }
        if let Some(choice) = cx.global::<Settings>().downloads.choice() {
            return self.choose(video, choice, cx);
        }
        self.menus += 1;
        self.asking = Some(Asking { video: video.clone(), offer: None, audio: None, _load: None });
        let menu = Menu {
            id: Some(self.menus),
            title: Some(text::phone_downloads::SHEET_TITLE.get().into()),
            is_waiting: true,
            ..Menu::default()
        };
        cx.emit(DownloadEvent::Menu(menu));
        self.look(cx);
    }

    // The sheet was closed.
    pub fn stop_asking(&mut self) {
        self.asking = None;
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let Some(asking) = &mut self.asking else { return };
        let id = match asking.video.id.parse() {
            Ok(id) => id,
            Err(problem) => return self.fail(&problem, cx),
        };
        let (mut offers, asked) = (self.downloads.offer(id), self.menus);
        asking._load = Some(cx.spawn(async move |this, cx| {
            while let Some(offer) = offers.recv().await {
                let is_wanted = this.update(cx, |this, cx| {
                    let is_same = this.menus == asked;
                    if is_same {
                        this.receive(offer, cx);
                    }
                    is_same
                });
                if !is_wanted.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn receive(&mut self, offer: Result<Offer, Problem>, cx: &mut Context<Self>) {
        let Some(asking) = &mut self.asking else { return };
        match offer {
            Ok(offer) => {
                asking.offer = Some(offer);
                if let Some(menu) = self.qualities(cx) {
                    cx.emit(DownloadEvent::Renew(menu));
                }
            }
            // Only a size is missing if the list is already there.
            Err(problem) if asking.offer.is_some() => log::warn!("not every size of a video is known: {problem}"),
            Err(problem) => self.fail(&problem, cx),
        }
    }

    fn fail(&mut self, problem: &Problem, cx: &mut Context<Self>) {
        let Some(video) = self.asking.as_ref().map(|asking| asking.video.clone()) else { return };
        let again = |this: &mut Self, video: &Rc<Video>, cx: &mut Context<Self>| this.ask(video, cx);
        let entry = match problem.kind {
            // Asking again gives the same answer.
            ProblemKind::Live | ProblemKind::NoStreams | ProblemKind::Unavailable => None,
            ProblemKind::Warning => {
                let agree = Self::act(cx, move |this, cx| {
                    this.backend.youtube.agree_to_warning(&video.id);
                    again(this, &video, cx);
                });
                Some(Entry::new(Icon::Check, text::phone_downloads::UNDERSTOOD.get(), agree))
            }
            ProblemKind::NeedsSignIn | ProblemKind::BotCheck if !self.backend.youtube.account().is_signed_in() => {
                let sign_in = Self::act(cx, |_, cx| cx.emit(DownloadEvent::Needs(Deed::Watch)));
                Some(Entry::new(Icon::Account, word(Word::SignIn, cx), sign_in))
            }
            _ => Some(Entry::new(
                Icon::Replay,
                text::common::TRY_AGAIN.get(),
                Self::act(cx, move |this, cx| again(this, &video, cx)),
            )),
        };
        let menu = Menu {
            id: Some(self.menus),
            title: Some(text::phone_downloads::SHEET_TITLE.get().into()),
            note: Some(problem.text().into()),
            entries: entry.into_iter().collect(),
            ..Menu::default()
        };
        cx.emit(DownloadEvent::Renew(menu));
    }

    fn qualities(&self, cx: &Context<Self>) -> Option<Menu> {
        let asking = self.asking.as_ref()?;
        let offer = asking.offer.as_ref()?;
        let choice = |quality: Quality| asking.choice(quality, &cx.global::<Settings>().downloads);
        let mut entries = Vec::with_capacity(offer.videos.len() + 2);
        if offer.audios.len() > 1 {
            let audio = choice(Quality::AudioOnly).audio;
            let name = asking.audio_offer(&audio).map(audio_name).unwrap_or_default();
            let tracks = Entry::new(Icon::AudioTrack, word(Word::AudioTrack, cx), Self::act(cx, Self::ask_for_audio));
            entries.push(tracks.set_to(name));
        }
        let labels = offer.videos.iter().map(|video| (Icon::Download, Quality::Exact(video.label.clone())));
        entries.extend(labels.chain([(Icon::Music, Quality::AudioOnly)]).map(|(icon, quality)| {
            let choice = choice(quality);
            let size = offer.size(&choice).map(megabytes);
            let name = match &choice.quality {
                Quality::Exact(label) => label.clone().into(),
                _ => SharedString::from(text::download_choice::AUDIO_ONLY.get()),
            };
            let act = Self::act(cx, move |this, cx| {
                if let Some(asking) = this.asking.take() {
                    this.choose(&asking.titled(), choice.clone(), cx);
                }
            });
            let entry = Entry::new(icon, name, act);
            if let Some(size) = size { entry.set_to(size) } else { entry }
        }));
        Some(Menu {
            id: Some(self.menus),
            title: Some(text::phone_downloads::SHEET_TITLE.get().into()),
            entries,
            ..Menu::default()
        })
    }

    fn ask_for_audio(&mut self, cx: &mut Context<Self>) {
        let Some(asking) = &self.asking else { return };
        let Some(offer) = &asking.offer else { return };
        let chosen = asking.choice(Quality::AudioOnly, &cx.global::<Settings>().downloads).audio;
        let chosen = asking.audio_offer(&chosen).and_then(|audio| audio.track.clone());
        let entries = offer.audios.iter().map(|audio| {
            let track = audio.track.clone();
            let is_chosen = track == chosen;
            let pick = Self::act(cx, move |this, cx| {
                if let Some(asking) = &mut this.asking {
                    asking.audio.clone_from(&track);
                }
                if let Some(menu) = this.qualities(cx) {
                    cx.emit(DownloadEvent::Menu(menu));
                }
            });
            Entry::choice(audio_name(audio), is_chosen, pick)
        });
        // Another number, so that a size that comes meanwhile doesn't take its place.
        let menu = Menu { title: Some(word(Word::AudioTrack, cx)), entries: entries.collect(), ..Menu::default() };
        cx.emit(DownloadEvent::Menu(menu));
    }

    // Before the first download, the person has to agree.
    fn choose(&mut self, video: &Rc<Video>, choice: Choice, cx: &mut Context<Self>) {
        if cx.global::<Settings>().downloads.has_accepted_notice {
            return self.order(video, choice, cx);
        }
        let video = video.clone();
        let agree = Self::act(cx, move |this, cx| {
            Settings::change(|settings| settings.downloads.has_accepted_notice = true, cx);
            ask_for_notifications();
            this.order(&video, choice.clone(), cx);
        });
        let entries = vec![Entry::new(Icon::Check, text::phone_downloads::UNDERSTOOD.get(), agree)];
        let menu = Menu {
            title: Some(text::downloads::TITLE.get().into()),
            note: Some(text::phone_downloads::NOTICE.get().into()),
            entries,
            ..Menu::default()
        };
        cx.emit(DownloadEvent::Menu(menu));
    }

    fn order(&mut self, video: &Rc<Video>, choice: Choice, cx: &mut Context<Self>) {
        let id = match video.id.parse() {
            Ok(id) => id,
            Err(problem) => return Self::tell(&problem, cx),
        };
        let request = Request {
            id,
            choice,
            title: video.title.to_string(),
            channel: video.channel.as_ref().map(ToString::to_string).unwrap_or_default(),
            playlist: None,
            wants_comments: cx.global::<Settings>().downloads.has_comments,
            has_agreed: self.backend.youtube.has_agreed_to_warning(&video.id),
        };
        self.watch(self.downloads.add(request), cx);
        cx.emit(DownloadEvent::Say(self.waits_for().unwrap_or(text::downloads::ADDED).get().into()));
    }
}

impl Asking {
    fn choice(&self, quality: Quality, saved: &SavedDownloads) -> Choice {
        let choice = saved.choice_of(quality);
        match &self.audio {
            Some(track) => Choice { audio: AudioChoice::Track(track.clone()), ..choice },
            None => choice,
        }
    }

    fn audio_offer(&self, choice: &AudioChoice) -> Option<&AudioOffer> {
        self.offer.as_ref()?.audio(choice).ok()
    }

    // A link from another app comes without a title.
    fn titled(self) -> Rc<Video> {
        let mut video = self.video;
        if let Some(offer) = self.offer.filter(|_| video.title.is_empty()) {
            Rc::make_mut(&mut video).title = offer.title.into();
        }
        video
    }
}

fn audio_name(audio: &AudioOffer) -> SharedString {
    audio
        .name
        .clone()
        .or_else(|| audio.language.clone())
        .unwrap_or_else(|| text::downloads::DEFAULT_TRACK.get().into())
        .into()
}
