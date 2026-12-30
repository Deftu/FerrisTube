use std::rc::Rc;

use ferristube_backend::{Backend, Subscribed, SubscriptionChange, Turns};
use ferristube_innertube::{ChannelBell, EditFailure};
use ferristube_ui::bell_icon;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{App, Context, EventEmitter, FontWeight, Hsla, Role, SharedString, Window, div, px};

use crate::account::Deed;
use crate::destination::PageEvent;
use crate::sheet::{Entry, Menu};

// Guessed.
const HEIGHT: f32 = 36.0;
const LOW: f32 = 32.0;
const ICON: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Small,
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
        }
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
                        log::warn!("{failure}");
                        // A later change shows its own outcome.
                        if this.pending == 0 {
                            this.show(this.known, cx);
                        }
                        let text = match failure {
                            EditFailure::Refused(_) => "Couldn't save. Try again.",
                            EditFailure::Unclear(_) => "No answer from YouTube",
                        };
                        cx.emit(PageEvent::Say(text.into()));
                    }
                }
            });
        })
        .detach();
    }

    fn press(&mut self, cx: &mut Context<Self>) {
        if !self.shown.is_subscribed {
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
                if choice.is_on { entry.set_to("On") } else { entry }
            })
            .collect();
        let sent = self.bell.unsubscribe.clone();
        let label = sent.as_ref().map_or("Unsubscribe", |sent| &sent.label).to_owned();
        entries.push(Entry::new(Icon::Unsubscribe, label, act(SubscriptionChange::Unsubscribe(sent))));
        cx.emit(PageEvent::Menu(Menu { title: Some(self.name.clone()), entries, ..Menu::default() }));
    }
}

impl Render for SubscribeButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let is_on = self.shown.is_subscribed;
        let is_on_video = self.shape == Shape::OnVideo;
        let (background, text): (Hsla, Hsla) = match (is_on_video, is_on) {
            (true, true) => (white(0.2), white(1.0)),
            (true, false) => (white(1.0), black(0.9)),
            (false, true) => (theme.chip.into(), theme.text.into()),
            (false, false) => (theme.inverse.into(), theme.inverse_text.into()),
        };
        let label = if is_on { "Subscribed" } else { "Subscribe" };
        let has_bell = is_on && !self.bell.choices.is_empty();
        div()
            .id("subscribe")
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .h(px(if is_on_video { LOW } else { HEIGHT }))
            .px(px(if is_on_video { 12.0 } else { 16.0 }))
            .when(self.shape == Shape::Wide, Styled::w_full)
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded_full()
            .bg(background)
            .text_color(text)
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .active(|button| button.opacity(0.8))
            .on_click(cx.listener(|this, _, _, cx| {
                // It can be on something that leads to the channel.
                cx.stop_propagation();
                this.press(cx);
            }))
            .children(has_bell.then(|| bell_icon(self.bell.level()).view(ICON, text)))
            .child(label)
            .children(has_bell.then(|| Icon::ExpandMore.view(ICON, text)))
    }
}
