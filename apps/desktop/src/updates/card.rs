use std::time::Duration;

use ferristube_gpui_sys::is_window_hidden;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Empty, Entity, FontWeight, KeyDownEvent, MouseButton, Role, SharedString, Stateful,
    Subscription, Task, WeakEntity, Window, div, px, relative,
};

use super::moment::{is_busy, is_in_front, is_watching};
use super::words::{CardWords, Deed, card_words};
use super::{Face, Step, Updates};
use crate::buttons::{pill, plain, strong};
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::popover::card;
use crate::root::Root;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub const WIDTH: f32 = 360.0;
const RISE: f32 = 8.0;
// Between two looks at whether it's a good moment, and so how long everything has to be calm before.
const CALM: Duration = Duration::from_secs(1);

// Tells about a new version in the corner of the window, and waits for a moment when it interrupts nothing.
pub struct UpdateCard {
    updates: Entity<Updates>,
    root: WeakEntity<Root>,
    presence: Presence,
    // The last ones, also while it fades out.
    words: Option<CardWords>,
    // The person has seen enough of this.
    closed: Option<Face>,
    wait: Option<Task<()>>,
    restart: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl UpdateCard {
    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let updates = Updates::of(cx);
        updates.update(cx, |updates, cx| {
            updates.look_back(cx);
            updates.open_once_drawn(window, cx);
        });
        let subscriptions = [
            cx.observe_in(&updates, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_window_activation(window, Self::follow),
        ];
        let mut this = Self {
            updates,
            root,
            presence: Presence::hidden(),
            words: None,
            closed: None,
            wait: None,
            restart: None,
            _subscriptions: subscriptions,
        };
        this.follow(window, cx);
        this
    }

    pub fn is_shown(&self) -> bool {
        self.presence.is_shown()
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates = self.updates.read(cx);
        let (step, face) = (updates.step, updates.face());
        match step {
            Step::Due { has_waited } if self.restart.is_none() => {
                self.restart_if_calm(has_waited, window, cx);
            }
            Step::Due { .. } => {}
            _ => self.restart = None,
        }
        if self.closed != face {
            self.closed = None;
        }
        match face.filter(|_| self.closed.is_none()) {
            Some(face) if self.is_shown() => self.show(face, cx),
            Some(_) => self.wait(window, cx),
            None => self.hide(cx),
        }
    }

    fn show(&mut self, face: Face, cx: &mut Context<Self>) {
        self.words = Some(card_words(face, self.updates.read(cx)));
        if !self.is_shown() {
            self.presence.set(true);
        }
        if face == Face::News {
            self.updates.read(cx).card_shown();
        }
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.wait = None;
        if self.is_shown() {
            self.presence.set(false);
            cx.notify();
        }
    }

    // At once, for a video. It comes back after it.
    pub fn make_way(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence = Presence::hidden();
        self.wait(window, cx);
    }

    // Nobody tells when the last menu is gone or the last letter is typed, so this looks now and then. A window in the
    // background doesn't look at all.
    fn wait(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.wait.is_some() || !is_in_front(window) {
            return;
        }
        self.wait = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CALM).await;
                if !matches!(this.update_in(cx, |this, window, cx| this.look(window, cx)), Ok(true)) {
                    break;
                }
            }
        }));
    }

    // Whether to look again later.
    fn look(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(root) = self.root.upgrade() else { return false };
        let face = self.updates.read(cx).face().filter(|_| is_in_front(window));
        let Some(face) = face else {
            self.wait = None;
            return false;
        };
        if must_hide(root.read(cx), window, cx) || is_busy(root.read(cx), window, cx) {
            return true;
        }
        self.wait = None;
        self.show(face, cx);
        false
    }

    fn restart_if_calm(&mut self, has_waited: bool, window: &Window, cx: &mut Context<Self>) {
        self.restart = Some(cx.spawn_in(window, async move |this, cx| {
            let _ =
                this.update_in(cx, |this, window, cx| {
                    let Some(root) = this.root.upgrade() else { return };
                    let root = root.read(cx);
                    let is_hidden = is_window_hidden(window);
                    // They may have started something else while the downloads went on.
                    let is_calm = !has_waited || !(is_watching(root, window, cx) || is_busy(root, window, cx));
                    this.updates.update(cx, |updates, cx| {
                        if is_calm { updates.restart(is_hidden, cx) } else { updates.postpone(cx) }
                    });
                });
        }));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let face = self.updates.read(cx).face();
        match face {
            Some(Face::News) => self.updates.update(cx, |updates, cx| updates.act(Deed::Later, cx)),
            Some(Face::Crashed | Face::Reported | Face::NotReported) => {
                self.updates.update(cx, |updates, cx| updates.act(Deed::NoReport, cx));
            }
            Some(Face::Failed) => self.updates.update(cx, Updates::forget_failure),
            _ => {}
        }
        self.closed = face;
        self.hide(cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            self.close(cx);
            cx.stop_propagation();
        }
    }

    fn render_button(
        &self,
        index: usize,
        deed: Deed,
        label: SharedString,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        // The first one keeps its name, so that the keys stay on it when the card changes.
        let id = ("update-button", index);
        let button = match deed {
            Deed::Update | Deed::Restart => strong(id, theme),
            Deed::Later | Deed::NoReport => plain(id, theme),
            _ => pill(id, theme),
        };
        button
            .role(Role::Button)
            .aria_label(label.clone())
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.updates.update(cx, |updates, cx| updates.act(deed, cx))))
    }
}

// Whether the card has no place on screen, even if it's there already.
pub fn must_hide(root: &Root, window: &Window, cx: &App) -> bool {
    root.is_at_about(cx) || is_watching(root, window, cx)
}

impl Render for UpdateCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(look), Some(words)) = (self.presence.look(cx), &self.words) else {
            return Empty.into_any_element();
        };
        look.follow(window);
        let theme = cx.global::<Theme>();
        let hover = theme.chip;
        let close = words.can_close.then(|| {
            focusable("close-update", theme)
                .role(Role::Button)
                .aria_label("Close")
                .size(px(32.0))
                .mt(px(-6.0))
                .mr(px(-8.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hover(move |style| style.bg(hover))
                .tooltip(tooltip("Close"))
                .child(Icon::Close.view(20.0, theme.text))
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
        });
        let texts = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(words.title.clone()),
            )
            .children(words.line.clone().map(|line| div().pt_1().text_color(theme.text_secondary).child(line)));
        let progress = words.percent.map(|percent| {
            div()
                .id("update-progress")
                .role(Role::ProgressIndicator)
                .aria_label(words.title.clone())
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(100.0)
                .aria_numeric_value(f64::from(percent))
                .mt_3()
                .h(px(4.0))
                .rounded_full()
                .bg(theme.chip_hover)
                .child(div().h_full().w(relative(f32::from(percent) / 100.0)).rounded_full().bg(theme.link))
        });
        let buttons = words.buttons.iter().enumerate();
        let buttons = buttons.map(|(index, (deed, label))| self.render_button(index, *deed, label.clone(), theme, cx));
        card(theme)
            .id("update-card")
            .role(Role::Group)
            .aria_label(words.title.clone())
            .when(!look.is_leaving, InteractiveElement::occlude)
            .relative()
            .top(px(RISE * (1.0 - look.value)))
            .opacity(look.value)
            .w(px(WIDTH))
            .p_4()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text)
            .selectable(false)
            // The keys go on working for the page after a click.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(cx.listener(Self::on_key))
            .child(div().flex().items_start().gap_2().child(texts).children(close))
            .children(progress)
            .when(!words.buttons.is_empty(), |card| {
                card.child(div().pt_4().flex().flex_wrap().gap_2().children(buttons))
            })
            .into_any_element()
    }
}
