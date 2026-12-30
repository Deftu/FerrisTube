use ferristube_gpui_sys::SYSTEM;
use ferristube_player::Phase;
use gpui::{Context, KeyDownEvent, Window};

use super::caption_track::CaptionKeys;
use super::hold::Trigger;
use super::look_around::Way;
use super::section_loop::Edge;
use super::view::{PlayerEvent, PlayerView, Shape, Stage};
use crate::icons::Icon;
use crate::shortcuts::Shortcut;

const SPEED_STEP: f64 = 0.25;
const SPEEDS: [f64; 2] = [0.25, 2.0];
const DEFAULT_FRAME_RATE: f64 = 30.0;
// Going back this soon after a chapter's start goes to the one before it.
const CHAPTER_START: f64 = 2.0;

impl PlayerView {
    // Returns false for keys that the player doesn't use.
    pub fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let keystroke = &event.keystroke;
        let (key, modifiers) = (keystroke.key.as_str(), keystroke.modifiers);
        let is_plain = !modifiers.alt && !modifiers.platform;
        if is_plain && self.on_context_menu_key(key, cx) {
            return true;
        }
        if is_plain && !modifiers.control && self.on_volume_key(key, cx) {
            return true;
        }
        let is_first = !event.is_held;
        let shortcut = if self.is_sphere() { Shortcut::in_sphere(keystroke) } else { Shortcut::of(keystroke) };
        let Some(shortcut) = shortcut else {
            let is_answer = key == "enter" && is_first && is_plain && !modifiers.control && self.answer_prompt(cx);
            if is_answer {
                self.touch(cx);
            }
            return is_answer;
        };
        if let Some(way) = Way::of(shortcut) {
            if is_first {
                self.hold_view(way, key, window, cx);
            }
            return true;
        }
        if self.on_caption_key(shortcut, event.is_held, cx) {
            self.touch(cx);
            return true;
        }
        match shortcut {
            Shortcut::PreviousChapter | Shortcut::NextChapter => {
                return self.jump_to_chapter(shortcut == Shortcut::NextChapter, cx);
            }
            Shortcut::PlayPause | Shortcut::PlayFast if !is_first => {}
            Shortcut::PlayFast => self.start_hold(Trigger::Key { key: key.to_owned(), toggles: false }, cx),
            Shortcut::PlayPause if Shortcut::is_held_to_play_fast(keystroke) => {
                self.start_hold(Trigger::Key { key: key.to_owned(), toggles: true }, cx);
            }
            Shortcut::PlayPause => self.toggle_playing_with_icon(cx),
            Shortcut::Back5 => self.jump_by(-5.0, cx),
            Shortcut::Forward5 => self.jump_by(5.0, cx),
            Shortcut::Back10 => self.jump_by(-10.0, cx),
            Shortcut::Forward10 => self.jump_by(10.0, cx),
            Shortcut::Louder => self.step_volume(true, cx),
            Shortcut::Quieter => self.step_volume(false, cx),
            Shortcut::Mute if is_first => self.toggle_mute_by_key(cx),
            Shortcut::FullScreen | Shortcut::Miniplayer if self.is_pip() => return false,
            Shortcut::FullScreen if is_first => self.toggle_full_screen(window, cx),
            Shortcut::Theater if is_first && !self.is_small() => cx.emit(PlayerEvent::TheaterToggled),
            Shortcut::AmbientLight if SYSTEM.has_glow && is_first && !self.is_small() => {
                self.toggle_ambient_light_by_key(cx)
            }
            Shortcut::Miniplayer if is_first && self.shape == Shape::Mini => cx.emit(PlayerEvent::Expand),
            Shortcut::Miniplayer if is_first => cx.emit(PlayerEvent::Miniplayer),
            Shortcut::PictureInPicture if is_first && !self.is_pip() => cx.emit(PlayerEvent::PictureInPicture),
            Shortcut::Screenshot if is_first => self.take_screenshot(cx),
            Shortcut::LoopFrom if is_first => self.mark_section_by_key(Edge::Start, cx),
            Shortcut::LoopUntil if is_first => self.mark_section_by_key(Edge::End, cx),
            Shortcut::StopLooping if is_first && self.has_repeat() => {
                self.stop_repeat(cx);
                self.feedback.show(Icon::Loop, Some("Loop off".into()));
            }
            Shortcut::MostReplayed if is_first => self.go_to_most_replayed(cx),
            Shortcut::Loop if is_first && !self.is_ad() => {
                self.is_looping = !self.is_looping;
                self.feedback.show(Icon::Loop, Some(if self.is_looping { "Loop on" } else { "Loop off" }.into()));
            }
            Shortcut::Stats if is_first && !self.is_small() => self.are_stats_open = !self.are_stats_open,
            Shortcut::Extensions if is_first && !self.is_small() => self.toggle_extensions_by_key(cx),
            Shortcut::NextVideo if is_first => self.go_next(cx),
            Shortcut::PreviousVideo if is_first => self.go_previous(cx),
            Shortcut::Search => cx.emit(PlayerEvent::FocusSearch),
            Shortcut::Start => self.seek(self.span().start, cx),
            Shortcut::End => self.seek(self.duration(), cx),
            Shortcut::Part => {
                let Ok(digit) = key.parse::<u8>() else { return false };
                let span = self.span();
                self.seek(span.start + (span.end - span.start) * f64::from(digit) / 10.0, cx);
            }
            Shortcut::Close if self.menu.take().is_some() => cx.notify(),
            Shortcut::Close if self.close_ad_reasons(cx) => {}
            Shortcut::Close if self.leave_fine(cx) => {}
            Shortcut::Close if window.is_fullscreen() => self.toggle_full_screen(window, cx),
            Shortcut::Close if self.shape == Shape::Mini => cx.emit(PlayerEvent::Close),
            Shortcut::Slower => self.step_speed(-SPEED_STEP, cx),
            Shortcut::Faster => self.step_speed(SPEED_STEP, cx),
            Shortcut::PreviousFrame => self.step_frame(-1.0, cx),
            Shortcut::NextFrame => self.step_frame(1.0, cx),
            _ => return false,
        }
        self.touch(cx);
        true
    }

    // In seconds, with the length of the video. Nothing for one that has no end.
    pub fn position_of(&self, video_id: &str) -> Option<(f64, f64)> {
        let duration = self.duration();
        let content = self.content.as_ref().filter(|content| content.player.video_id == video_id)?;
        if content.player.is_live() || duration <= 0.0 {
            return None;
        }
        let position = if self.is_ad() { 0.0 } else { self.status()?.position };
        Some((position.min(duration), duration))
    }

    // The website jumps further in a fast video, but still shows the usual number.
    fn jump_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(status) = self.status().filter(|_| !self.is_ad()) else { return };
        if (status.phase == Phase::Ended && seconds > 0.0) || !self.can_jump(seconds > 0.0) {
            return;
        }
        let position = status.position;
        let reaches_start = seconds < 0.0 && position - self.span().start <= -seconds;
        self.feedback.jump(seconds > 0.0, seconds.abs() as u32, reaches_start);
        self.seek(position + seconds * self.speed, cx);
    }

    fn step_frame(&mut self, frames: f64, cx: &mut Context<Self>) {
        if self.is_playing() {
            return;
        }
        let Some(content) = &self.content else { return };
        let (rate, position) = (content.screen.playback.stats().frame_rate, content.screen.playback.position());
        let rate = Some(rate).filter(|&rate| rate > 0.0).unwrap_or(DEFAULT_FRAME_RATE);
        self.seek(position + frames / rate, cx);
    }

    fn step_speed(&mut self, step: f64, cx: &mut Context<Self>) {
        if self.is_ad() {
            return;
        }
        let [slowest, fastest] = SPEEDS;
        self.set_speed((self.speed + step).clamp(slowest, fastest), cx);
        let icon = if step > 0.0 { Icon::FastForward } else { Icon::Rewind };
        self.feedback.show(icon, Some(format!("{}x", self.speed).into()));
    }

    fn jump_to_chapter(&mut self, is_forward: bool, cx: &mut Context<Self>) -> bool {
        let (Stage::Video, Some(content)) = (&self.stage, &self.content) else { return false };
        let position = content.screen.playback.position();
        let chapter = if is_forward {
            self.facts.chapters.iter().find(|chapter| chapter.start > position)
        } else {
            self.facts.chapters.iter().rev().find(|chapter| chapter.start < (position - CHAPTER_START).max(0.0))
        };
        let Some(chapter) = chapter.or_else(|| self.facts.chapters.first().filter(|_| !is_forward)) else {
            return false;
        };
        let (title, start) = (chapter.title.clone(), chapter.start);
        self.feedback.show_message(title);
        self.seek(start, cx);
        self.touch(cx);
        true
    }

    pub(super) fn go_next(&mut self, cx: &mut Context<Self>) {
        self.feedback.show(Icon::Next, None);
        cx.emit(PlayerEvent::Next);
    }

    pub(super) fn go_previous(&mut self, cx: &mut Context<Self>) {
        if self.has_previous {
            self.feedback.show(Icon::Previous, None);
            cx.emit(PlayerEvent::Previous);
        }
    }
}
