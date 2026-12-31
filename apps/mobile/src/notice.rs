use std::time::Duration;

use ferristube_ui::motion::Presence;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context, FontWeight, Global, Pixels, Role, SharedString, Task, WeakEntity, Window, div, px};

use crate::letters::Grows;
use crate::press::Touchable;
use crate::sheet::Act;
use crate::tabs::bar_height;
use crate::wide::{margin, rail};

const NOTICE: f32 = 480.0;
const STAYS: Duration = Duration::from_secs(4);
// With a button, a finger has to get there in time.
pub const OFFER_STAYS: Duration = Duration::from_secs(5);
const BUTTON: f32 = 44.0;

// A line that shows for a moment above the tabs.
pub struct Notice {
    text: SharedString,
    // What its button is called, and what that does.
    action: Option<(SharedString, Act)>,
    presence: Presence,
    end: Option<Task<()>>,
    // How much lies between it and the tabs.
    above: Pixels,
}

struct Shown(WeakEntity<Notice>);

impl Global for Shown {}

impl Notice {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(Shown(cx.weak_entity()));
        Self { text: SharedString::default(), action: None, presence: Presence::hidden(), end: None, above: px(0.0) }
    }

    // From wherever in the app something has to be said.
    pub fn tell(text: impl Into<SharedString>, cx: &mut App) {
        Self::show(text.into(), None, cx);
    }

    // With a button to take it back, or the like.
    pub fn offer(text: impl Into<SharedString>, button: impl Into<SharedString>, act: Act, cx: &mut App) {
        Self::show(text.into(), Some((button.into(), act)), cx);
    }

    fn show(text: SharedString, action: Option<(SharedString, Act)>, cx: &mut App) {
        let Some(Shown(notice)) = cx.try_global() else { return };
        let _ = notice.clone().update(cx, |notice, cx| {
            notice.say(text, cx);
            notice.action = action;
            if notice.action.is_some() {
                notice.end_after(OFFER_STAYS, cx);
            }
        });
    }

    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.action = None;
        self.presence.set(true);
        self.end_after(STAYS, cx);
        cx.notify();
    }

    pub fn stay_above(&mut self, height: Pixels, cx: &mut Context<Self>) {
        if self.above != height {
            self.above = height;
            cx.notify();
        }
    }

    fn end_after(&mut self, time: Duration, cx: &mut Context<Self>) {
        self.end = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| {
                this.presence.set(false);
                cx.notify();
            });
        }));
    }

    fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, act)) = self.action.take() else { return };
        self.presence.set(false);
        cx.notify();
        // It can have something to say itself.
        window.defer(cx, move |window, cx| act(window, cx));
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = self.presence.look(cx).map(|look| {
            look.follow(window);
            let theme = cx.global::<Theme>();
            let button = self.action.as_ref().map(|(label, _)| {
                div()
                    .id("notice-button")
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .occlude()
                    .flex_none()
                    .tall(BUTTON)
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .font_weight(FontWeight::MEDIUM)
                    .lights_up_in(theme.inverse_text)
                    .on_click(cx.listener(|this, _, window, cx| this.press(window, cx)))
                    .child(label.clone())
            });
            let has_button = button.is_some();
            div()
                .absolute()
                .left(rail(window) + margin(NOTICE, window) + px(12.0))
                .right(margin(NOTICE, window) + px(12.0))
                .bottom(bar_height(window) + px(12.0) + self.above)
                .pl_4()
                .flex()
                .items_center()
                .gap_2()
                .when(has_button, |line| line.pr_1().min_h(px(BUTTON)))
                .when(!has_button, |line| line.pr_4())
                .rounded(px(8.0))
                .bg(theme.inverse)
                .text_color(theme.inverse_text)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .opacity(look.value)
                .child(div().flex_1().min_w_0().py_3().child(self.text.clone()))
                .children(button)
        });
        div().absolute().inset_0().children(line)
    }
}
