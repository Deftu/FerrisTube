use ferristube_backend::{Word, word};
use ferristube_innertube::LikeStatus;
use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, Hsla, ObjectFit, SharedString, Stateful, div, img, px};

use super::layout::COLUMN;
use super::panel::Panel;
use super::short_view::{ShortEvent, ShortView};
use crate::cards::hides_counts;
use crate::icons::Icon;
use crate::player::backdrop;
use crate::streamer::without_handles;
use crate::theme::{Theme, black, white};
use crate::tooltip::tooltip;

const ICON: f32 = 24.0;
const LABEL: f32 = 12.0;
const LABEL_LINE: f32 = 18.0;
const SOUND_RADIUS: f32 = 6.0;
// How much smaller the sound's picture is than a button.
const SOUND_INSET: f32 = 8.0;

struct Colors {
    text: Hsla,
    chip: Hsla,
    hover: Hsla,
    pressed: Hsla,
}

impl Colors {
    fn over_video(is_hdr: bool) -> Self {
        // What is behind them starts out darker in HDR.
        let (hover, pressed) = if is_hdr { (0.85, 0.95) } else { (0.6, 0.8) };
        Self { text: white(1.0), chip: backdrop(0.4, is_hdr), hover: black(hover), pressed: black(pressed) }
    }

    fn beside_video(theme: &Theme) -> Self {
        Self {
            text: theme.text.into(),
            chip: theme.chip.into(),
            hover: theme.chip_hover.into(),
            pressed: theme.text.opacity(0.3).into(),
        }
    }
}

impl ShortView {
    pub(super) fn render_buttons(&self, cx: &Context<Self>) -> Div {
        let is_over_video = self.frame.is_edge_to_edge;
        let colors = &match is_over_video {
            true => Colors::over_video(self.shows_hdr()),
            false => Colors::beside_video(cx.global::<Theme>()),
        };
        let has_no_counts = hides_counts(cx);
        let icon = |icon: Icon| icon.view(ICON, colors.text).into_any_element();
        let opens = |panel: Panel| cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ShortEvent::Toggle(panel)));
        let column = div()
            .w(px(COLUMN))
            .when(!is_over_video, |column| column.h(px(self.frame.height)))
            .text_color(colors.text)
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .justify_end()
            .when(!is_over_video, |column| column.pb_2())
            .gap(px(self.frame.button_gap));
        let like = self.about.as_ref().map(|about| {
            let (heart, count, tip) = match about.like_status {
                LikeStatus::Liked => (Icon::Heart, &about.likes_when_liked, Word::Unlike),
                _ => (Icon::HeartOutline, &about.likes, Word::Like),
            };
            let heart = about.pop.view(heart.view(ICON, colors.text), "like-pop");
            let label = count.clone().filter(|_| !has_no_counts).unwrap_or_else(|| word(Word::Like, cx));
            self.button("like", heart, Some(label), word(tip, cx), colors)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_like(cx)))
        });
        let comments = self.about.as_ref().filter(|_| Self::has_comments_button(cx)).map(|about| {
            let label =
                about.comment_count.clone().filter(|_| !has_no_counts).unwrap_or_else(|| word(Word::Comments, cx));
            self.button("comments", icon(Icon::Comment), Some(label), word(Word::Comments, cx), colors)
                .on_click(opens(Panel::Comments))
        });
        let save = self
            .button("save", icon(Icon::Save), Some(word(Word::Save, cx)), word(Word::SaveToPlaylist, cx), colors)
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| this.save(event.position(), cx)));
        let share = self
            .button("share", icon(Icon::Share), Some(word(Word::Share, cx)), word(Word::Share, cx), colors)
            .on_click(cx.listener(|this, _, _, cx| this.share(cx)));
        let remix = self
            .button("remix", icon(Icon::Remix), Some(word(Word::Remix, cx)), "Remix in your browser".into(), colors)
            .on_click(cx.listener(|this, _, _, cx| this.remix(cx)));
        let more = self
            .button("more-actions", icon(Icon::MoreHorizontal), None, word(Word::MoreActions, cx), colors)
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| this.open_menu(event.position(), cx)));
        let sound = self.about.as_ref().and_then(|about| {
            let sound = about.texts.sound.as_ref()?;
            let picture = about.sound_picture.clone();
            Some(
                div()
                    .id("sound")
                    .size(px(self.frame.button - SOUND_INSET))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(SOUND_RADIUS))
                    .bg(colors.chip)
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.8))
                    .tooltip(tooltip(without_handles(&sound.title, cx)))
                    .child(match picture {
                        Some(picture) => img(picture)
                            .size_full()
                            .rounded(px(SOUND_RADIUS))
                            .object_fit(ObjectFit::Cover)
                            .into_any_element(),
                        None => icon(Icon::Music),
                    })
                    .on_click(opens(Panel::Sound)),
            )
        });
        column.child(more).children(like).children(comments).child(save).child(share).child(remix).children(sound)
    }

    fn button(
        &self,
        id: &'static str,
        icon: AnyElement,
        label: Option<SharedString>,
        tip: SharedString,
        colors: &Colors,
    ) -> Stateful<Div> {
        let (hover, pressed) = (colors.hover, colors.pressed);
        div()
            .id(id)
            .group(id)
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .tooltip(tooltip(tip))
            .child(
                div()
                    .id("circle")
                    .size(px(self.frame.button))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(colors.chip)
                    .group_hover(id, move |style| style.bg(hover))
                    .group_active(id, move |style| style.bg(pressed))
                    .child(icon),
            )
            .children(label.map(|label| {
                div().max_w(px(COLUMN)).truncate().text_size(px(LABEL)).line_height(px(LABEL_LINE)).child(label)
            }))
    }
}
