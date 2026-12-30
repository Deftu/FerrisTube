use std::rc::Rc;

use ferristube_ui::captions::{CaptionRow, Captioned};
use ferristube_ui::icons::Icon;
use ferristube_ui::{SLEEP_MINUTES, SleepPlan};
use gpui::{App, Context, SharedString, Window};

use super::sound::BOOSTS;
use super::{Player, PlayerEvent, Stage};
use crate::settings::Settings;
use crate::sheet::{Act, Entry, Menu};

pub const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

impl Player {
    fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, cx));
        })
    }

    fn show_menu(title: &'static str, entries: Vec<Entry>, cx: &mut Context<Self>) {
        cx.emit(PlayerEvent::Menu(Menu { title: Some(title.into()), entries, ..Menu::default() }));
    }

    pub(super) fn open_settings(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Video) {
            return;
        }
        let settings = cx.global::<Settings>();
        let on_off = |is_on: bool| if is_on { "On" } else { "Off" };
        let (is_stable, shows_dislikes) = (settings.stable_volume, settings.shows_dislikes);
        let mut entries = vec![
            Entry::new(Icon::Quality, "Quality", Self::act(cx, Self::open_qualities)).set_to(self.quality_label()),
        ];
        if !self.is_live() {
            let speeds = Entry::new(Icon::Speed, "Playback speed", Self::act(cx, Self::open_speeds));
            entries.push(speeds.set_to(speed_label(self.speed)));
        }
        if self.has_captions() {
            let captions = Entry::new(Icon::Captions, "Captions", Self::act(cx, Self::open_captions));
            let name = self.captions.choice().map_or_else(|| "Off".into(), |choice| choice.name());
            entries.push(captions.set_to(name));
        }
        if !self.audio_tracks().is_empty() {
            let current = self.audio_tracks().iter().find(|track| Some(&*track.id) == self.audio_track());
            let name = current.map(|track| track.name.clone()).unwrap_or_default();
            entries
                .push(Entry::new(Icon::AudioTrack, "Audio track", Self::act(cx, Self::open_audio_tracks)).set_to(name));
        }
        if !self.is_live() {
            let toggle = |this: &mut Self, cx: &mut Context<Self>| {
                this.is_looping = !this.is_looping;
                cx.notify();
            };
            entries.push(Entry::new(Icon::Loop, "Loop video", Self::act(cx, toggle)).set_to(on_off(self.is_looping)));
        }
        let sleep = Entry::new(Icon::SleepTimer, "Sleep timer", Self::act(cx, Self::open_sleep));
        entries.push(sleep.set_to(SleepPlan::label(self.sleep.plan)));
        if self.has_stable_volume() {
            let stable = Entry::new(Icon::StableVolume, "Stable volume", Self::act(cx, Self::toggle_stable_volume));
            entries.push(stable.set_to(on_off(is_stable)));
        }
        let boost = Entry::new(Icon::VolumeHigh, "Volume boost", Self::act(cx, Self::open_boosts));
        entries.push(boost.set_to(boost_label(self.boost)));
        let dislikes = Entry::new(Icon::Dislike, "Dislike counts", Self::act(cx, Self::open_dislikes));
        entries.push(dislikes.set_to(on_off(shows_dislikes)));
        cx.emit(PlayerEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    fn open_qualities(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let current = &content.qualities.wanted().choice;
        let labels = [None].into_iter().chain(content.qualities.offered.iter().map(|it| Some(it.label.clone())));
        let entries = labels.map(|label| {
            let name = label.clone().map_or("Auto".into(), SharedString::from);
            let is_chosen = *current == label;
            Entry::choice(name, is_chosen, Self::act(cx, move |this, cx| this.set_quality(label.clone(), cx)))
        });
        Self::show_menu("Quality", entries.collect(), cx);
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
        Self::show_menu("Playback speed", entries.into(), cx);
    }

    fn set_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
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
            entries.push(Entry::new(Icon::Translate, "Auto-translate", Self::act(cx, Self::open_translations)));
        }
        Self::show_menu("Captions", entries, cx);
    }

    fn open_translations(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let entries = Self::caption_entries(self.captions.translations(&content.found.captions), cx);
        Self::show_menu("Auto-translate", entries, cx);
    }

    fn open_audio_tracks(&mut self, cx: &mut Context<Self>) {
        let current = self.audio_track();
        let entries = self.audio_tracks().iter().map(|track| {
            let id = track.id.clone();
            let pick = Self::act(cx, move |this, cx| this.pick_audio_track(id.clone(), cx));
            Entry::choice(track.name.clone(), Some(&*track.id) == current, pick)
        });
        Self::show_menu("Audio track", entries.collect(), cx);
    }

    fn open_sleep(&mut self, cx: &mut Context<Self>) {
        let plan = self.sleep.plan;
        let is_off = plan.is_none();
        let mut entries = vec![Entry::choice("Off", is_off, Self::act(cx, |this, cx| this.sleep_after(None, cx)))];
        entries.extend(SLEEP_MINUTES.into_iter().map(|minutes| {
            let is_chosen = matches!(plan, Some(SleepPlan::After { minutes: Some(chosen), .. }) if chosen == minutes);
            let pick = Self::act(cx, move |this, cx| this.sleep_after(Some(SleepPlan::after(minutes)), cx));
            Entry::choice(format!("{minutes} minutes"), is_chosen, pick)
        }));
        if !self.is_live() {
            let pick = Self::act(cx, |this, cx| this.sleep_after(Some(SleepPlan::AtEnd), cx));
            entries.push(Entry::choice(SleepPlan::label(Some(SleepPlan::AtEnd)), self.sleeps_at_end(), pick));
        }
        Self::show_menu("Sleep timer", entries, cx);
    }

    fn open_boosts(&mut self, cx: &mut Context<Self>) {
        let entries = BOOSTS.map(|percent| {
            let pick = Self::act(cx, move |this, cx| this.set_boost(percent, cx));
            Entry::choice(boost_label(percent), self.boost == percent, pick)
        });
        Self::show_menu("Volume boost", entries.into(), cx);
    }

    fn open_dislikes(&mut self, cx: &mut Context<Self>) {
        let is_on = cx.global::<Settings>().shows_dislikes;
        let choice = |name: &'static str, wanted: bool| {
            Entry::choice(
                name,
                is_on == wanted,
                Self::act(cx, move |this, cx| {
                    Settings::change(|settings| settings.shows_dislikes = wanted, cx);
                    this.watch.update(cx, |watch, cx| watch.load_votes(cx));
                }),
            )
        };
        let entries = vec![choice("On", true), choice("Off", false)];
        let note = "The numbers are estimates. returnyoutubedislike.com is told which videos you open.";
        cx.emit(PlayerEvent::Menu(Menu { title: Some("Dislike counts".into()), note: Some(note.into()), entries }));
    }

    pub(super) fn toggle_autoplay(&mut self, cx: &mut Context<Self>) {
        Settings::change(|settings| settings.autoplay = !settings.autoplay, cx);
        let is_on = cx.global::<Settings>().autoplay;
        cx.emit(PlayerEvent::Say(if is_on { "Autoplay is on" } else { "Autoplay is off" }.into()));
        self.show_controls(cx);
    }
}

pub fn speed_label(speed: f64) -> SharedString {
    if speed == 1.0 { "Normal".into() } else { format!("{speed}x").into() }
}

fn boost_label(percent: u32) -> SharedString {
    if percent == 100 { "Off".into() } else { format!("{percent}%").into() }
}
