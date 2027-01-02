use std::rc::Rc;

use ferristube_backend::{Backend, Subscribed, SubscriptionChange, Turns, Word, theirs, word};
use ferristube_innertube::{ChannelBell, EditFailure};
use ferristube_phone_sys::{Haptic, haptic};
use ferristube_text as text;
use ferristube_ui::bell_icon;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{App, Context, Div, EventEmitter, FontWeight, Hsla, Role, SharedString, Stateful, Window, div, px};

use crate::account::Deed;
use crate::destination::PageEvent;
use crate::letters::Grows;
use crate::press::Touchable;
use crate::sheet::{Entry, Menu};
use crate::tone::{Tone, is_light};

// Guessed.
const HEIGHT: f32 = 36.0;
const LOW: f32 = 32.0;
const LOW_SIDE: f32 = 13.0;
const LOW_BELL: f32 = 8.0;
const ICON: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Small,
    // Beside a video's channel, where a bell stands for the word.
    Compact,
    // Across the page, as below a channel's name.
    Wide,
    // White, whatever the theme is.
    OnVideo,
}

// Subscribes to a channel. Once that's done, it opens the sheet with the bell.
pub struct SubscribeButton {
    backend: Backend,
    channel: SharedString,
    name: SharedString,
    shown: Subscribed,
    bell: ChannelBell,
    // What YouTube has said last, for when it refuses what is shown.
    known: Subscribed,
    pending: usize,
    turns: Turns,
    shape: Shape,
    // Of the channel's banner.
    tone: Option<Tone>,
}

impl EventEmitter<PageEvent> for SubscribeButton {}

impl SubscribeButton {
    pub fn new(
        channel: SharedString,
        name: SharedString,
        is_subscribed: bool,
        bell: ChannelBell,
        shape: Shape,
        cx: &Context<Self>,
    ) -> Self {
        let known = Subscribed { is_subscribed, level: bell.level() };
        Self {
            backend: cx.global::<Backend>().clone(),
            channel,
            name,
            shown: known,
            bell,
            known,
            pending: 0,
            turns: Turns::default(),
            shape,
            tone: None,
        }
    }

    pub fn tint(&mut self, tone: Option<Tone>, cx: &mut Context<Self>) {
        self.tone = tone;
        cx.notify();
    }

    fn show(&mut self, wanted: Subscribed, cx: &mut Context<Self>) {
        self.shown = wanted;
        if let Some(level) = wanted.level {
            self.bell.set(level);
        }
        cx.notify();
    }

    fn send(&mut self, change: SubscriptionChange, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return cx.emit(PageEvent::Needs(Deed::Subscribe));
        };
        let mut wanted = self.shown;
        change.apply(&mut wanted);
        self.show(wanted, cx);
        self.pending += 1;
        let (backend, channel) = (self.backend.clone(), self.channel.clone());
        let mut turn = self.turns.take();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let (youtube, sending) = (backend.youtube.clone(), change.clone());
            let sent = backend.run(async move { Ok(sending.send(&youtube, &who, &channel).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                this.pending -= 1;
                match result {
                    Ok(()) => change.apply(&mut this.known),
                    Err(failure) => {
                        log::warn!("a subscription wasn't changed: {failure}");
                        // A later change shows its own outcome.
                        if this.pending == 0 {
                            this.show(this.known, cx);
                        }
                        let text = match failure {
                            EditFailure::Refused(_) => text::phone::NOT_SAVED,
                            EditFailure::Unclear(_) => text::phone::NO_ANSWER,
                        };
                        cx.emit(PageEvent::Say(text.get().into()));
                    }
                }
            });
        })
        .detach();
    }

    fn press(&mut self, cx: &mut Context<Self>) {
        if !self.shown.is_subscribed {
            if self.backend.youtube.account().is_signed_in() {
                haptic(Haptic::Confirm);
            }
            return self.send(SubscriptionChange::Subscribe, cx);
        }
        let act = |change: SubscriptionChange| {
            let this = cx.weak_entity();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.send(change.clone(), cx));
            })
        };
        let mut entries: Vec<_> = self
            .bell
            .choices
            .iter()
            .map(|choice| {
                let act = act(SubscriptionChange::Bell(choice.clone()));
                let entry = Entry::new(bell_icon(Some(choice.level)), choice.label.clone(), act);
                if choice.is_on { entry.set_to(text::common::ON.get()) } else { entry }
            })
            .collect();
        let sent = self.bell.unsubscribe.clone();
        let label = theirs(sent.as_ref().map(|sent| sent.label.as_str()), word(Word::Unsubscribe, cx));
        entries.push(Entry::new(Icon::Unsubscribe, label, act(SubscriptionChange::Unsubscribe(sent))));
        cx.emit(PageEvent::Menu(Menu { title: Some(self.name.clone()), entries, ..Menu::default() }));
    }
}

impl Render for SubscribeButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let is_on = self.shown.is_subscribed;
        let (background, text) = tinted(is_on, self.shape, self.tone, theme);
        let is_compact = self.shape == Shape::Compact;
        let has_bell = is_on && (is_compact || !self.bell.choices.is_empty());
        subscribe_shape(is_on, self.shape, theme, cx)
            .bg(background)
            .text_color(text)
            .on_click(cx.listener(|this, _, _, cx| {
                // It can be on something that leads to the channel.
                cx.stop_propagation();
                this.press(cx);
            }))
            .children(has_bell.then(|| bell_icon(self.bell.level()).view(ICON, text)))
            .children((!is_compact || !is_on).then(|| subscribe_word(is_on, cx)))
            .children(has_bell.then(|| Icon::ExpandMore.view(ICON, text)))
    }
}

fn colors(is_on: bool, shape: Shape, theme: &Theme) -> (Hsla, Hsla) {
    match (shape == Shape::OnVideo, is_on) {
        (true, true) => (white(0.2), white(1.0)),
        (true, false) => (white(1.0), black(0.9)),
        (false, true) => (theme.chip.into(), theme.text.into()),
        (false, false) => (theme.inverse.into(), theme.inverse_text.into()),
    }
}

// By eye from YouTube's own drawing of a dark page, where a light tint asks for a press and a dark one is quiet. Guessed
// for a light page.
fn tinted(is_on: bool, shape: Shape, tone: Option<Tone>, theme: &Theme) -> (Hsla, Hsla) {
    let (background, text) = colors(is_on, shape, theme);
    let Some(tone) = tone else { return (background, text) };
    let background = match (is_light(theme), is_on) {
        (false, false) => tone.at(0.76, 0.4),
        (false, true) => tone.at(0.2, 0.16),
        (true, false) => tone.at(0.15, 0.5),
        (true, true) => tone.at(0.9, 0.4),
    };
    (background, text)
}

pub fn subscribe_word(is_on: bool, cx: &App) -> SharedString {
    word(if is_on { Word::Subscribed } else { Word::Subscribe }, cx)
}

pub fn subscribe_shape(is_on: bool, shape: Shape, theme: &Theme, cx: &App) -> Stateful<Div> {
    let (background, text) = colors(is_on, shape, theme);
    let is_low = matches!(shape, Shape::OnVideo | Shape::Compact);
    let side = match shape {
        Shape::Compact if is_on => LOW_BELL,
        Shape::Compact | Shape::OnVideo => LOW_SIDE,
        Shape::Small | Shape::Wide => 16.0,
    };
    div()
        .id("subscribe")
        .role(Role::Button)
        .aria_label(subscribe_word(is_on, cx))
        .flex_none()
        .tall(if is_low { LOW } else { HEIGHT })
        .px(px(side))
        .when(shape == Shape::Wide, Styled::w_full)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(if shape == Shape::Compact { 0.0 } else { 8.0 }))
        .rounded_full()
        .bg(background)
        .text_color(text)
        .text_size(px(if is_low { 12.0 } else { 14.0 }))
        .font_weight(FontWeight::MEDIUM)
        .lights_up_in(text)
}
