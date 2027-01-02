use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::{Word, location, word};
use ferristube_innertube::{AudioTrack, DismissalKind, LikeStatus};
use ferristube_text as text;
use ferristube_ui::captions::{CaptionRow, Captioned};
use ferristube_ui::icons::Icon;
use gpui::{App, Context, SharedString, Window};

use super::panel::Panel;
use super::short::{Short, ShortEvent};
use crate::destination::PageEvent;
use crate::downloads::download_entry;
use crate::play_entries::device_entries;
use crate::player::{SPEEDS, speed_label};
use crate::sheet::{Act, Entry, Menu};
use crate::video::Video;

impl Short {
    fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, cx));
        })
    }

    fn show_menu(title: Option<SharedString>, entries: Vec<Entry>, cx: &mut Context<Self>) {
        let menu = Menu { title, entries, ..Menu::default() };
        cx.emit(ShortEvent::Page(PageEvent::Menu(menu)));
    }

    pub(super) fn open_menu(&mut self, cx: &mut Context<Self>) {
        let mut entries = Vec::with_capacity(9);
        if self.about.is_some() {
            let open = Self::act(cx, |_, cx| cx.emit(ShortEvent::Open(Panel::Description)));
            entries.push(Entry::new(Icon::Info, word(Word::AboutShort, cx), open));
        }
        if let Some(about) = &self.about {
            let is_on = about.like_status == LikeStatus::Disliked;
            let (icon, name) =
                if is_on { (Icon::Disliked, Word::RemoveDislike) } else { (Icon::Dislike, Word::Dislike) };
            entries.push(Entry::new(
                icon,
                word(name, cx),
                Self::act(cx, |this, cx| this.rate(LikeStatus::Disliked, cx)),
            ));
        }
        if self.shows_captions() && self.has_captions() {
            let name =
                self.captions.choice().map_or_else(|| word(Word::CaptionsOff, cx), |choice| choice.name().into());
            entries.push(
                Entry::new(Icon::Captions, word(Word::Captions, cx), Self::act(cx, Self::open_captions)).set_to(name),
            );
        }
        if self.clip.is_some() {
            let quality = Entry::new(Icon::Quality, text::player::QUALITY.get(), Self::act(cx, Self::open_qualities));
            entries.push(quality.set_to(self.quality_label()));
        }
        if !self.audio_tracks().is_empty() {
            let current = self.audio_tracks().iter().find(|track| Some(&*track.id) == self.audio_track());
            let name = current.map(|track| track.name.clone()).unwrap_or_default();
            let tracks =
                Entry::new(Icon::AudioTrack, word(Word::AudioTrack, cx), Self::act(cx, Self::open_audio_tracks));
            entries.push(tracks.set_to(name));
        }
        let speeds = Entry::new(Icon::Speed, word(Word::Speed, cx), Self::act(cx, Self::open_speeds));
        entries.push(speeds.set_to(speed_label(self.manner.get().speed)));
        entries.extend(device_entries(&self.as_video(), cx));
        entries.extend(self.download_entry(cx));
        entries.extend(self.dismissal_entries(cx));
        if self.about.as_ref().is_some_and(|about| about.report.is_some()) {
            entries.push(Entry::new(Icon::ReportHistory, word(Word::Report, cx), Self::act(cx, Self::report)));
        }
        Self::show_menu(None, entries, cx);
    }

    fn as_video(&self) -> Video {
        let mut video = Video { short: Some(Rc::new(self.link.clone())), ..Video::with_id(self.id.to_string()) };
        if let Some(about) = &self.about {
            video.title = about.texts.plain_title.clone();
            video.channel = Some(about.channel_name.clone());
        }
        video
    }

    fn download_entry(&self, cx: &App) -> Option<Entry> {
        download_entry(&Rc::new(self.as_video()), cx)
    }

    // Nobody who is signed out gets them from YouTube, so for them they lead to signing in.
    fn dismissal_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let known = self.about.as_ref().map_or(&[][..], |about| &about.dismissals);
        if known.is_empty() && !self.is_signed_in() {
            let ask = Self::act(cx, |this, cx| this.dismiss(DismissalKind::Video, cx));
            return vec![Entry::new(Icon::NotInterested, text::shorts::NOT_INTERESTED.get(), ask)];
        }
        let entry = |(kind, label): (DismissalKind, SharedString)| {
            let icon = match kind {
                DismissalKind::Video => Icon::NotInterested,
                DismissalKind::Channel => Icon::DontRecommend,
            };
            Entry::new(icon, label, Self::act(cx, move |this, cx| this.dismiss(kind, cx)))
        };
        known.iter().map(|dismissal| (dismissal.kind, dismissal.label.clone().into())).map(entry).collect()
    }

    fn open_qualities(&mut self, cx: &mut Context<Self>) {
        let Some(qualities) = &self.qualities else { return };
        let current = &qualities.wanted().choice;
        let labels = [None].into_iter().chain(qualities.offered.iter().map(|format| Some(format.label.clone())));
        let entries = labels.map(|label| {
            let name = label.clone().map_or(text::player::AUTO_QUALITY.get().into(), SharedString::from);
            let is_chosen = *current == label;
            Entry::choice(name, is_chosen, Self::act(cx, move |this, cx| this.set_quality(label.clone(), cx)))
        });
        Self::show_menu(Some(text::player::QUALITY.get().into()), entries.collect(), cx);
    }

    fn open_speeds(&mut self, cx: &mut Context<Self>) {
        let current = self.manner.get().speed;
        #[expect(clippy::float_cmp, reason = "it was picked from the same list")]
        let entries = SPEEDS.map(|speed| {
            let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                let mut manner = this.manner.get();
                manner.speed = speed;
                this.manner.set(manner);
                this.follow_speed();
                cx.emit(ShortEvent::Jumped);
                this.wake(cx);
            };
            Entry::choice(speed_label(speed), current == speed, Self::act(cx, pick))
        });
        Self::show_menu(Some(word(Word::Speed, cx)), entries.into(), cx);
    }

    fn caption_entries(rows: Vec<CaptionRow>, cx: &Context<Self>) -> Vec<Entry> {
        let entry = |CaptionRow { name, choice, is_chosen }: CaptionRow| {
            Entry::choice(name, is_chosen, Self::act(cx, move |this, cx| this.pick_captions(choice.clone(), cx)))
        };
        rows.into_iter().map(entry).collect()
    }

    fn open_captions(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = &self.clip else { return };
        let tracks = &clip.player.captions;
        let mut entries = Self::caption_entries(self.captions.rows(tracks, self.audio_track()), cx);
        if !self.captions.translations(tracks).is_empty() {
            entries.push(Entry::new(
                Icon::Translate,
                text::player::AUTO_TRANSLATE.get(),
                Self::act(cx, Self::open_translations),
            ));
        }
        Self::show_menu(Some(word(Word::Captions, cx)), entries, cx);
    }

    fn open_translations(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = &self.clip else { return };
        let entries = Self::caption_entries(self.captions.translations(&clip.player.captions), cx);
        Self::show_menu(Some(text::player::AUTO_TRANSLATE.get().into()), entries, cx);
    }

    // Empty if there is nothing to choose from.
    fn audio_tracks(&self) -> &[AudioTrack] {
        let tracks = self.clip.as_ref().map_or(&[][..], |clip| &clip.player.audio_tracks);
        if tracks.len() > 1 { tracks } else { &[] }
    }

    // The one that was picked, even if it's still loading.
    pub(super) fn audio_track(&self) -> Option<&str> {
        let current = || self.clip.as_ref()?.audio.track.as_deref();
        self.picked_audio.as_deref().or_else(current)
    }

    fn open_audio_tracks(&mut self, cx: &mut Context<Self>) {
        let current = self.audio_track();
        let entries = self.audio_tracks().iter().map(|track| {
            let id = track.id.clone();
            let pick = Self::act(cx, move |this, cx| this.pick_audio_track(id.clone(), cx));
            Entry::choice(track.name.clone(), Some(&*track.id) == current, pick)
        });
        Self::show_menu(Some(word(Word::AudioTrack, cx)), entries.collect(), cx);
    }

    fn pick_audio_track(&mut self, track: Arc<str>, cx: &mut Context<Self>) {
        if self.audio_track() == Some(&*track) {
            return;
        }
        self.picked_audio = Some(track);
        let wish = self.audio_wish(cx);
        let Some(clip) = &self.clip else { return };
        let Some(format) = wish.choose(&clip.player).cloned() else { return };
        let (youtube, player, wanted) = (self.backend.youtube.clone(), clip.player.clone(), format.clone());
        let load = self.backend.run(async move { youtube.audio_stream(&player, &wanted).await });
        self.audio_load = Some(cx.spawn(async move |this, cx| {
            let stream = load.await;
            let _ = this.update(cx, |this, cx| {
                match (stream, &mut this.clip) {
                    (Ok(stream), Some(clip)) => clip.set_audio(location(stream), format, 1.0),
                    (Err(error), _) => {
                        log::warn!("the sound didn't change: {error:#}");
                        this.picked_audio = None;
                        this.follow_audio_track(cx);
                        this.say(text::player::AUDIO_FAILED.get(), cx);
                    }
                    _ => {}
                }
                this.wake(cx);
            });
        }));
        self.follow_audio_track(cx);
    }
}
