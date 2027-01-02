use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_text as text;
use ferristube_ui::captions::{CaptionRow, Captioned};
use ferristube_ui::icons::Icon;
use ferristube_ui::{SLEEP_MINUTES, SleepPlan};
use gpui::{App, Context, SharedString, Window};

use super::sound::BOOSTS;
use super::{Player, PlayerEvent, Stage};
use crate::play_entries::queue_entry;
use crate::settings::Settings;
use crate::sheet::{Act, Entry, Menu};

pub const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

impl Player {
    pub(super) fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, cx));
        })
    }

    pub(super) fn show_menu(title: impl Into<SharedString>, entries: Vec<Entry>, cx: &mut Context<Self>) {
        cx.emit(PlayerEvent::Menu(Menu { title: Some(title.into()), entries, ..Menu::default() }));
    }

    pub(super) fn open_settings(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Video) {
            return;
        }
        let settings = cx.global::<Settings>();
        let on_off = |is_on: bool| if is_on { text::common::ON.get() } else { text::common::OFF.get() };
        let (is_stable, is_voice_boosted) = (settings.stable_volume, settings.voice_boost);
        let mut entries = Vec::with_capacity(12);
        entries.extend(self.hush_entry(cx));
        // A download only has the one it was saved with.
        if !self.is_saved() {
            let quality = Entry::new(Icon::Quality, text::player::QUALITY.get(), Self::act(cx, Self::open_qualities));
            entries.push(quality.set_to(self.quality_label()));
        }
        if !self.is_live() {
            let speeds = Entry::new(Icon::Speed, word(Word::Speed, cx), Self::act(cx, Self::open_speeds));
            entries.push(speeds.set_to(speed_label(self.speed)));
        }
        if self.has_captions() {
            let captions = Entry::new(Icon::Captions, word(Word::Captions, cx), Self::act(cx, Self::open_captions));
            let name =
                self.captions.choice().map_or_else(|| word(Word::CaptionsOff, cx), |choice| choice.name().into());
            entries.push(captions.set_to(name));
        }
        if !self.audio_tracks().is_empty() {
            let current = self.audio_tracks().iter().find(|track| Some(&*track.id) == self.audio_track());
            let name = current.map(|track| track.name.clone()).unwrap_or_default();
            entries.push(
                Entry::new(Icon::AudioTrack, word(Word::AudioTrack, cx), Self::act(cx, Self::open_audio_tracks))
                    .set_to(name),
            );
        }
        if !self.is_live() {
            entries.push(self.repeat_entry(cx));
        }
        let sleep = Entry::new(Icon::SleepTimer, text::player::SLEEP.get(), Self::act(cx, Self::open_sleep));
        entries.push(sleep.set_to(SleepPlan::label(self.sleep.plan)));
        if self.has_stable_volume() {
            let stable = Entry::new(
                Icon::StableVolume,
                text::player::STABLE_VOLUME.get(),
                Self::act(cx, Self::toggle_stable_volume),
            );
            entries.push(stable.set_to(on_off(is_stable)));
        }
        if self.has_voice_boost() {
            let voice =
                Entry::new(Icon::Microphone, text::player::VOICE_BOOST.get(), Self::act(cx, Self::toggle_voice_boost));
            entries.push(voice.set_to(on_off(is_voice_boosted)));
        }
        let boost = Entry::new(Icon::VolumeHigh, text::player::VOLUME_BOOST.get(), Self::act(cx, Self::open_boosts));
        entries.push(boost.set_to(boost_label(self.boost)));
        entries.extend(queue_entry(self, cx));
        entries.extend(self.turning_entry(cx));
        entries.extend(self.picture_entry(cx));
        entries.push(self.ambient_entry(cx));
        entries.extend(self.over_video_entry(cx));
        cx.emit(PlayerEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    fn open_qualities(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let current = &content.qualities.wanted().choice;
        let labels = [None].into_iter().chain(content.qualities.offered.iter().map(|it| Some(it.label.clone())));
        let entries = labels.map(|label| {
            let name = label.clone().map_or(text::player::AUTO_QUALITY.get().into(), SharedString::from);
            let is_chosen = *current == label;
            Entry::choice(name, is_chosen, Self::act(cx, move |this, cx| this.set_quality(label.clone(), cx)))
        });
        Self::show_menu(text::player::QUALITY.get(), entries.collect(), cx);
    }

    fn open_speeds(&mut self, cx: &mut Context<Self>) {
        #[expect(clippy::float_cmp, reason = "it was picked from the same list")]
        let entries = SPEEDS.map(|speed| {
            Entry::choice(
                speed_label(speed),
                self.speed == speed,
                Self::act(cx, move |this, cx| {
                    this.set_speed(speed, cx);
                }),
            )
        });
        let mut entries = Vec::from(entries);
        entries.extend(self.channel_speed_entry(cx));
        Self::show_menu(word(Word::Speed, cx), entries, cx);
    }

    pub(super) fn play_at(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.speed = speed;
        if let Some(content) = &self.content {
            content.screen.playback.set_speed(self.rate());
        }
        self.tell_again(cx);
        self.wake(cx);
    }

    fn caption_entries(rows: Vec<CaptionRow>, cx: &Context<Self>) -> Vec<Entry> {
        let entry = |CaptionRow { name, choice, is_chosen }: CaptionRow| {
            Entry::choice(name, is_chosen, Self::act(cx, move |this, cx| this.pick_captions(choice.clone(), cx)))
        };
        rows.into_iter().map(entry).collect()
    }

    fn open_captions(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let tracks = &content.found.captions;
        let mut entries = Self::caption_entries(self.captions.rows(tracks, self.audio_track()), cx);
        if !self.captions.translations(tracks).is_empty() {
            entries.push(Entry::new(
                Icon::Translate,
                text::player::AUTO_TRANSLATE.get(),
                Self::act(cx, Self::open_translations),
            ));
        }
        entries.push(Entry::new(
            Icon::Title,
            text::player::CAPTION_STYLE.get(),
            Self::act(cx, Self::open_caption_looks),
        ));
        Self::show_menu(word(Word::Captions, cx), entries, cx);
    }

    fn open_translations(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let entries = Self::caption_entries(self.captions.translations(&content.found.captions), cx);
        Self::show_menu(text::player::AUTO_TRANSLATE.get(), entries, cx);
    }

    fn open_audio_tracks(&mut self, cx: &mut Context<Self>) {
        let current = self.audio_track();
        let entries = self.audio_tracks().iter().map(|track| {
            let id = track.id.clone();
            let pick = Self::act(cx, move |this, cx| this.pick_audio_track(id.clone(), cx));
            Entry::choice(track.name.clone(), Some(&*track.id) == current, pick)
        });
        let mut entries: Vec<_> = entries.collect();
        let is_on = cx.global::<Settings>().playback.prefers_original_audio;
        let always = Entry::new(
            Icon::AudioTrack,
            text::player::ALWAYS_ORIGINAL.get(),
            Self::act(cx, Self::toggle_original_audio),
        );
        entries.push(always.set_to(if is_on { text::common::ON.get() } else { text::common::OFF.get() }));
        Self::show_menu(word(Word::AudioTrack, cx), entries, cx);
    }

    fn open_sleep(&mut self, cx: &mut Context<Self>) {
        let plan = self.sleep.plan;
        let is_off = plan.is_none();
        let mut entries =
            vec![Entry::choice(text::common::OFF.get(), is_off, Self::act(cx, |this, cx| this.sleep_after(None, cx)))];
        entries.extend(SLEEP_MINUTES.into_iter().map(|minutes| {
            let is_chosen = matches!(plan, Some(SleepPlan::After { minutes: Some(chosen), .. }) if chosen == minutes);
            let pick = Self::act(cx, move |this, cx| this.sleep_after(Some(SleepPlan::after(minutes)), cx));
            Entry::choice(text::player::sleep_minutes(minutes), is_chosen, pick)
        }));
        if !self.is_live() {
            let pick = Self::act(cx, |this, cx| this.sleep_after(Some(SleepPlan::AtEnd), cx));
            entries.push(Entry::choice(SleepPlan::label(Some(SleepPlan::AtEnd)), self.sleeps_at_end(), pick));
        }
        Self::show_menu(text::player::SLEEP.get(), entries, cx);
    }

    fn open_boosts(&mut self, cx: &mut Context<Self>) {
        let entries = BOOSTS.map(|percent| {
            let pick = Self::act(cx, move |this, cx| this.set_boost(percent, cx));
            Entry::choice(boost_label(percent), self.boost == percent, pick)
        });
        Self::show_menu(text::player::VOLUME_BOOST.get(), entries.into(), cx);
    }

    pub(super) fn toggle_autoplay(&mut self, cx: &mut Context<Self>) {
        Settings::change(|settings| settings.autoplay = !settings.autoplay, cx);
        let is_on = cx.global::<Settings>().autoplay;
        cx.emit(PlayerEvent::Say(word(if is_on { Word::AutoplayIsOn } else { Word::AutoplayIsOff }, cx)));
        self.show_controls(cx);
    }
}

pub fn speed_label(speed: f64) -> SharedString {
    if speed == 1.0 { text::player::SPEED_NORMAL.get().into() } else { format!("{speed}x").into() }
}

fn boost_label(percent: u32) -> SharedString {
    if percent == 100 { text::common::OFF.get().into() } else { format!("{percent}%").into() }
}
