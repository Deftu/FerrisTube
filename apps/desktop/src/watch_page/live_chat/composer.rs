use std::rc::Rc;
use std::time::{Duration, Instant};

use ferristube_innertube::{ChatEmoji, ChatForm};
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EntityInputHandler, EventEmitter, Focusable, KeyBinding, MouseButton, SharedString,
    Subscription, Task, Window, actions, div, px, rgb,
};

use super::emoji_picker::EmojiPicker;
use super::row::avatar;
use crate::buttons::BUTTON_ICON;
use crate::icons::Icon;
use crate::streamer::covers;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const CONTEXT: &str = "LiveChat";
const AVATAR: f32 = 24.0;
const BUTTON: f32 = 40.0;
const SECOND: Duration = Duration::from_secs(1);
const FALLBACK: &str = "Chat...";
const TOO_LONG: u32 = 0xff4e45;

actions!(live_chat, [Send, CloseEmoji]);

pub enum ComposerEvent {
    Send { form: ChatForm, text: String },
    SuperChat,
}

// Where one person writes a message. Someone else gets a new one.
pub struct Composer {
    form: ChatForm,
    input: Entity<TextInput>,
    picker: EmojiPicker,
    custom: Rc<[SharedString]>,
    pub is_picking: bool,
    is_sending: bool,
    // Why the last message didn't go out.
    problem: Option<SharedString>,
    waits_until: Option<Instant>,
    clock: Option<Task<()>>,
    pub width: f32,
    _edits: Subscription,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Composer {
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([
            KeyBinding::new("enter", Send, Some(CONTEXT)),
            KeyBinding::new("escape", CloseEmoji, Some(CONTEXT)),
        ]);
    }

    pub fn new(form: ChatForm, emojis: &[ChatEmoji], cx: &mut Context<Self>) -> Self {
        let placeholder = placeholder(&form, cx);
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        let edits = cx.subscribe(&input, |this, _, _: &Edited, cx| {
            if this.waits_until.is_none() {
                this.problem = None;
            }
            cx.notify();
        });
        let custom = emojis.iter().filter(|emoji| emoji.is_custom).flat_map(|emoji| &emoji.shortcuts);
        Self {
            form,
            input,
            picker: EmojiPicker::new(emojis),
            custom: custom.map(SharedString::from).collect(),
            is_picking: false,
            is_sending: false,
            problem: None,
            waits_until: None,
            clock: None,
            width: 0.0,
            _edits: edits,
        }
    }

    // As YouTube counts it.
    fn length(&self, text: &str) -> usize {
        let mut length = text.chars().count();
        if text.contains(':') {
            for name in self.custom.iter() {
                let times = text.matches(&**name).count();
                length = (length + times * self.form.emoji_length).saturating_sub(times * name.chars().count());
            }
        }
        length
    }

    fn can_send(&self, cx: &App) -> bool {
        let text = self.input.read(cx).text();
        !self.is_sending
            && self.waits_until.is_none()
            && !text.trim().is_empty()
            && self.length(text.trim()) <= self.form.longest
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.can_send(cx) {
            self.is_sending = true;
            self.is_picking = false;
            let text = self.input.read(cx).text().trim().to_owned();
            cx.emit(ComposerEvent::Send { form: self.form.clone(), text });
            cx.notify();
        }
    }

    pub fn on_sent(&mut self, cx: &mut Context<Self>) {
        self.is_sending = false;
        self.problem = None;
        self.input.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    // The message may be in the chat already.
    pub fn on_lost(&mut self, cx: &mut Context<Self>) {
        let problem = "YouTube didn't answer. Check if your message is in the chat before you send it again.";
        self.on_refused(Some(problem.into()), None, cx);
    }

    pub fn on_refused(&mut self, reason: Option<String>, wait: Option<f64>, cx: &mut Context<Self>) {
        self.is_sending = false;
        self.problem = Some(reason.map_or("Your message wasn't sent. Try again.".into(), SharedString::from));
        let wait = wait.and_then(|wait| Duration::try_from_secs_f64(wait).ok()).filter(|wait| !wait.is_zero());
        self.waits_until = wait.map(|wait| Instant::now() + wait);
        self.clock = wait.map(|_| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(SECOND).await;
                    if !this.update(cx, Self::pass_second).unwrap_or(false) {
                        break;
                    }
                }
            })
        });
        cx.notify();
    }

    fn pass_second(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if self.waits_until.is_some_and(|until| until > Instant::now()) {
            return true;
        }
        self.waits_until = None;
        self.problem = None;
        false
    }

    fn insert(&mut self, text: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.replace_text_in_range(None, text, window, cx);
            window.focus(&input.focus_handle(cx), cx);
        });
    }

    fn render_picker(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let this = cx.weak_entity();
        let on_pick = Rc::new(move |text: &SharedString, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.insert(text, window, cx));
        });
        self.picker.view(self.width - 16.0, theme, on_pick).border_b_1().border_color(theme.outline)
    }
}

// YouTube's own often says who writes.
fn placeholder(form: &ChatForm, cx: &App) -> SharedString {
    let given = form.placeholder.clone().filter(|_| !covers(Cover::Account, cx));
    given.map_or(FALLBACK.into(), Into::into)
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placeholder = placeholder(&self.form, cx);
        self.input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        let theme = cx.global::<Theme>().clone();
        let length = self.length(self.input.read(cx).text().trim());
        let can_send = self.can_send(cx);
        let is_too_long = length > self.form.longest;
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let button = |id: &'static str, icon: Icon, label: &'static str, is_on: bool| {
            let color = if is_on { theme.text } else { theme.text_secondary };
            div()
                .id(id)
                .size(px(BUTTON))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .tooltip(tooltip(label))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .child(icon.view(BUTTON_ICON, color))
        };
        let wait = self.waits_until.map(|until| until.saturating_duration_since(Instant::now()).as_secs_f64().ceil());
        let note = self.problem.clone().map(|problem| {
            div()
                .w_full()
                .px_4()
                .pt_2()
                .flex()
                .justify_between()
                .gap_3()
                .text_color(theme.text_secondary)
                .child(div().flex_1().min_w_0().child(problem))
                .children(wait.map(|wait| div().flex_none().child(format!("{wait} s"))))
        });
        let field = div()
            .flex_1()
            .min_w_0()
            .h(px(BUTTON))
            .pl_4()
            .pr_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .bg(theme.chip)
            .cursor_text()
            // The page gives the focus to the player with every click.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.input.focus_handle(cx), cx)),
            )
            .child(div().flex_1().min_w_0().h_full().child(self.input.clone()))
            .when(length > 0, |field| {
                let color = if is_too_long { rgb(TOO_LONG) } else { theme.text_secondary };
                let count = format!("{length}/{}", self.form.longest);
                field.child(div().flex_none().text_size(px(12.0)).text_color(color).child(count))
            });
        let picture = self.form.avatar.clone().filter(|_| !covers(Cover::Account, cx)).map(SharedString::from);
        let row = div()
            .w_full()
            .pl_4()
            .pr_2()
            .py_2()
            .flex()
            .items_center()
            .gap_1()
            .child(avatar(picture, AVATAR, theme.chip.into()).mr_2())
            .child(field)
            .child(button("chat-emoji", Icon::Emoji, "Emoji", self.is_picking).on_click(cx.listener(
                |this, _, _, cx| {
                    this.is_picking = !this.is_picking;
                    cx.notify();
                },
            )))
            .when(length == 0, |row| {
                row.child(
                    button("chat-paid", Icon::Purchases, "Super Chat (opens in your browser)", false)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ComposerEvent::SuperChat))),
                )
            })
            .when(length > 0, |row| {
                row.child(
                    button("chat-send", Icon::Send, "Send", can_send)
                        .when(!can_send, |button| button.opacity(0.5).cursor_default())
                        .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                )
            });
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Send, _, cx| this.send(cx)))
            .on_action(cx.listener(|this, _: &CloseEmoji, _, cx| {
                if this.is_picking {
                    this.is_picking = false;
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }))
            // The text would lose the focus to a button.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .w_full()
            .when(self.is_picking, |composer| composer.child(self.render_picker(&theme, cx)))
            .children(note)
            .child(row)
    }
}
