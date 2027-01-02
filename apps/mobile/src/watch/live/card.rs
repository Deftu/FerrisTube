use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, FontWeight, Role, SharedString, div, px};

use super::super::{PanelKind, Watch};
use super::LiveChat;
use crate::letters::Grows;
use crate::press::Touchable;
use crate::tools::hides;

// As wide as the card with the comments. The rest is guessed.
const SIDE: f32 = 12.0;
const HEIGHT: f32 = 60.0;
const RADIUS: f32 = 12.0;

impl Watch {
    // Below the video, with nothing of the chat itself: that would take a connection which nobody has asked for.
    pub(in crate::watch) fn render_chat_card(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let chat = self.chat.read(cx);
        if !chat.is_offered() || hides(Part::LiveChat, cx) {
            return None;
        }
        let title = if chat.is_replay() { text::chat::TITLE_REPLAY.get() } else { text::chat::TITLE.get() };
        let reason = chat.reason().map(|reason| SharedString::from(reason.to_owned()));
        let is_open = reason.is_none();
        let words = match reason {
            Some(reason) => reason,
            None if chat.is_replay() => text::chat::OFFER_REPLAY.get().into(),
            None => text::chat::OFFER.get().into(),
        };
        let card = div()
            .id("live-chat")
            .tall(HEIGHT)
            .px(px(SIDE))
            .rounded(px(RADIUS))
            .bg(theme.chip)
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(14.0)).line_height(px(20.0)).font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(theme.text_secondary)
                            .child(words),
                    ),
            );
        let card: AnyElement = match is_open {
            true => card
                .role(Role::Button)
                .aria_label(title)
                .ripples(theme)
                .on_click(cx.listener(|this, _, _, cx| this.show_panel(PanelKind::Chat, cx)))
                .child(Icon::ExpandMore.view(24.0, theme.text))
                .into_any_element(),
            false => card.into_any_element(),
        };
        Some(div().mx(px(SIDE)).child(card))
    }

    // Whether there is a chat in the place of the comments, for a button that leads to either of them.
    pub fn has_chat_instead(&self, cx: &App) -> bool {
        self.has_open_chat(cx) && !self.chat.read(cx).is_replay() && !self.has_comment_card(cx)
    }

    pub fn has_open_chat(&self, cx: &App) -> bool {
        let chat = self.chat.read(cx);
        chat.is_offered() && chat.reason().is_none() && !hides(Part::LiveChat, cx)
    }

    pub fn chat(&self) -> &Entity<LiveChat> {
        &self.chat
    }

    // Where people talk about the video.
    pub fn show_talk(&mut self, cx: &mut Context<Self>) {
        let kind = if self.has_chat_instead(cx) { PanelKind::Chat } else { PanelKind::Comments };
        self.show_panel(kind, cx);
    }

    // Nobody can comment on a stream while it's live, and its card would only say so.
    pub fn has_comment_card(&self, cx: &App) -> bool {
        let chat = self.chat.read(cx);
        let is_live = chat.is_offered() && !chat.is_replay();
        !hides(Part::Comments, cx) && !(is_live && self.comments.read(cx).first().is_none())
    }
}
