use std::time::Duration;

use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FontWeight, Pixels, SharedString, Window, div, px, relative};

use crate::top_bar::icon_button;
use crate::touch::{Finger, Pull};

// All guessed, and the same as for the panels of a video.
const OPEN: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(200);
const HEADER: f32 = 56.0;
const RADIUS: f32 = 12.0;
// Pulled down this far, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 80.0;
const THROW: f32 = 600.0;

// Comes up from below and covers a page. The page keeps it, and draws what is in it.
pub struct SlideUp {
    presence: Presence,
    finger: Finger,
    pulled: Pixels,
}

impl SlideUp {
    pub fn new() -> Self {
        Self { presence: Presence::hidden().lasting(OPEN, CLOSE), finger: Finger::default(), pulled: px(0.0) }
    }

    pub fn open(&mut self) {
        self.pulled = px(0.0);
        self.presence.set(true);
    }

    pub fn close(&mut self) {
        self.presence.set(false);
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // Also while it goes away.
    pub fn is_there(&self) -> bool {
        self.presence.is_there()
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32) {
        self.pulled = px(LET_GO * share);
    }

    fn on_pull(&mut self, pull: Pull) {
        match pull {
            Pull::Down | Pull::Start(_) | Pull::Tap(_) | Pull::Lost => {}
            Pull::Move(way) => self.pulled = way.y.max(px(0.0)),
            Pull::End { way, speed } if way.y > px(LET_GO) || speed.y > THROW => self.close(),
            Pull::End { .. } => self.pulled = px(0.0),
        }
    }

    // How much of its height shows, from 0 to 1.
    pub fn shown(&self, height: Pixels, cx: &App) -> f32 {
        let shown = self.presence.look(cx).map_or(0.0, |look| look.value);
        (shown - self.pulled / height.max(px(1.0))).max(0.0)
    }

    // `of` finds it in the page.
    pub fn view<T: 'static>(
        &self,
        title: SharedString,
        body: AnyElement,
        of: fn(&mut T) -> &mut Self,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        self.view_with(title, None, body, of, window, cx)
    }

    // `on_back` is for a second page in it.
    pub fn view_with<T: 'static>(
        &self,
        title: SharedString,
        on_back: Option<fn(&mut T, &mut Context<T>)>,
        body: AnyElement,
        of: fn(&mut T) -> &mut Self,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        let look = self.presence.look(cx)?;
        look.follow(window);
        let theme = cx.global::<Theme>();
        let page = cx.weak_entity();
        let header = div()
            .relative()
            .flex_none()
            .h(px(HEADER))
            .pl_4()
            .flex()
            .items_center()
            .child(self.finger.area(move |pull, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    of(page).on_pull(pull);
                    cx.notify();
                });
            }))
            .children(on_back.map(|on_back| {
                let button = icon_button("panel-back", Icon::Back, "Back", 24.0, theme).occlude().ml(px(-12.0));
                button.on_click(cx.listener(move |page, _, _, cx| on_back(page, cx)))
            }))
            .child(div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::BOLD).child(title))
            .child(icon_button("panel-close", Icon::Close, "Close", 24.0, theme).occlude().on_click(cx.listener(
                move |page, _, _, cx| {
                    of(page).close();
                    cx.notify();
                },
            )));
        let panel = div()
            .absolute()
            .top(self.pulled)
            .left_0()
            .size_full()
            .occlude()
            .rounded_t(px(RADIUS))
            .bg(theme.background)
            .border_t_1()
            .border_color(theme.outline)
            .flex()
            .flex_col()
            .child(header)
            .child(div().flex_1().min_h_0().child(body));
        let hidden = 1.0 - look.value;
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(div().absolute().left_0().size_full().top(relative(hidden)).child(panel))
                .into_any_element(),
        )
    }
}
