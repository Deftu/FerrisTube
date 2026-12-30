use ferristube_backend::normalization;
use ferristube_player::Phase;
use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context, MouseDownEvent, Pixels, Point, anchored, deferred, div, px};
use serde_json::json;

use super::menu::row;
use super::section_loop::Edge;
use super::view::{PlayerEvent, PlayerView};
use crate::browser::open_in_browser;
use crate::icons::Icon;
use crate::popover::separator;
use crate::theme::white;

const MARGIN: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Loop,
    LoopFrom,
    LoopUntil,
    LoopChapter,
    StopLooping,
    Miniplayer,
    PictureInPicture,
    CopyUrl,
    CopyUrlAtTime,
    CopyEmbedCode,
    CopyDebugInfo,
    Troubleshoot,
    Stats,
}

// Where the website's own player leads with it.
const TROUBLESHOOTING: &str = "https://support.google.com/youtube/?p=report_playback";

const ENTRIES: [Entry; 8] = [
    Entry::Miniplayer,
    Entry::PictureInPicture,
    Entry::CopyUrl,
    Entry::CopyUrlAtTime,
    Entry::CopyEmbedCode,
    Entry::CopyDebugInfo,
    Entry::Troubleshoot,
    Entry::Stats,
];

impl Entry {
    fn look(self) -> (Icon, &'static str) {
        match self {
            Self::Loop => (Icon::Loop, "Loop"),
            Self::LoopFrom => (Icon::Loop, "Loop from here"),
            Self::LoopUntil => (Icon::Loop, "Loop until here"),
            Self::LoopChapter => (Icon::LoopOne, "Loop this chapter"),
            Self::StopLooping => (Icon::Close, "Stop looping"),
            Self::Miniplayer => (Icon::Miniplayer, "Miniplayer"),
            Self::PictureInPicture => (Icon::PictureInPicture, "Picture in picture"),
            Self::CopyUrl => (Icon::Link, "Copy video URL"),
            Self::CopyUrlAtTime => (Icon::Link, "Copy video URL at current time"),
            Self::CopyEmbedCode => (Icon::Embed, "Copy embed code"),
            Self::CopyDebugInfo => (Icon::Bug, "Copy debug info"),
            Self::Troubleshoot => (Icon::Help, "Troubleshoot playback issue"),
            Self::Stats => (Icon::Info, "Stats for nerds"),
        }
    }
}

impl PlayerView {
    fn entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let mut entries = Vec::new();
        let is_on_bar = self.context_time.is_some();
        // An ad can't be looped.
        if !self.is_ad() && !is_on_bar {
            entries.push(Entry::Loop);
        }
        if self.offers_section_loop(cx) {
            entries.extend([Entry::LoopFrom, Entry::LoopUntil]);
        }
        if is_on_bar && self.can_loop_section() && self.facts.chapters.len() > 1 {
            entries.push(Entry::LoopChapter);
        }
        if self.has_repeat() && self.can_loop_section() {
            entries.push(Entry::StopLooping);
        }
        if !is_on_bar {
            entries.extend(ENTRIES);
        }
        entries
    }

    // The bar has a menu of its own, for the time that is under the pointer.
    pub(super) fn open_bar_menu(&mut self, position: Point<Pixels>, time: f64, cx: &mut Context<Self>) -> bool {
        self.context_time = (self.content.is_some() && !self.is_small()).then_some(time);
        if self.context_time.is_none() || self.entries(cx).is_empty() {
            self.context_time = None;
            return false;
        }
        self.context_choice = None;
        self.context_menu = Some(position);
        cx.notify();
        true
    }

    // The chapter that the menu is about.
    fn context_chapter(&self) -> Option<f64> {
        self.facts.chapter_at(self.context_time?).map(|chapter| chapter.start)
    }

    fn is_checked(&self, entry: Entry) -> bool {
        match entry {
            Entry::Loop => self.is_looping,
            Entry::LoopChapter => {
                self.repeated_chapter().is_some() && self.repeated_chapter() == self.context_chapter()
            }
            _ => false,
        }
    }

    pub(super) fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.context_time = None;
        self.context_choice = None;
        cx.notify();
    }

    pub(super) fn on_context_menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.context_menu.is_none() {
            return false;
        }
        let entries = self.entries(cx);
        let (count, chosen) = (entries.len(), self.context_choice);
        match key {
            "escape" => self.close_context_menu(cx),
            "down" => self.context_choice = Some(chosen.map_or(0, |index| (index + 1) % count)),
            "up" => self.context_choice = Some(chosen.filter(|&index| index > 0).unwrap_or(count) - 1),
            "enter" | "space" => {
                if let Some(&entry) = chosen.and_then(|index| entries.get(index)) {
                    self.choose(entry, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn choose(&mut self, entry: Entry, cx: &mut Context<Self>) {
        let time = self.context_time.or_else(|| Some(self.status()?.position)).unwrap_or(0.0);
        let chapter = self.context_chapter();
        self.close_context_menu(cx);
        match entry {
            Entry::Loop => self.is_looping = !self.is_looping,
            Entry::LoopFrom => self.mark_section(Edge::Start, time, cx),
            Entry::LoopUntil => self.mark_section(Edge::End, time, cx),
            Entry::LoopChapter => {
                if let Some(start) = chapter {
                    self.toggle_chapter_repeat(start, cx);
                }
            }
            Entry::StopLooping => self.stop_repeat(cx),
            Entry::Miniplayer => cx.emit(PlayerEvent::Miniplayer),
            Entry::PictureInPicture => cx.emit(PlayerEvent::PictureInPicture),
            Entry::Troubleshoot => open_in_browser(TROUBLESHOOTING, cx),
            Entry::Stats => self.are_stats_open = !self.are_stats_open,
            Entry::CopyUrl | Entry::CopyUrlAtTime | Entry::CopyEmbedCode | Entry::CopyDebugInfo => {
                if let Some(text) = self.text_of(entry, cx) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.feedback.show(entry.look().0, None);
                }
            }
        }
    }

    fn text_of(&self, entry: Entry, cx: &Context<Self>) -> Option<String> {
        let content = self.content.as_ref()?;
        let (id, playback) = (&content.player.video_id, &content.screen.playback);
        Some(match entry {
            Entry::CopyUrlAtTime => format!("https://youtu.be/{id}?t={}", playback.position() as u64),
            Entry::CopyEmbedCode => format!(
                "<iframe width=\"560\" height=\"315\" src=\"https://www.youtube.com/embed/{id}\" title=\"{}\" \
                 frameborder=\"0\" allow=\"accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; \
                 picture-in-picture; web-share\" referrerpolicy=\"strict-origin-when-cross-origin\" \
                 allowfullscreen></iframe>",
                escape(&content.player.title)
            ),
            Entry::CopyDebugInfo => {
                let (status, stats) = (playback.status(), playback.stats());
                let audio = &content.audio;
                let info = json!({
                    "app": concat!("FerrisTube ", env!("CARGO_PKG_VERSION")),
                    "video_id": id,
                    "state": match status.phase {
                        Phase::Playing => "playing",
                        Phase::Paused => "paused",
                        Phase::Buffering => "buffering",
                        Phase::Ended => "ended",
                    },
                    "position": status.position,
                    "duration": status.duration,
                    "buffered": status.buffered,
                    "speed": self.rate(),
                    "error": status.error,
                    "resolution": format!("{}x{}@{:.0}", stats.width, stats.height, stats.frame_rate),
                    "video_codec": stats.codec.to_string(),
                    "hardware_decoding": stats.is_hardware,
                    "frames": stats.shown,
                    "dropped_frames": stats.dropped,
                    "audio_codec": if audio.is_opus { "opus" } else { "aac" },
                    "audio_bitrate": audio.bitrate,
                    "loudness_db": audio.loudness_db,
                    "volume": Self::volume(cx),
                    "normalized_volume": Self::volume(cx) * normalization(audio.loudness_db),
                    "stable_volume": audio.is_stable_volume,
                    "voice_boost": audio.is_voice_boost,
                });
                format!("{info:#}")
            }
            _ => format!("https://youtu.be/{id}"),
        })
    }

    pub(super) fn render_context_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let position = self.context_menu?;
        let rows = self.entries(cx).into_iter().enumerate().map(|(index, entry)| {
            let (icon, label) = entry.look();
            let starts_group = index > 0 && matches!(entry, Entry::Miniplayer | Entry::CopyUrl | Entry::CopyDebugInfo);
            let row = row(("context-entry", index))
                .h(px(40.0))
                .px_4()
                .gap_4()
                .when(self.context_choice == Some(index), |row| row.bg(white(0.1)))
                .child(icon.view(24.0, white(1.0)))
                .child(div().flex_1().whitespace_nowrap().child(label))
                .when(self.is_checked(entry), |row| row.child(Icon::Check.view(24.0, white(1.0))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.choose(entry, cx);
                }));
            div().when(starts_group, |part| part.child(separator(white(0.2)))).child(row)
        });
        let menu = div()
            .id("context-menu")
            .min_w(px(if self.context_time.is_some() { 220.0 } else { 280.0 }))
            .occlude()
            .py_2()
            .rounded(px(12.0))
            .bg(self.backdrop(0.85))
            .text_color(white(1.0))
            .text_size(px(14.0))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.menu_closed_at = Some(event.position);
                this.close_context_menu(cx);
            }))
            .children(rows);
        Some(
            deferred(anchored().position(position).snap_to_window_with_margin(px(MARGIN)).child(menu))
                .into_any_element(),
        )
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}
