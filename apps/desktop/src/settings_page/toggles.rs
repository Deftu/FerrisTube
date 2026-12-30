use gpui::prelude::*;
use gpui::{Context, Div, div};

use super::SettingsPage;
use super::rows::{card, heading};
use crate::settings::Settings;
use crate::theme::Theme;

pub struct Toggle {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    // Not on the page, but someone may look for it with them.
    pub words: &'static str,
    get: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
}

pub struct ToggleGroup {
    pub name: &'static str,
    pub toggles: &'static [Toggle],
}

pub const GENERAL: &[ToggleGroup] = &[ToggleGroup {
    name: "Guide",
    toggles: &[Toggle {
        id: "guide",
        name: "Keep the guide open",
        description: "Shows the full guide beside pages when the window is wide enough.",
        words: "",
        get: |settings| settings.guide_open,
        set: |settings, is_on| settings.guide_open = is_on,
    }],
}];

pub static PLAYBACK: [ToggleGroup; 3] = [
    ToggleGroup {
        name: "Videos",
        toggles: &[
            Toggle {
                id: "autoplay",
                name: "Autoplay",
                description: "When a video ends, a suggested one plays next.",
                words: "",
                get: |settings| settings.autoplay,
                set: |settings, is_on| settings.autoplay = is_on,
            },
            Toggle {
                id: "stop-at-end",
                name: "Stop at the end of each video",
                description: "Nothing plays next, not even in a playlist or the queue.",
                words: "enhancer autoplay next countdown",
                get: |settings| settings.playback.stops_at_end,
                set: |settings, is_on| settings.playback.stops_at_end = is_on,
            },
            Toggle {
                id: "resumes",
                name: "Continue where you left off",
                description: "Videos start at the point you last watched to.",
                words: "",
                get: |settings| settings.resumes,
                set: |settings, is_on| settings.resumes = is_on,
            },
            Toggle {
                id: "theater",
                name: "Theater mode",
                description: "Shows videos in the wide player.",
                words: "",
                get: |settings| settings.theater,
                set: |settings, is_on| settings.theater = is_on,
            },
            Toggle {
                id: "always-theater",
                name: "Always start in theater mode",
                description: "Every video opens in the wide player, even if you left it for the last one.",
                words: "enhancer wide cinema",
                get: |settings| settings.playback.starts_in_theater,
                set: |settings, is_on| settings.playback.starts_in_theater = is_on,
            },
            Toggle {
                id: "plays-on-hover",
                name: "Videos play when you hover over them",
                description: "They play without sound on Home, in search and on channel pages. A channel's trailer also starts by itself.",
                words: "channel trailer autoplay",
                get: |settings| settings.plays_on_hover,
                set: |settings, is_on| settings.plays_on_hover = is_on,
            },
            Toggle {
                id: "time-left",
                name: "Show the time left at your speed",
                description: "Beside the time in the player, like \u{201c}12:30 left at 1.5x\u{201d}.",
                words: "enhancer remaining duration",
                get: |settings| settings.playback.shows_time_left,
                set: |settings, is_on| settings.playback.shows_time_left = is_on,
            },
            Toggle {
                id: "media-controls",
                name: "Media keys and system controls",
                description: "The play, pause and skip keys on your keyboard or headset work here, and your system shows what's playing.",
                words: "multimedia headphones earbuds bluetooth lock screen now playing next previous",
                get: |settings| settings.media_controls,
                set: |settings, is_on| settings.media_controls = is_on,
            },
        ],
    },
    ToggleGroup {
        name: "Sound",
        toggles: &[
            Toggle {
                id: "stable-volume",
                name: "Stable volume",
                description: "Makes loud and quiet parts more even, in videos that support it.",
                words: "",
                get: |settings| settings.stable_volume,
                set: |settings, is_on| settings.stable_volume = is_on,
            },
            Toggle {
                id: "voice-boost",
                name: "Voice boost",
                description: "Makes voices easier to hear, in videos that support it.",
                words: "speech dialogue louder clear",
                get: |settings| settings.voice_boost,
                set: |settings, is_on| settings.voice_boost = is_on,
            },
            Toggle {
                id: "original-audio",
                name: "Original audio instead of auto-dubs",
                description: "You can still pick another audio track in the player.",
                words: "enhancer language track translation dubbed",
                get: |settings| settings.playback.prefers_original_audio,
                set: |settings, is_on| settings.playback.prefers_original_audio = is_on,
            },
            Toggle {
                id: "wheel-volume",
                name: "Change the volume with the mouse wheel",
                description: "Works while the pointer is over the player.",
                words: "enhancer scroll louder quieter",
                get: |settings| settings.playback.wheel_changes_volume,
                set: |settings, is_on| settings.playback.wheel_changes_volume = is_on,
            },
        ],
    },
    ToggleGroup {
        name: "Captions",
        toggles: &[Toggle {
            id: "auto-captions",
            name: "Include auto-generated captions",
            description: "When captions are on, videos also start with the ones YouTube made by itself. If this is \
                          off, you can still turn them on in the player.",
            words: "subtitles cc automatic",
            get: |settings| settings.captions.includes_auto_generated,
            set: |settings, is_on| settings.captions.includes_auto_generated = is_on,
        }],
    },
];

impl SettingsPage {
    fn toggle(toggle: &Toggle, cx: &mut Context<Self>) {
        let settings = cx.global_mut::<Settings>();
        let is_on = (toggle.get)(settings);
        (toggle.set)(settings, !is_on);
        cx.global::<Settings>().save(cx);
        // The guide changes along.
        cx.refresh_windows();
    }

    pub(super) fn render_toggles(&self, groups: &'static [ToggleGroup], theme: &Theme, cx: &Context<Self>) -> Div {
        div().children(groups.iter().map(|group| self.render_toggle_group(group, Vec::new(), theme, cx)))
    }

    // `others` go below the switches.
    pub(super) fn render_toggle_group(
        &self,
        group: &'static ToggleGroup,
        others: Vec<Div>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let settings = cx.global::<Settings>();
        let toggles = group.toggles.iter().map(|toggle| {
            let is_on = (toggle.get)(settings);
            self.switch_row(toggle.id, toggle.name, Some(toggle.description), is_on, true, theme, cx)
                .on_click(cx.listener(move |_, _, _, cx| Self::toggle(toggle, cx)))
        });
        div().child(heading(group.name, None, theme)).child(card(theme).children(toggles).children(others))
    }
}
