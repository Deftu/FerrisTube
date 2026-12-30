use std::cell::Cell;
use std::rc::Rc;

use ferristube_innertube::{BellChoice, BellLevel, ChannelBell, EditFailure, Question, SubscribeAction, Unsubscribe};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Point, SharedString, Stateful,
    Subscription, Window, canvas, div, point, px,
};

use crate::backend::Backend;
use crate::buttons::{BUTTON_ICON, pill, strong};
use crate::card_state::Turns;
use crate::confirm::Confirm;
use crate::icons::Icon;
use crate::library::{Subscribed, Subscriptions};
use crate::navigation::PageEvent;
use crate::page_menu::{MenuEntry, PageMenu};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const BELL_PADDING: f32 = 10.0;

// Subscribes to a channel. Once that's done, it opens the menu with the bell.
pub struct SubscribeButton {
    backend: Backend,
    channel: SharedString,
    name: SharedString,
    is_subscribed: bool,
    bell: ChannelBell,
    // What YouTube has said last, for when it refuses what is shown.
    known: Known,
    // Changes on their way.
    pending: usize,
    // Goes up with every channel that is shown.
    round: usize,
    turns: Turns,
    menu: Entity<PageMenu>,
    confirm: Entity<Confirm>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    tint: Option<Theme>,
    // Shows only the bell while the channel is subscribed to.
    is_small: bool,
    focus: FocusHandle,
    _news: Subscription,
}

pub enum SubscribeEvent {
    Changed { channel: SharedString, is_subscribed: bool },
    Page(PageEvent),
}

#[derive(Clone, Copy)]
struct Known {
    is_subscribed: bool,
    level: Option<BellLevel>,
}

enum Change {
    Subscribe,
    Unsubscribe(Option<Unsubscribe>),
    Bell(BellChoice),
}

impl Change {
    // What it leads to.
    fn apply(&self, known: &mut Known) {
        match self {
            // What every new subscription starts with.
            Self::Subscribe => *known = Known { is_subscribed: true, level: Some(BellLevel::Personalized) },
            Self::Unsubscribe(_) => known.is_subscribed = false,
            Self::Bell(choice) => known.level = Some(choice.level),
        }
    }

    fn notice(&self, failure: &EditFailure) -> &'static str {
        match (self, failure) {
            (Self::Bell(_), EditFailure::Refused(_)) => {
                "Your notifications for this channel weren't changed. Try again."
            }
            (Self::Bell(_), EditFailure::Unclear(_)) => {
                "YouTube didn't answer, so it's unclear whether your notifications for this channel were changed."
            }
            (_, EditFailure::Refused(_)) => "Your subscription wasn't changed. Try again.",
            (_, EditFailure::Unclear(_)) => {
                "YouTube didn't answer, so it's unclear whether your subscription was changed."
            }
        }
    }
}

impl EventEmitter<SubscribeEvent> for SubscribeButton {}

impl Focusable for SubscribeButton {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SubscribeButton {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            channel: SharedString::default(),
            name: SharedString::default(),
            is_subscribed: false,
            bell: ChannelBell::default(),
            known: Known { is_subscribed: false, level: None },
            pending: 0,
            round: 0,
            turns: Turns::default(),
            menu: cx.new(PageMenu::new),
            confirm: cx.new(Confirm::new),
            bounds: Rc::default(),
            tint: None,
            is_small: false,
            focus: cx.focus_handle(),
            _news: Subscriptions::follow(cx, Self::on_subscribed),
        }
    }

    // Also after a change from another place.
    fn on_subscribed(&mut self, news: &Subscribed, cx: &mut Context<Self>) {
        let Some(is_subscribed) = news.is_subscribed.filter(|_| news.channel == self.channel) else { return };
        if self.known.is_subscribed != is_subscribed {
            let change = if is_subscribed { Change::Subscribe } else { Change::Unsubscribe(None) };
            change.apply(&mut self.known);
        }
        if self.pending == 0 && self.is_subscribed != is_subscribed {
            self.show(self.known, cx);
        }
    }

    // For a place with colours of its own.
    pub fn tint(&mut self, theme: Theme) {
        self.tint = Some(theme);
    }

    // For a list in which every channel is subscribed to.
    pub fn shrink(&mut self) {
        self.is_small = true;
    }

    pub fn set(
        &mut self,
        channel: SharedString,
        name: SharedString,
        is_subscribed: bool,
        bell: ChannelBell,
        cx: &mut Context<Self>,
    ) {
        self.known = Known { is_subscribed, level: bell.level() };
        self.channel = channel;
        self.name = name;
        self.is_subscribed = is_subscribed;
        self.bell = bell;
        self.pending = 0;
        self.round += 1;
        self.turns = Turns::default();
        self.menu.update(cx, PageMenu::drop_entries);
        self.confirm.update(cx, Confirm::drop_question);
        cx.notify();
    }

    pub fn channel(&self) -> &SharedString {
        &self.channel
    }

    pub fn change(&mut self, is_subscribed: bool, cx: &mut Context<Self>) {
        let unsubscribe = || Change::Unsubscribe(self.bell.unsubscribe.clone());
        let change = if is_subscribed { Change::Subscribe } else { unsubscribe() };
        self.send(change, cx);
    }

    fn show(&mut self, known: Known, cx: &mut Context<Self>) {
        let has_changed = self.is_subscribed != known.is_subscribed;
        self.is_subscribed = known.is_subscribed;
        if let Some(level) = known.level {
            self.bell.set(level);
        }
        if has_changed {
            let channel = self.channel.clone();
            cx.emit(SubscribeEvent::Changed { channel, is_subscribed: known.is_subscribed });
        }
        cx.notify();
    }

    fn send(&mut self, change: Change, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            cx.emit(SubscribeEvent::Page(PageEvent::Notice("Sign in to subscribe to this channel.".into())));
            return;
        };
        let mut shown = Known { is_subscribed: self.is_subscribed, level: self.bell.level() };
        change.apply(&mut shown);
        self.show(shown, cx);
        self.pending += 1;
        let (round, channel, backend) = (self.round, self.channel.clone(), self.backend.clone());
        let mut turn = self.turns.take();
        let change = Rc::new(change);
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let changed = channel.clone();
            let sent = match &*change {
                Change::Subscribe => {
                    let send = async move {
                        Ok(youtube.change_subscription(&who, &channel, SubscribeAction::Subscribe).await)
                    };
                    backend.run(send).await
                }
                Change::Unsubscribe(sent) => {
                    let sent = sent.clone();
                    backend.run(async move { Ok(youtube.unsubscribe(&who, &channel, sent.as_ref()).await) }).await
                }
                Change::Bell(choice) => {
                    let choice = choice.clone();
                    backend.run(async move { Ok(youtube.set_bell(&who, &choice).await) }).await
                }
            };
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            // The button may be gone by now.
            cx.update(|cx| match &*change {
                Change::Subscribe => Subscriptions::report(changed, true, &result, cx),
                Change::Unsubscribe(_) => Subscriptions::report(changed, false, &result, cx),
                Change::Bell(_) => {}
            });
            let _ = this.update(cx, |this, cx| {
                let is_here = this.round == round;
                if is_here {
                    this.pending -= 1;
                }
                match result {
                    Ok(()) if is_here => change.apply(&mut this.known),
                    Ok(()) => {}
                    Err(failure) => {
                        log::warn!("{failure}");
                        // A later change shows its own outcome.
                        if is_here && this.pending == 0 {
                            this.show(this.known, cx);
                        }
                        cx.emit(SubscribeEvent::Page(PageEvent::Notice(change.notice(&failure).into())));
                    }
                }
            });
        })
        .detach();
    }

    fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_subscribed {
            return self.send(Change::Subscribe, cx);
        }
        let bounds = self.bounds.get();
        let corner = if cx.direction().is_rtl() { bounds.bottom_right() } else { bounds.bottom_left() };
        self.open_menu(corner + point(px(0.0), px(4.0)), window, cx);
    }

    pub fn open_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut entries: Vec<_> = self
            .bell
            .choices
            .iter()
            .map(|choice| {
                let (this, chosen) = (cx.weak_entity(), choice.clone());
                MenuEntry::new(bell_icon(Some(choice.level)), choice.label.clone(), move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.bell.level() != Some(chosen.level) {
                            this.send(Change::Bell(chosen.clone()), cx);
                        }
                    });
                })
                .marked(choice.is_on)
            })
            .collect();
        let this = cx.weak_entity();
        let label = self.bell.unsubscribe.as_ref().map_or("Unsubscribe", |sent| &sent.label);
        entries.push(MenuEntry::new(Icon::Unsubscribe, label.to_owned(), move |window, cx| {
            let _ = this.update(cx, |this, cx| this.ask(window, cx));
        }));
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sent = self.bell.unsubscribe.as_ref().and_then(|sent| sent.question.clone());
        let question = sent.unwrap_or_else(|| Question {
            title: format!("Unsubscribe from {}?", self.name),
            lines: Vec::new(),
            answer: "Unsubscribe".into(),
        });
        let this = cx.weak_entity();
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.change(false, cx));
        };
        self.confirm.update(cx, |confirm, cx| confirm.ask(question, act, window, cx));
    }
}

// What stands for a subscription in a list of many.
pub fn bell_button(bell: &ChannelBell, theme: &Theme) -> Stateful<Div> {
    let chosen = bell.choices.iter().find(|choice| choice.is_on);
    let label = chosen.map_or_else(|| "Notifications".into(), |choice| format!("Notifications: {}", choice.label));
    let label = SharedString::from(label);
    pill("subscribe", theme)
        .px(px(BELL_PADDING))
        .aria_label(label.clone())
        .tooltip(tooltip(label))
        .child(bell_icon(bell.level()).view(BUTTON_ICON, theme.text))
        .child(Icon::ExpandMore.view(BUTTON_ICON, theme.text))
}

fn bell_icon(level: Option<BellLevel>) -> Icon {
    match level {
        Some(BellLevel::All) => Icon::NotificationsActive,
        Some(BellLevel::None) => Icon::NotificationsOff,
        Some(BellLevel::Personalized) | None => Icon::Notifications,
    }
}

impl Render for SubscribeButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.tint.as_ref().unwrap_or(cx.global::<Theme>());
        let bounds = self.bounds.clone();
        let button = if self.is_subscribed && self.is_small {
            bell_button(&self.bell, theme)
        } else if self.is_subscribed {
            let has_bell = !self.bell.choices.is_empty();
            pill("subscribe", theme)
                .when(has_bell, |button| button.pl(px(BELL_PADDING)))
                .pr(px(BELL_PADDING))
                .children(has_bell.then(|| bell_icon(self.bell.level()).view(BUTTON_ICON, theme.text)))
                .child("Subscribed")
                .child(Icon::ExpandMore.view(BUTTON_ICON, theme.text))
        } else {
            strong("subscribe", theme).child("Subscribe")
        };
        let button = button
            .relative()
            .track_focus(&self.focus)
            .child(canvas(move |area, _, _| bounds.set(area), |_, (), _, _| {}).absolute().inset_0())
            .on_click(cx.listener(|this, _, window, cx| this.press(window, cx)));
        div().flex_none().child(button).child(self.menu.clone()).child(self.confirm.clone())
    }
}
