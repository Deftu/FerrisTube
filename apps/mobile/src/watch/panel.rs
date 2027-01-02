use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_text as text;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, ScrollHandle, SharedString, Window, div, px};

use super::course::Course;
use super::{Watch, WatchEvent};
use crate::piece::filled;
use crate::slide_up::SlideUp;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelKind {
    #[default]
    Description,
    Comments,
    Chapters,
    Transcript,
    Chat,
    // What the channel recommends with its video.
    Cards,
    // The playlist or mix that the video plays in.
    Playlist,
}

// Comes up from below and covers the page, but not the video.
pub struct Panel {
    pub kind: PanelKind,
    sheet: SlideUp,
}

impl Default for Panel {
    fn default() -> Self {
        Self { kind: PanelKind::default(), sheet: SlideUp::new() }
    }
}

impl Watch {
    pub fn has_panel(&self) -> bool {
        self.panel.sheet.is_open()
    }

    // How much of the page a panel covers. It begins right below a video of the usual height.
    pub fn covered(&self) -> f32 {
        if self.panel.sheet.is_there() { self.panel.sheet.shown() } else { 0.0 }
    }

    pub fn show_chapters(&mut self, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Chapters, cx);
    }

    pub fn show_comments(&mut self, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Comments, cx);
    }

    pub(super) fn show_panel(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        self.panel.kind = kind;
        self.panel.sheet.open(cx);
        self.follow_live(cx);
        cx.emit(WatchEvent::PanelMoved);
        cx.notify();
    }

    pub fn close_panel(&mut self, cx: &mut Context<Self>) {
        if self.has_panel() {
            self.panel.sheet.close(cx);
            self.follow_live(cx);
            cx.emit(WatchEvent::PanelMoved);
            cx.notify();
        }
    }

    // One step: from the replies to the comments, and then out.
    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        self.panel.sheet.lean(0.0);
        let is_done = self.panel.kind == PanelKind::Comments
            && self.comments.update(cx, |comments, cx| comments.close_replies(cx));
        if !is_done {
            self.close_panel(cx);
        }
        cx.notify();
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean_panel(&mut self, share: f32, cx: &mut Context<Self>) {
        self.panel.sheet.lean(share);
        cx.notify();
    }

    pub(super) fn render_panel(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.panel.sheet.is_there() {
            return None;
        }
        let has_replies = self.panel.kind == PanelKind::Comments && self.comments.read(cx).has_replies_open();
        let title: SharedString = match self.panel.kind {
            PanelKind::Description => word(Word::Description, cx),
            PanelKind::Chapters => word(Word::Chapters, cx),
            PanelKind::Transcript => word(Word::Transcript, cx),
            PanelKind::Cards => self.info_cards().title(),
            PanelKind::Playlist => self.course().map(Course::title).unwrap_or_default(),
            PanelKind::Comments if has_replies => text::comments::REPLIES.get().into(),
            PanelKind::Comments => word(Word::Comments, cx),
            PanelKind::Chat => self.chat.read(cx).title(),
        };
        let body = match self.panel.kind {
            PanelKind::Comments => filled(&self.comments).into_any_element(),
            PanelKind::Chat => filled(&self.chat).into_any_element(),
            _ => filled(&self.panel_part).into_any_element(),
        };
        let this = cx.weak_entity();
        let is_at_top = move |cx: &App| this.read_with(cx, |this, cx| this.is_panel_at_top(cx)).unwrap_or(false);
        let on_back: Option<fn(&mut Self, &mut Context<Self>)> = has_replies.then_some(Self::go_back);
        let of: fn(&mut Self) -> &mut SlideUp = |this| &mut this.panel.sheet;
        self.panel.sheet.view_with(title, on_back, body, Rc::new(is_at_top), of, window, cx)
    }

    // What is in it, if it has no view of its own.
    pub(super) fn render_panel_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.panel.kind {
            PanelKind::Description => self.render_description(window, cx).into_any_element(),
            PanelKind::Chapters => self.render_chapters(window, cx).into_any_element(),
            PanelKind::Transcript => self.render_transcript(window, cx),
            PanelKind::Cards => self.render_info_cards(window, cx),
            PanelKind::Playlist => self.render_playing(window, cx),
            PanelKind::Comments | PanelKind::Chat => div().into_any_element(),
        }
    }

    fn is_panel_at_top(&self, cx: &App) -> bool {
        let is_up = |scroll: &ScrollHandle| scroll.offset().y >= px(0.0);
        match self.panel.kind {
            PanelKind::Description => self.details.as_ref().is_none_or(|details| is_up(&details.description_scroll)),
            PanelKind::Comments => self.comments.read(cx).is_at_top(),
            PanelKind::Chat => self.chat.read(cx).is_at_top(),
            PanelKind::Cards => is_up(&self.info_cards().scroll),
            PanelKind::Playlist => self.course().is_none_or(Course::is_at_top),
            // Their lists begin where the video is.
            PanelKind::Chapters | PanelKind::Transcript => false,
        }
    }
}
