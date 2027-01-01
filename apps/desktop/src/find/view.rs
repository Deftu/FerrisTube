use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Direction, Div, Empty, FocusHandle, Focusable, KeyDownEvent, MouseButton, Pixels, SharedString,
    Stateful, Window, div, point, px, size,
};

use super::FindBar;
use crate::dialog::cycle_focus;
use crate::form::focusable;
use crate::icons::Icon;
use crate::key_hint::KeyHint;
use crate::popover::{Origin, card, popover};
use crate::shortcuts::Shortcut;
use crate::theme::Theme;

const WIDTH: f32 = 380.0;
const HEIGHT: f32 = 48.0;
const MARGIN: f32 = 16.0;
const TOP: f32 = 12.0;
const BUTTON: f32 = 32.0;

impl FindBar {
    // Where it is unless it has to make way.
    pub(super) fn home(&self) -> Bounds<Pixels> {
        let (page, margin) = (self.room.page, px(MARGIN));
        let width = px(WIDTH).min(page.size.width - margin * 2.0);
        let left = if self.is_rtl { page.left() + margin } else { page.right() - margin - width };
        let home = Bounds::new(point(left, page.top() + px(TOP)), size(width, px(HEIGHT)));
        let below = |player: Bounds<Pixels>| Bounds::new(point(left, player.bottom() + px(TOP)), home.size);
        // It goes along with the player until it has reached the top.
        let player = self.room.player.filter(|player| !player.intersect(&home).is_empty());
        player.map(below).filter(|below| below.bottom() <= page.bottom()).unwrap_or(home)
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let input = self.input.focus_handle(cx);
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "enter" if input.is_focused(window) => self.step(!modifiers.shift, window, cx),
            "tab" => {
                let [previous, next, close] = &self.stops;
                cycle_focus(&[&input, previous, next, close], modifiers.shift, window, cx);
            }
            _ => match Shortcut::of(&event.keystroke).filter(|_| event.keystroke.key_char.is_none()) {
                Some(Shortcut::FindNext) => self.step(true, window, cx),
                Some(Shortcut::FindPrevious) => self.step(false, window, cx),
                _ => return,
            },
        }
        cx.stop_propagation();
    }

    fn button(
        id: &'static str,
        icon: Icon,
        hint: (SharedString, Shortcut),
        focus: &FocusHandle,
        theme: &Theme,
    ) -> Stateful<Div> {
        let hover = theme.chip_hover;
        focusable(id, theme)
            .track_focus(focus)
            .size(px(BUTTON))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .aria_label(hint.0.clone())
            .tooltip(KeyHint::from(hint).tooltip())
            .child(icon.view(20.0, theme.text))
            // The next letters are still for the field.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
    }
}

impl Render for FindBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        self.is_rtl = cx.direction().is_rtl();
        if self.aside.is_running() {
            window.request_animation_frame();
        }
        let theme = cx.global::<Theme>();
        let home = self.home();
        let way = (home.size.width + px(MARGIN)) * self.aside.value();
        // It has no room to make way in a narrow window.
        let left = if self.is_rtl { home.left() + way } else { (home.left() - way).max(self.room.page.left()) };
        let [previous, next, close] = &self.stops;
        let input = self.input.focus_handle(cx);
        let content = div()
            .id("find-bar")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .occlude()
            .direction(cx.direction())
            .w(home.size.width)
            .h(home.size.height)
            .pl_4()
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&input, cx);
                window.prevent_default();
            })
            .child(div().flex_1().min_w_0().h(px(BUTTON)).child(self.input.clone()))
            .child(
                div()
                    .id("find-count")
                    .flex_none()
                    .px_2()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(self.label.clone()),
            )
            .child(div().flex_none().w(px(1.0)).h(px(24.0)).bg(theme.outline))
            .child(
                Self::button(
                    "find-previous",
                    Icon::ExpandLess,
                    ("Previous".into(), Shortcut::FindPrevious),
                    previous,
                    theme,
                )
                .on_click(cx.listener(|this, _, window, cx| this.step(false, window, cx))),
            )
            .child(
                Self::button("find-next", Icon::ExpandMore, ("Next".into(), Shortcut::FindNext), next, theme)
                    .on_click(cx.listener(|this, _, window, cx| this.step(true, window, cx))),
            )
            .child(
                Self::button("find-close", Icon::Close, (word(Word::Close, cx), Shortcut::Close), close, theme)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        let bar = div().absolute().left(left).top(home.top()).w(home.size.width).h(home.size.height).child(popover(
            look,
            Origin::TOP_RIGHT,
            card(theme).border_1().border_color(theme.outline),
            content,
        ));
        div().absolute().inset_0().direction(Direction::LeftToRight).child(bar).into_any_element()
    }
}
