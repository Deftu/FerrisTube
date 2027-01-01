use ferristube_extension::Kind;
use ferristube_gpui_sys::SYSTEM;
use ferristube_links_sys::Registry;
use ferristube_overlay::INFO as OVERLAY;
use ferristube_streamer::INFO as STREAMER;
use ferristube_tidy::INFO as TIDY;
use ferristube_voice_sys::is_supported as can_listen;
use gpui::prelude::*;
use gpui::{App, Context};

use super::SettingsPage;
use super::about::{LICENSE, LOOKS, MUSIC, SOURCE, SUPPORT, VERSION};
use super::backup::BACKUP;
use super::channel_speeds::CHANNEL_SPEEDS;
use super::devices::DEVICES;
use super::downloads::DOWNLOADS;
use super::extension_page::{ADDRESS, MAIN_SWITCH, SHOW_EVERYTHING, STREAMER_NOW};
use super::faults::{DETAILED, ISSUE, LOGS, REPORT};
use super::feel::searchable;
use super::field::Field;
use super::general::{
    APP_ICON, CLEAN_LINKS, CONTINUES_IN_PIP, DIRECTION, EXACT_DATES, KEEPS_RUNNING, LANGUAGE, LOCATION, NOTIFICATIONS,
    RESTRICTED, START_PAGE, YOUTUBE_LINKS, YOUTUBE_SETTINGS,
};
use super::pages::Page;
use super::playback::{
    ANIMATES, ANIMATION_SPEED, AV1, DEFAULT_SPEED, HDR, HDR_EVERYWHERE, PICTURE_NUMBERS, QUALITY, WHEEL_STEP,
};
use super::screenshots::SCREENSHOT_FOLDER;
use super::shortcuts::SHORTCUTS;
use super::toggles::{GENERAL, PLAYBACK, ToggleGroup};
use super::user_extensions::INSTALL;
use super::voice::VOICE_LANGUAGE;
use super::your_data::DELETE_DATA;
use crate::background::IS_SUPPORTED as CAN_RUN_IN_BACKGROUND;
use crate::desktop_notifications::IS_SUPPORTED as HAS_NOTIFICATIONS;
use crate::extensions::Extensions;
use crate::text_input::TextInput;
use crate::updates::Updates;

pub struct Search {
    pub field: Field,
    settings: Vec<Setting>,
    // Places in `settings`, the best first.
    pub found: Vec<usize>,
    pub chosen: usize,
    has_updates: bool,
}

pub struct Setting {
    pub page: usize,
    pub id: &'static str,
    pub name: &'static str,
    pub has_control: bool,
    lowercase_name: String,
    // With the name of its group.
    lowercase_rest: String,
}

impl Search {
    pub fn new(pages: &[Page], cx: &mut Context<SettingsPage>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search settings", cx));
        Self {
            field: Field::new(input, cx),
            settings: all_settings(pages, cx.global::<Extensions>(), false),
            found: Vec::new(),
            chosen: 0,
            has_updates: false,
        }
    }

    // It's only known after the start whether this copy looks for updates.
    pub fn follow_updates(&mut self, pages: impl Iterator<Item = Page>, cx: &App) {
        let has_updates = Updates::of(cx).read(cx).is_offered();
        if has_updates != self.has_updates {
            self.has_updates = has_updates;
            self.settings = all_settings(&pages.collect::<Vec<_>>(), cx.global::<Extensions>(), has_updates);
            self.update(cx);
        }
    }

    pub fn is_active(&self, cx: &App) -> bool {
        self.field.has_text(cx)
    }

    pub fn setting(&self, index: usize) -> Option<&Setting> {
        self.settings.get(index)
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.settings.iter().position(|setting| setting.id == id)
    }

    pub fn update(&mut self, cx: &App) {
        let text = self.field.input.read(cx).text().to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        self.chosen = 0;
        self.found.clear();
        if words.is_empty() {
            return;
        }
        let mut found: Vec<(u8, usize)> = self
            .settings
            .iter()
            .enumerate()
            .filter_map(|(index, setting)| Some((setting.rank(&words)?, index)))
            .collect();
        found.sort_unstable();
        self.found.extend(found.into_iter().map(|(_, index)| index));
    }

    pub fn choose(&mut self, step: isize) {
        if !self.found.is_empty() {
            self.chosen = (self.chosen as isize + step).rem_euclid(self.found.len() as isize) as usize;
        }
    }
}

impl Setting {
    fn new(page: usize, id: &'static str, name: &'static str, description: &str, group: &str) -> Self {
        Self {
            page,
            id,
            name,
            has_control: true,
            lowercase_name: name.to_lowercase(),
            lowercase_rest: format!("{description} {group}").to_lowercase(),
        }
    }

    fn rank(&self, words: &[&str]) -> Option<u8> {
        let name = &self.lowercase_name;
        if words.iter().all(|word| name.split_whitespace().any(|part| part.starts_with(word))) {
            Some(0)
        } else if words.iter().all(|word| name.contains(word)) {
            Some(1)
        } else if words.iter().all(|word| name.contains(word) || self.lowercase_rest.contains(word)) {
            Some(2)
        } else {
            None
        }
    }
}

fn all_settings(pages: &[Page], extensions: &Extensions, has_updates: bool) -> Vec<Setting> {
    let mut settings = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        match page {
            Page::General => {
                add_toggles(index, GENERAL, &mut settings);
                if HAS_NOTIFICATIONS {
                    let (id, name) = NOTIFICATIONS;
                    settings.push(Setting::new(index, id, name, "bell alerts windows system", "notifications"));
                }
                if CAN_RUN_IN_BACKGROUND {
                    let words = [
                        (KEEPS_RUNNING, "close closing exit quit tray minimize taskbar clock"),
                        (CONTINUES_IN_PIP, "close closing tray minimize pip mini player"),
                    ];
                    for ((id, name, description), words) in words {
                        settings.push(Setting::new(index, id, name, description, words));
                    }
                }
                for ((id, name, description), words) in [
                    (LANGUAGE, "translate"),
                    (DIRECTION, "rtl mirror right to left arabic hebrew layout"),
                    (LOCATION, "country region"),
                    (RESTRICTED, "safe kids"),
                ] {
                    settings.push(Setting::new(index, id, name, description, words));
                }
                if can_listen() {
                    let (id, name, description) = VOICE_LANGUAGE;
                    settings.push(Setting::new(
                        index,
                        id,
                        name,
                        description,
                        "voice search microphone mic talk speech",
                    ));
                }
                let (id, name, description) = START_PAGE;
                settings.push(Setting::new(index, id, name, description, "startup open launch first home"));
                let (id, name) = YOUTUBE_SETTINGS;
                settings.push(Setting {
                    has_control: false,
                    ..Setting::new(index, id, name, "account privacy", "browser")
                });
                if Registry::IS_SUPPORTED {
                    let (id, name) = YOUTUBE_LINKS;
                    settings.push(Setting::new(index, id, name, "default browser other apps", "YouTube links"));
                }
                for ((id, name, description), words) in [(CLEAN_LINKS, "privacy si"), (EXACT_DATES, "time published")] {
                    settings.push(Setting::new(index, id, name, description, words));
                }
                if SYSTEM.changes_icons {
                    let (id, name, description) = APP_ICON;
                    settings.push(Setting { has_control: false, ..Setting::new(index, id, name, description, "") });
                }
                settings.extend(BACKUP.iter().map(|(id, name, words)| Setting::new(index, id, name, words, "backup")));
                let (id, name, words) = DELETE_DATA;
                settings.push(Setting::new(index, id, name, words, "your data"));
            }
            Page::Playback => {
                add_toggles(index, &PLAYBACK, &mut settings);
                let (id, name, description) = QUALITY;
                settings.push(Setting::new(
                    index,
                    id,
                    name,
                    description,
                    "enhancer resolution 1080p 1440p 2160p 4k hd",
                ));
                let (id, name, description) = AV1;
                settings.push(Setting::new(index, id, name, description, "codec format performance sd hardware"));
                let (id, name, description) = CHANNEL_SPEEDS;
                let words = "enhancer always play this channel playback";
                settings.push(Setting { has_control: false, ..Setting::new(index, id, name, description, words) });
                let numbers = [
                    (&DEFAULT_SPEED, "enhancer fine speed control playback faster slower rate"),
                    (&WHEEL_STEP, "enhancer mouse scroll sound"),
                    (&ANIMATION_SPEED, "full screen fullscreen animation transition zoom motion grow slow fast"),
                ];
                let picture = PICTURE_NUMBERS.iter();
                let picture = picture.map(|part| (part, "enhancer picture filters default video colours colors"));
                let is_offered = |id| SYSTEM.animates_full_screen || id != ANIMATION_SPEED.id;
                for (number, words) in numbers.into_iter().chain(picture).filter(|(number, _)| is_offered(number.id)) {
                    let description = number.description.unwrap_or_default();
                    settings.push(Setting::new(index, number.id, number.name, description, words));
                }
                settings.push(Setting::new(
                    index,
                    SCREENSHOT_FOLDER,
                    "Folder for screenshots",
                    "enhancer picture capture save where location",
                    "screenshots",
                ));
                for (id, name, description) in [HDR, HDR_EVERYWHERE].into_iter().filter(|_| SYSTEM.has_hdr) {
                    let words = "high dynamic range colours colors quality bright 10-bit monitor screen";
                    settings.push(Setting::new(index, id, name, description, words));
                }
                if SYSTEM.animates_full_screen {
                    let (id, name, description) = ANIMATES;
                    let words = "full screen fullscreen animation transition zoom motion grow slow fast";
                    settings.push(Setting::new(index, id, name, description, words));
                }
            }
            Page::Feel => settings.extend(
                searchable().map(|(id, name, description, words)| Setting::new(index, id, name, description, words)),
            ),
            Page::Downloads => {
                let downloads = DOWNLOADS.iter();
                settings.extend(
                    downloads.map(|(id, name, words)| Setting::new(index, id, name, words, "downloads offline")),
                );
            }
            Page::Devices => {
                settings
                    .extend(DEVICES.iter().map(|(id, name, words)| Setting::new(index, id, name, words, "devices")));
            }
            Page::Shortcuts => {
                let (id, name, words) = SHORTCUTS;
                settings.push(Setting { has_control: false, ..Setting::new(index, id, name, words, "") });
            }
            Page::Extension(info) => {
                let words = format!("extensions {}", extensions.search_words(info, ""));
                settings.push(Setting::new(index, MAIN_SWITCH, info.name, info.description, &words));
                let mut group = "";
                for option in info.options {
                    if matches!(option.kind, Kind::Heading) {
                        group = option.name;
                    } else {
                        let description = option.description.unwrap_or_default();
                        let group = format!("{group} {}", extensions.search_words(info, option.id));
                        settings.push(Setting::new(index, option.id, option.name, description, &group));
                    }
                }
                if info.id == OVERLAY.id {
                    let (id, name) = ADDRESS;
                    settings.push(Setting::new(index, id, name, "stream twitch browser source url link", ""));
                }
                if info.id == STREAMER.id {
                    let (id, name) = STREAMER_NOW;
                    settings.push(Setting::new(index, id, name, "streamer mode obs stream twitch privacy", ""));
                }
                if info.id == TIDY.id {
                    let (id, name) = SHOW_EVERYTHING;
                    settings.push(Setting::new(index, id, name, "reset defaults unhide restore", ""));
                }
            }
            Page::UserExtensions => {
                let (id, name) = INSTALL;
                settings.push(Setting::new(index, id, name, "your extensions add plugin addon remove", "extensions"));
            }
            Page::About => {
                let words = if has_updates { "update check new download" } else { "" };
                settings
                    .push(Setting { has_control: has_updates, ..Setting::new(index, VERSION, "Version", words, "") });
                if has_updates {
                    let (id, name, description) = LOOKS;
                    settings.push(Setting::new(index, id, name, description, "update updates automatic check"));
                }
                settings.push(Setting::new(index, LICENSE, "License", "", ""));
                settings.push(Setting::new(index, SOURCE, "Source code", "", ""));
                settings.push(Setting::new(
                    index,
                    SUPPORT,
                    "Support FerrisTube",
                    "ko-fi kofi donate donation tip sponsor",
                    "",
                ));
                settings.push(Setting::new(index, MUSIC, "YouTube Music", "aeri ytm-rs songs", ""));
                let group = "bug crash error problem help logs";
                for (id, name, description) in [REPORT, LOGS, DETAILED] {
                    settings.push(Setting::new(index, id, name, description, group));
                }
                settings.push(Setting::new(index, ISSUE, "Report a bug", "github issue", group));
            }
        }
    }
    settings
}

fn add_toggles(page: usize, groups: &'static [ToggleGroup], settings: &mut Vec<Setting>) {
    for group in groups {
        settings.extend(group.toggles.iter().map(|toggle| {
            let words = format!("{} {}", group.name, toggle.words);
            Setting::new(page, toggle.id, toggle.name, toggle.description, &words)
        }));
    }
}
