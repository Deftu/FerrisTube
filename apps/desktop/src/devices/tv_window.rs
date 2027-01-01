use ferristube_backend::{Word, word};
use ferristube_cast::TvId;
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, SharedString, Subscription, Window, div,
    px,
};

use super::Devices;
use super::tvs::Linking;
use crate::cards::spinner;
use crate::confirm::Confirm;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::motion::Presence;
use crate::streamer::covers;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;

const WIDTH: f32 = 440.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Code,
    Name { tv: TvId, is_new: bool },
}

// Links a TV by the code that it shows, and names it.
pub struct TvWindow {
    devices: Entity<Devices>,
    // About the first unlisted video, apart from the rest.
    question: Entity<Confirm>,
    presence: Presence,
    page: Page,
    problem: Option<SharedString>,
    field: Entity<TextInput>,
    main: FocusHandle,
    close: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    subscriptions: [Subscription; 2],
}

impl TvWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let devices = Devices::of(cx);
        let field = cx.new(|cx| TextInput::new("", cx));
        let subscriptions = [
            cx.observe_in(&devices, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe(&field, |this, _, _: &Edited, cx| {
                this.problem = None;
                cx.notify();
            }),
        ];
        Self {
            devices,
            question: cx.new(Confirm::new),
            presence: Presence::hidden(),
            page: Page::Code,
            problem: None,
            field,
            main: cx.focus_handle(),
            close: cx.focus_handle(),
            back: None,
            subscriptions,
        }
    }

    pub fn question(&self) -> &Entity<Confirm> {
        &self.question
    }

    // To link one, or to name one that is linked.
    pub fn open(&mut self, tv: Option<TvId>, window: &mut Window, cx: &mut Context<Self>) {
        self.back = window.focused(cx);
        self.presence.set(true);
        self.show(tv.map_or(Page::Code, |tv| Page::Name { tv, is_new: false }), window, cx);
    }

    fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.problem = None;
        let text = match page {
            Page::Code => SharedString::default(),
            Page::Name { tv, .. } => self.devices.read(cx).tv_name(tv, cx),
        };
        let field = cx.new(|cx| {
            let mut field = TextInput::new(if page == Page::Code { "Code on the TV" } else { "Name" }, cx);
            field.set_text(text, cx);
            field
        });
        self.subscriptions[1] = cx.subscribe(&field, |this, _, _: &Edited, cx| {
            this.problem = None;
            cx.notify();
        });
        let focus = if self.has_field(cx) { field.focus_handle(cx) } else { self.close.clone() };
        self.field = field;
        window.focus(&focus, cx);
        cx.notify();
    }

    // The name of a TV can say who lives there.
    fn has_field(&self, cx: &Context<Self>) -> bool {
        self.page == Page::Code || !covers(Cover::Account, cx)
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.devices.update(cx, |devices, _| devices.stop_linking());
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_shown() {
            return;
        }
        let devices = self.devices.read(cx);
        match devices.linking() {
            Some(Linking::Linked(tv)) => {
                let tv = *tv;
                self.devices.update(cx, |devices, _| devices.stop_linking());
                self.show(Page::Name { tv, is_new: true }, window, cx);
            }
            Some(Linking::Failed(text)) => {
                self.problem = Some(text.clone());
                self.devices.update(cx, |devices, _| devices.stop_linking());
                window.focus(&self.field.focus_handle(cx), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().clone();
        match self.page {
            Page::Code if self.is_asking(cx) || text.trim().is_empty() => {}
            Page::Code => {
                if !self.devices.update(cx, |devices, cx| devices.link_tv(&text, cx)) {
                    self.problem = Some("The code only has digits, usually 12 of them.".into());
                }
            }
            Page::Name { tv, .. } => {
                if self.has_field(cx) {
                    self.devices.read(cx).rename_tv(tv, &text);
                }
                self.close(window, cx);
            }
        }
        cx.notify();
    }

    fn is_asking(&self, cx: &Context<Self>) -> bool {
        matches!(self.devices.read(cx).linking(), Some(Linking::Asking))
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.field.focus_handle(cx);
        let stops =
            if self.has_field(cx) { vec![&field, &self.close, &self.main] } else { vec![&self.close, &self.main] };
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None if event.keystroke.key == "enter" && field.is_focused(window) => self.submit(window, cx),
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_field(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let focus = self.field.focus_handle(cx);
        let border = if focus.is_focused(window) { theme.link } else { theme.outline };
        div()
            .h(px(40.0))
            .px_4()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(border)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(div().flex_1().min_w_0().h_full().child(self.field.clone()))
    }
}

impl Render for TvWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return self.question.clone().into_any_element() };
        let theme = cx.global::<Theme>();
        let is_asking = self.is_asking(cx);
        let (title, text, submit) = match self.page {
            Page::Code => (
                "Link with TV code",
                "Open YouTube on the TV, go to its settings and choose \u{201c}Link with TV code\u{201d}. Then type the \
                 code here.",
                "Link",
            ),
            Page::Name { is_new: true, .. } => (
                "The TV is linked",
                "You find it under the devices button in the player. You can give it another name here.",
                "Done",
            ),
            Page::Name { .. } => ("Rename the TV", "Only FerrisTube on this computer uses this name.", "Save"),
        };
        let below = match &self.problem {
            Some(problem) => Some(div().child(problem.clone())),
            None if is_asking => {
                Some(div().flex().items_center().gap_3().child(spinner(theme)).child("Asking YouTube for the TV"))
            }
            None => None,
        };
        let body = div()
            .pt_2()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_color(theme.text_secondary).child(text))
            .child(match self.has_field(cx) {
                true => self.render_field(theme, window, cx),
                false => div().child("Its name is hidden while Streamer mode is on."),
            })
            .children(below);
        let close = dialog_button(
            "close-tv",
            word(if self.page == Page::Code { Word::Cancel } else { Word::Close }, cx),
            theme,
        )
        .track_focus(&self.close)
        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let submit = dialog_button("submit-tv", submit, theme)
            .track_focus(&self.main)
            .text_color(theme.link)
            .when(is_asking, |button| button.opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: title.into(),
            body: body.into_any_element(),
            buttons: vec![close, submit],
        };
        let this = cx.weak_entity();
        // A click beside it would throw away what somebody is typing.
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| window.focus(&this.close, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).child(self.question.clone()).into_any_element()
    }
}
