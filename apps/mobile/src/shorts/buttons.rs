use std::rc::Rc;

use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::LikeStatus;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::white;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, ObjectFit, Role, SharedString, Stateful, Window, div, img,
    px,
};

use super::panel::Panel;
use super::short::{Short, ShortEvent};
use crate::destination::{Destination, PageEvent, SoundLink};
use crate::letters::{Grows, are_large, beside};

// All guessed.
const COLUMN: (f32, f32) = (64.0, 80.0);
const BUTTON: f32 = 60.0;
const ICON: f32 = 28.0;
const LABEL: f32 = 12.0;
const LINE: f32 = 16.0;
const SOUND: f32 = 36.0;
const SOUND_RADIUS: f32 = 6.0;
const BELOW: f32 = 24.0;
// On a page that is lower than this, as on a phone on its side, the buttons have no names.
const LOW_PAGE: f32 = 520.0;
const LOW_BUTTON: f32 = 42.0;

// How wide the buttons are, whose names can have large letters.
pub fn column() -> f32 {
    if are_large() { COLUMN.1 } else { COLUMN.0 }
}

impl Short {
    // The page below takes every finger, so that a swipe can begin on the buttons, and hands them the taps.
    pub(super) fn render_buttons(&self, height: f32, cx: &Context<Self>) -> Div {
        let is_low = height < LOW_PAGE;
        let icon = |icon: Icon| icon.view(ICON, white(1.0)).into_any_element();
        let column = div()
            .absolute()
            .right_0()
            .bottom(px(BELOW))
            .w(px(column()))
            .flex()
            .flex_col()
            .items_center()
            .when(!is_low, |column| column.gap_1());
        // Until its details are there, the first three only keep their places.
        let about = self.about.as_ref();
        let status = about.map_or(LikeStatus::None, |about| about.like_status);
        let (is_liked, is_disliked) = (status == LikeStatus::Liked, status == LikeStatus::Disliked);
        let likes = about.and_then(|about| if is_liked { about.likes_when_liked.clone() } else { about.likes.clone() });
        let likes = likes.unwrap_or_else(|| word(Word::Like, cx));
        let thumb = if is_liked { Icon::Heart } else { Icon::HeartOutline }.view(ICON, white(1.0));
        let thumb = about.map_or_else(|| icon(Icon::HeartOutline), |about| about.pop.view(thumb, "like-pop"));
        let like = button("like", thumb, word(Word::Like, cx), Some(likes), is_low)
            .aria_selected(is_liked)
            .on_click(presses(cx, |this, cx| this.rate(LikeStatus::Liked, cx)));
        // YouTube has it behind the dots. Whoever wants the number sees it here.
        let dislikes = self.dislikes.as_ref().map(|count| {
            div()
                .h(px(beside(LABEL, LINE)))
                .mt(px(-4.0))
                .flex()
                .items_center()
                .gap(px(3.0))
                .text_size(px(LABEL))
                .font_weight(FontWeight::MEDIUM)
                .child(if is_disliked { Icon::Disliked } else { Icon::Dislike }.view(LABEL, white(1.0)))
                .child(count.short.clone())
        });
        let count = about.and_then(|about| about.comment_count.clone()).unwrap_or_else(|| word(Word::Comments, cx));
        let comments = button("comments", icon(Icon::Comment), word(Word::Comments, cx), Some(count), is_low)
            .on_click(presses(cx, |_, cx| cx.emit(ShortEvent::Open(Panel::Comments))));
        let save = button("save", icon(Icon::Save), word(Word::Save, cx), Some(word(Word::Save, cx)), is_low)
            .on_click(presses(cx, |this, cx| cx.emit(ShortEvent::Page(PageEvent::Save(this.id.clone())))));
        let share = button("share", icon(Icon::Share), word(Word::Share, cx), Some(word(Word::Share, cx)), is_low)
            .on_click(presses(cx, Self::share));
        let more = button(
            "more",
            icon(Icon::MoreHorizontal),
            word_or(Word::MoreActions, text::common::MORE.get(), cx),
            None,
            true,
        )
        .on_click(presses(cx, Self::open_menu));
        let room = about.is_none().then(|| div().mt_2().size(px(SOUND)));
        column
            .child(like)
            .children(dislikes)
            .children([comments, save, share, more])
            .children(self.render_sound(cx))
            .children(room)
    }

    fn render_sound(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let about = self.about.as_ref()?;
        let sound = about.texts.sound.as_ref()?;
        let picture = match about.sound_picture.clone() {
            Some(picture) => {
                img(picture).size_full().rounded(px(SOUND_RADIUS)).object_fit(ObjectFit::Cover).into_any_element()
            }
            None => Icon::Music.view(20.0, white(1.0)).into_any_element(),
        };
        let button = div()
            .id("sound")
            .role(Role::Button)
            .aria_label(sound.title.clone())
            .mt_2()
            .size(px(SOUND))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(SOUND_RADIUS))
            .border_2()
            .border_color(white(0.9))
            .bg(white(0.2))
            .child(picture);
        let shorts = sound.shorts.clone();
        let Some(token) = shorts else { return Some(button) };
        let (name, owner) = (sound.name.clone(), sound.owner.clone());
        let link = Rc::new(SoundLink { name, owner, token });
        Some(button.on_click(presses(cx, move |_, cx| Self::go(Destination::Sound(link.clone()), cx))))
    }
}

// The Short below it stays as it is.
pub fn presses(
    cx: &Context<Short>,
    act: impl Fn(&mut Short, &mut Context<Short>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        act(this, cx);
    })
}

fn button(
    id: &'static str,
    icon: AnyElement,
    name: SharedString,
    label: Option<SharedString>,
    is_low: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .flex_none()
        .w(px(column()))
        .tall(if is_low { LOW_BUTTON } else { BUTTON })
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .child(icon)
        .children(label.filter(|_| !is_low).map(|label| {
            let label = div().max_w_full().truncate().child(label);
            label.text_size(px(LABEL)).line_height(px(LINE)).font_weight(FontWeight::MEDIUM)
        }))
}
