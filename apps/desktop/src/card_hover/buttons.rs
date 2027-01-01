use std::rc::Rc;

use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{App, ClickEvent, Context, Div, FontWeight, SharedString, Stateful, TextRun, Window, div, px};

use super::CardHover;
use crate::card_state::{CardDeed, CardState};
use crate::context_menu::Action;
use crate::icons::Icon;
use crate::motion::{GLIDE_TIME, SLIDE, Transition};
use crate::navigation::PageEvent;
use crate::theme::{Theme, black, white};

const SIZE: f32 = 28.0;
const TEXT: f32 = 12.0;
const PADDING: f32 = 8.0;

// How far the text of each button is out.
pub struct Labels {
    save: Transition,
    queue: Transition,
}

impl Default for Labels {
    fn default() -> Self {
        Self { save: Transition::at(0.0), queue: Transition::at(0.0) }
    }
}

impl CardHover {
    pub(super) fn render_buttons(&self, card: &Rc<CardState>, window: &Window, cx: &Context<Self>) -> Div {
        let (is_saved, is_queued) = (card.is_saved.get(), card.is_queued.get());
        let label = |is_done: bool, label: Word| word(if is_done { Word::Added } else { label }, cx);
        let save = picture_button("watch-later", if is_saved { Icon::Check } else { Icon::WatchLater })
            .children(sliding(label(is_saved, Word::WatchLater), self.labels.save, window, cx))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| slide(&mut this.labels.save, *is_over, cx)))
            .on_click(self.does(card, CardDeed::Save(!is_saved), cx));
        let queue = picture_button("add-to-queue", if is_queued { Icon::Check } else { Icon::AddToQueue })
            .children(sliding(label(is_queued, Word::AddToQueue), self.labels.queue, window, cx))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| slide(&mut this.labels.queue, *is_over, cx)))
            .map(|button| {
                if is_queued {
                    button.on_click(|_, _, cx| cx.stop_propagation())
                } else {
                    button.on_click(self.does(card, CardDeed::Queue, cx))
                }
            });
        div().absolute().top_1().right_1().flex().flex_col().items_end().gap_1().child(save).child(queue)
    }

    fn does(
        &self,
        card: &Rc<CardState>,
        deed: CardDeed,
        cx: &Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let card = card.clone();
        cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Act(Action::Card(card.clone(), deed.clone())));
            cx.notify();
        })
    }
}

// A dark square on the picture. What else is put in goes to the left of the icon.
pub(super) fn picture_button(id: &'static str, icon: Icon) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(SIZE))
        .flex()
        .flex_row_reverse()
        .items_center()
        .rounded(px(4.0))
        .overflow_hidden()
        .cursor_pointer()
        .bg(black(0.7))
        .hover(|style| style.bg(black(0.9)))
        .child(
            div().size(px(SIZE)).flex_none().flex().items_center().justify_center().child(icon.view(20.0, white(1.0))),
        )
}

fn slide(label: &mut Transition, is_out: bool, cx: &mut Context<CardHover>) {
    label.go(if is_out { 1.0 } else { 0.0 }, GLIDE_TIME, SLIDE);
    cx.notify();
}

fn sliding(label: SharedString, out: Transition, window: &Window, cx: &Context<CardHover>) -> Option<Div> {
    let is_running = out.is_running() && !cx.reduce_motion();
    if is_running {
        window.request_animation_frame();
    }
    let share = if is_running { out.value() } else { out.target() };
    if share <= 0.0 {
        return None;
    }
    let mut style = window.text_style();
    style.font_family = cx.global::<Theme>().font.clone();
    style.font_weight = FontWeight::MEDIUM;
    let run = TextRun { len: label.len(), ..style.to_run(label.len()) };
    let line = window.text_system().shape_line(label.clone(), px(TEXT), &[run], None);
    let width = line.width().ceil() + px(PADDING);
    Some(
        div().w(width * share).h_full().flex().items_center().justify_end().overflow_hidden().child(
            div()
                .w(width)
                .flex_none()
                .pl(px(PADDING))
                .whitespace_nowrap()
                .text_size(px(TEXT))
                .font_weight(FontWeight::MEDIUM)
                .text_color(white(1.0))
                .child(label),
        ),
    )
}
