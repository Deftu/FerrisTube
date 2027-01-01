use std::rc::Rc;

use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    Context, Div, Empty, FocusHandle, KeyDownEvent, ObjectFit, SharedString, Stateful, Window, anchored, deferred, div,
    img, point, px,
};

use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::page_direction::arrow_key;
use crate::theme::{Theme, black, white};
use crate::tooltip::tooltip;

const MARGIN: f32 = 24.0;
const SIDE: f32 = 72.0;
const BUTTON: f32 = 40.0;
const LAYER: usize = 3;

// Shows the pictures of a post as large as the window lets it.
pub struct PictureViewer {
    presence: Presence,
    pictures: Rc<[SharedString]>,
    shown: usize,
    focus: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    wants_focus: bool,
}

impl PictureViewer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            pictures: Rc::default(),
            shown: 0,
            focus: cx.focus_handle(),
            back: None,
            wants_focus: false,
        }
    }

    pub fn open(&mut self, pictures: Rc<[SharedString]>, shown: usize, cx: &mut Context<Self>) {
        self.pictures = pictures;
        self.shown = shown;
        self.presence.set(true);
        self.wants_focus = true;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn show(&mut self, shown: usize, cx: &mut Context<Self>) {
        if shown < self.pictures.len() {
            self.shown = shown;
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.pictures.len().saturating_sub(1);
        match arrow_key(&event.keystroke.key, cx) {
            "escape" | "enter" | "space" => self.close(window, cx),
            "left" => self.show(self.shown.wrapping_sub(1), cx),
            "right" => self.show(self.shown + 1, cx),
            "home" => self.show(0, cx),
            "end" => self.show(last, cx),
            _ => {}
        }
        // Nothing behind it gets a key.
        cx.stop_propagation();
    }
}

fn button(id: &'static str, icon: Icon, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let label = label.into();
    focusable(id, theme)
        .absolute()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(white(0.1))
        .hover(|style| style.bg(white(0.2)))
        .aria_label(label.clone())
        .tooltip(tooltip(label))
        .child(icon.view(24.0, white(1.0)))
}

impl Render for PictureViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((look, picture)) = self.presence.look(cx).zip(self.pictures.get(self.shown).cloned()) else {
            return Empty.into_any_element();
        };
        look.follow(window);
        if self.wants_focus {
            self.wants_focus = false;
            self.back = window.focused(cx);
            cx.defer_in(window, |this, window, cx| window.focus(&this.focus, cx));
        }
        let theme = cx.global::<Theme>();
        let view = window.viewport_size();
        let count = self.pictures.len();
        let shown = self.shown;
        let side = px(if count > 1 { SIDE } else { MARGIN });
        let middle = (view.height - px(BUTTON)) / 2.0;
        let picture =
            img(picture).w(view.width - side * 2.0).h(view.height - px(2.0 * SIDE)).object_fit(ObjectFit::Contain);
        let shade = div()
            .w(view.width)
            .h(view.height)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(black(0.9))
            .opacity(look.value)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .when(!look.is_leaving, |shade| {
                shade.occlude().on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.close(window, cx);
                }))
            })
            .child(picture);
        let keep = |button: Stateful<Div>| {
            button.on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
        };
        let shade = shade
            .child(
                keep(button("close-picture", Icon::Close, word(Word::Close, cx), theme))
                    .top_4()
                    .right_4()
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .when(shown > 0, |shade| {
                shade.child(
                    keep(button("back-picture", Icon::Back, "Previous picture", theme))
                        .left_4()
                        .top(middle)
                        .on_click(cx.listener(move |this, _, _, cx| this.show(shown - 1, cx))),
                )
            })
            .when(shown + 1 < count, |shade| {
                shade.child(
                    keep(button("forward-picture", Icon::Forward, "Next picture", theme))
                        .right_4()
                        .top(middle)
                        .on_click(cx.listener(move |this, _, _, cx| this.show(shown + 1, cx))),
                )
            })
            .when(count > 1, |shade| {
                let place = format!("{} of {count}", shown + 1);
                shade.child(div().absolute().bottom_6().text_size(px(14.0)).text_color(white(1.0)).child(place))
            });
        deferred(anchored().position(point(px(0.0), px(0.0))).child(shade)).with_priority(LAYER).into_any_element()
    }
}
