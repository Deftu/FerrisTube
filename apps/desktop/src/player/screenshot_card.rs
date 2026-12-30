use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, FocusHandle, FontWeight, HoverListenerMode, Image, MouseButton, ObjectFit, SharedString,
    Stateful, Task, Window, div, img, px,
};

use super::layout::Layout;
use super::notes::NoteButton;
use super::progress::HEIGHT as PROGRESS;
use super::speed_menu::chip;
use super::view::PlayerView;
use crate::motion::{Presence, paced};
use crate::saved_playback::Keep;
use crate::settings::Settings;
use crate::theme::white;

// Of the card's picture. One with another shape is shown in the middle of it.
pub const PICTURE: (f32, f32) = (128.0, 72.0);
const TIME: Duration = Duration::from_secs(4);
const APPEAR_TIME: Duration = Duration::from_millis(250);
const VANISH_TIME: Duration = Duration::from_millis(200);
const SLIDE: f32 = 32.0;
const GAP: f32 = 8.0;
// Room for the buttons that full screen has there.
const OVER_BUTTONS: f32 = 70.0;
const OVER_PROMPT: f32 = 48.0;

// The last screenshot, for as long as its card is there.
pub struct Shots {
    shot: Option<Shot>,
    shown: Presence,
    focus: FocusHandle,
    is_hovered: bool,
    is_focused: bool,
    timer: Option<Task<()>>,
    pub work: Option<Task<()>>,
}

#[derive(Clone)]
pub struct Shot {
    pub name: String,
    pub picture: Arc<Image>,
    small: Arc<Image>,
    pub is_copied: bool,
    pub saved: Option<PathBuf>,
    // What happened to it last.
    pub last: Keep,
}

impl Shot {
    pub fn new(name: String, picture: Arc<Image>, small: Arc<Image>) -> Self {
        Self { name, picture, small, is_copied: false, saved: None, last: Keep::default() }
    }

    fn state(&self) -> &'static str {
        match self.last {
            Keep::Clipboard => "Copied",
            Keep::File => "Saved",
        }
    }
}

impl Shots {
    pub fn new(cx: &App) -> Self {
        let shown = Presence::hidden().lasting(APPEAR_TIME, VANISH_TIME);
        let focus = cx.focus_handle();
        Self { shot: None, shown, focus, is_hovered: false, is_focused: false, timer: None, work: None }
    }

    pub fn is_pointed_at(&self) -> bool {
        self.is_hovered && self.shown.is_shown()
    }
}

impl PlayerView {
    pub(super) fn show_shot(&mut self, shot: Shot, cx: &mut Context<Self>) {
        // The small players have no room for the card.
        if self.is_small() {
            let text: SharedString = format!("Screenshot {}", shot.state().to_lowercase()).into();
            self.show_note(text, shot.saved.map(NoteButton::ShowFile), cx);
            return;
        }
        self.drop_shot(Some(&shot), cx);
        self.shots.shot = Some(shot);
        self.shots.shown.set(true);
        self.hide_shot_later(cx);
        cx.notify();
    }

    // The window keeps the small picture until it's told not to.
    fn drop_shot(&mut self, next: Option<&Shot>, cx: &mut Context<Self>) {
        if let Some(shot) = self.shots.shot.take()
            && next.is_none_or(|next| next.small.id() != shot.small.id())
        {
            shot.small.remove_asset(cx);
        }
    }

    fn hide_shot_later(&mut self, cx: &mut Context<Self>) {
        self.shots.timer = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TIME).await;
                let is_used = this.update(cx, |this, cx| {
                    let is_used = this.shots.is_hovered || this.shots.is_focused;
                    this.shots.shown.set(is_used);
                    cx.notify();
                    is_used
                });
                if !matches!(is_used, Ok(true)) {
                    break;
                }
            }
            cx.background_executor().timer(paced(VANISH_TIME)).await;
            let _ = this.update(cx, |this, cx| {
                this.drop_shot(None, cx);
                cx.notify();
            });
        }));
    }

    fn keep_shot_too(&mut self, keep: Keep, cx: &mut Context<Self>) {
        let Some(shot) = self.shots.shot.clone() else { return };
        cx.global_mut::<Settings>().playback.screenshots.keep = keep;
        self.save_settings(cx);
        self.keep_shot(shot, keep, cx);
    }

    pub(super) fn note_shot_focus(&mut self, window: &Window, cx: &App) {
        self.shots.is_focused = self.shots.shot.is_some() && self.shots.focus.contains_focused(window, cx);
    }

    pub(super) fn render_shot(&self, layout: &Layout, window: &Window, cx: &Context<Self>) -> Option<Stateful<Div>> {
        // A menu needs the same place.
        let look = self.shots.shown.look(cx).filter(|_| !self.is_small() && self.menu.is_none())?;
        let shot = self.shots.shot.as_ref()?;
        look.follow(window);
        let row = (self.row_height(layout) + PROGRESS) * self.controls.value();
        let over_prompt = if self.prompt().is_some() { OVER_PROMPT } else { 0.0 };
        let others = self.above_buttons(OVER_BUTTONS) + over_prompt + self.cover_height();
        let bottom = self.clear_preview(row, layout) + others + GAP;
        let save = shot.saved.is_none().then(|| {
            button("save-shot", "Save").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.keep_shot_too(Keep::File, cx);
            }))
        });
        let copy = (!shot.is_copied).then(|| {
            button("copy-shot", "Copy").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.keep_shot_too(Keep::Clipboard, cx);
            }))
        });
        let show = shot.saved.clone().map(|path| {
            button("show-shot", "Show in folder").on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.reveal_path(&path);
            }))
        });
        let card = div()
            .id("screenshot-card")
            .track_focus(&self.shots.focus)
            .absolute()
            .right(px(layout.side - SLIDE * (1.0 - look.value)))
            .bottom(px(bottom))
            .opacity(look.value)
            .p_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(12.0))
            .bg(self.backdrop(0.85))
            .occlude()
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                this.shots.is_hovered = *is_hovered;
                // It gets its whole time again.
                if !is_hovered && this.shots.shown.is_shown() {
                    this.hide_shot_later(cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                img(shot.small.clone())
                    .flex_none()
                    .w(px(PICTURE.0))
                    .h(px(PICTURE.1))
                    .rounded(px(6.0))
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .pr_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(px(14.0))
                    .child(div().pl_1().font_weight(FontWeight::MEDIUM).child(shot.state()))
                    .child(div().flex().gap_1().children(show).children(save).children(copy)),
            );
        Some(card)
    }
}

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    chip(id).px_3().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(white(1.0)).child(label)
}
