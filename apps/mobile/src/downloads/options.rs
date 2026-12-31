use std::rc::Rc;

use ferristube_backend::downloads::{qualities, quality_name};
use ferristube_downloads::{ExportKind, VideoId};
use ferristube_phone_sys::{PLACE_OF_SOUNDS, PLACE_OF_VIDEOS};
use ferristube_ui::downloads::{Kind, title};
use ferristube_ui::icons::Icon;
use gpui::{App, Context, SharedString, Window};

use super::{DownloadEvent, DownloadList};
use crate::play_entries::play_entries;
use crate::settings::Settings;
use crate::sheet::{Entry, Menu};
use crate::tools::Tools;
use crate::video::Video;

impl DownloadList {
    // What can be done with a download. `is_elsewhere` is for whoever doesn't see the list.
    pub(super) fn open_options(&mut self, video: &Rc<Video>, is_elsewhere: bool, cx: &mut Context<Self>) {
        let Some(item) = self.known.find(&video.id).cloned() else { return };
        let id = item.id;
        let entry = |icon, name: &'static str, act: fn(&mut Self, VideoId, &mut Context<Self>)| {
            Entry::new(icon, name, Self::act(cx, move |this, cx| act(this, id, cx)))
        };
        let mut entries = Vec::with_capacity(6);
        let kind = Kind::of(&item);
        match kind {
            Kind::Running | Kind::Waiting => entries.push(entry(Icon::Pause, "Pause", Self::pause)),
            Kind::Paused => entries.push(entry(Icon::Play, "Resume", Self::resume)),
            Kind::Failed => entries.push(entry(Icon::Replay, "Try again", Self::resume)),
            Kind::Warned => entries.push(entry(Icon::Check, "I understand", Self::resume)),
            Kind::Finished => {
                let saved = Rc::new(Video { is_download: true, ..video.as_ref().clone() });
                let queue = play_entries(&saved, cx);
                let play = Self::act(cx, move |_, cx| cx.emit(DownloadEvent::Play(saved.clone())));
                entries.push(Entry::new(Icon::Play, "Play", play));
                entries.extend(queue);
                if self.exports.contains_key(&id) {
                    entries.push(entry(Icon::Close, "Stop saving", Self::stop_export));
                } else {
                    let save = |icon, place: &str, kind| {
                        let save = Self::act(cx, move |this, cx| this.export(id, kind, cx));
                        Entry::new(icon, format!("Save to {place}"), save)
                    };
                    if item.quality.is_some() {
                        entries.push(save(Icon::Folder, PLACE_OF_VIDEOS, ExportKind::Video));
                    }
                    entries.push(save(Icon::Music, PLACE_OF_SOUNDS, ExportKind::Audio));
                }
                if !is_elsewhere {
                    let online = Rc::new(Video { is_download: false, ..video.as_ref().clone() });
                    let watch = Self::act(cx, move |_, cx| cx.emit(DownloadEvent::Play(online.clone())));
                    entries.push(Entry::new(Icon::External, "Watch on YouTube", watch));
                }
            }
        }
        if is_elsewhere {
            let open = Self::act(cx, |_, cx| cx.emit(DownloadEvent::Open));
            entries.push(Entry::new(Icon::DownloadDone, "Downloads", open));
        }
        entries.push(match kind {
            Kind::Finished => entry(Icon::Delete, "Remove", Self::ask_to_remove),
            _ => entry(Icon::Close, "Cancel download", Self::cancel),
        });
        let title = title(&item, cx.global::<Tools>().has_better_titles());
        let menu = Menu { title: Some(title.into()), entries, ..Menu::default() };
        cx.emit(DownloadEvent::Menu(menu));
    }

    fn stop_export(&mut self, id: VideoId, cx: &mut Context<Self>) {
        if let Some(export) = self.exports.remove(&id) {
            cx.spawn(async move |_, _| export.ended().await).detach();
        }
        self.tell_phone(cx);
        cx.notify();
    }

    fn ask_to_remove(&mut self, id: VideoId, cx: &mut Context<Self>) {
        let remove = Self::act(cx, move |this, cx| this.remove(id, cx));
        let entries = vec![Entry::new(Icon::Delete, "Remove", remove)];
        let menu = Menu { title: Some("Remove this download?".into()), entries, ..Menu::default() };
        cx.emit(DownloadEvent::Menu(menu));
    }

    pub(super) fn open_damaged(&mut self, id: VideoId, cx: &mut Context<Self>) {
        let discard = Self::act(cx, move |this, cx| this.discard(id, cx));
        let entries = vec![Entry::new(Icon::Delete, "Remove", discard)];
        cx.emit(DownloadEvent::Menu(Menu { title: Some("Damaged download".into()), entries, ..Menu::default() }));
    }

    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        let saved = cx.global::<Settings>();
        let on_off = |is_on: bool| if is_on { "On" } else { "Off" };
        let toggle = |icon, name: &'static str, is_on: bool, change: fn(&mut Settings)| {
            let act = Self::act(cx, move |this, cx| {
                Settings::change(change, cx);
                this.follow_hold(cx);
            });
            Entry::new(icon, name, act).set_to(on_off(is_on))
        };
        let downloads = &saved.downloads;
        let quality = downloads.quality.as_ref().map_or_else(|| "Ask every time".into(), quality_name);
        let entries = vec![
            toggle(Icon::Website, "Wi-Fi only", saved.downloads_wifi_only, |settings| {
                settings.downloads_wifi_only = !settings.downloads_wifi_only;
            }),
            Entry::new(Icon::Quality, "Quality", Self::act(cx, Self::open_qualities)).set_to(quality),
            toggle(Icon::AudioTrack, "Original audio", downloads.takes_original_audio, |settings| {
                settings.downloads.takes_original_audio = !settings.downloads.takes_original_audio;
            }),
            toggle(Icon::Captions, "Captions", downloads.has_captions, |settings| {
                settings.downloads.has_captions = !settings.downloads.has_captions;
            }),
        ];
        cx.emit(DownloadEvent::Menu(Menu { title: Some("Downloads".into()), entries, ..Menu::default() }));
    }

    fn open_qualities(&mut self, cx: &mut Context<Self>) {
        let chosen = &cx.global::<Settings>().downloads.quality;
        let entries = [None].into_iter().chain(qualities().map(Some)).map(|quality| {
            let name: SharedString = quality.as_ref().map_or_else(|| "Ask every time".into(), quality_name);
            let is_chosen = *chosen == quality;
            let choose = move |_: &mut Window, cx: &mut App| {
                Settings::change(|settings| settings.downloads.quality.clone_from(&quality), cx);
            };
            Entry::choice(name, is_chosen, Rc::new(choose))
        });
        let menu = Menu { title: Some("Quality".into()), entries: entries.collect(), ..Menu::default() };
        cx.emit(DownloadEvent::Menu(menu));
    }
}
