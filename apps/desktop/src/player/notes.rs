use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, SharedString, Stateful, Task, Window, div, px, transparent_black};

use super::layout::Layout;
use super::view::PlayerView;
use crate::motion::Presence;
use crate::theme::{black, white};

const TIME: Duration = Duration::from_secs(6);
const TOP: f32 = 20.0;
// Below the small player's buttons, and the line about paid promotion.
const LOWER_TOP: f32 = 48.0;
const ROOMY_FROM: f32 = 720.0;

// A message over the video that something can be done about.
pub struct Notes {
    note: Option<Note>,
    presence: Presence,
    timer: Option<Task<()>>,
}

#[derive(Clone)]
pub struct Note {
    pub text: SharedString,
    pub button: Option<NoteButton>,
}

#[derive(Clone)]
pub enum NoteButton {
    ShowFile(PathBuf),
    SleepLater,
}

impl Default for Notes {
    fn default() -> Self {
        Self { note: None, presence: Presence::hidden(), timer: None }
    }
}

impl NoteButton {
    fn label(&self) -> &'static str {
        match self {
            Self::ShowFile(_) => "Show in folder",
            Self::SleepLater => "Add 10 minutes",
        }
    }
}

impl PlayerView {
    // Goes away by itself.
    pub(super) fn show_note(&mut self, text: SharedString, button: Option<NoteButton>, cx: &mut Context<Self>) {
        self.notes.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TIME).await;
            let _ = this.update(cx, Self::hide_note);
        }));
        self.put_note(Note { text, button }, cx);
    }

    // Stays until something else takes its place.
    pub(super) fn keep_note(&mut self, text: SharedString, button: Option<NoteButton>, cx: &mut Context<Self>) {
        self.notes.timer = None;
        self.put_note(Note { text, button }, cx);
    }

    fn put_note(&mut self, note: Note, cx: &mut Context<Self>) {
        self.notes.note = Some(note);
        self.notes.presence.set(true);
        cx.notify();
    }

    pub(super) fn hide_note(&mut self, cx: &mut Context<Self>) {
        self.notes.timer = None;
        self.notes.presence.set(false);
        cx.notify();
    }

    fn press_note(&mut self, button: &NoteButton, cx: &mut Context<Self>) {
        self.hide_note(cx);
        match button {
            NoteButton::ShowFile(path) => cx.reveal_path(path),
            NoteButton::SleepLater => self.sleep_later(cx),
        }
    }

    pub(super) fn render_note(&self, layout: &Layout, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let look = self.notes.presence.look(cx)?;
        let note = self.notes.note.as_ref()?;
        look.follow(window);
        let is_low = self.is_small() || (self.is_promotion_shown() && layout.width < ROOMY_FROM);
        let button = note.button.clone().map(|button| self.render_note_button(button, cx));
        let bubble = div()
            .id("note")
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_x_2()
            .min_h(px(40.0))
            .px_4()
            .py_1()
            .rounded(px(20.0))
            .bg(black(0.8))
            .text_size(px(if self.is_small() { 12.0 } else { 14.0 }))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(note.text.clone())
            .children(button);
        let row = div().absolute().top(px(if is_low { LOWER_TOP } else { TOP })).left_0().right_0();
        Some(row.px(px(layout.side)).flex().justify_center().opacity(look.value).child(bubble))
    }

    fn render_note_button(&self, button: NoteButton, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("note-button")
            .tab_index(0)
            .h(px(32.0))
            .px(px(10.0))
            .mr(px(-8.0))
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|style| style.border_color(white(1.0)))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.dark.link)
            .hover(|style| style.bg(white(0.1)))
            .cursor_pointer()
            .child(button.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.press_note(&button, cx);
            }))
    }
}
