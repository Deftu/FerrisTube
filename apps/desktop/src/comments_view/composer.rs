use std::cell::OnceCell;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{CommentAnswer, EditFailure, EmojiSet, RichText};
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Global, KeyBinding, MouseButton,
    SharedString, Subscription, Window, actions, div, px,
};

use super::parts::{filled_button, picture, shade, text_button};
use crate::emoji_picker::{EmojiChoices, EmojiEvent, EmojiPicker};
use crate::extensions::hides;
use crate::form::focusable;
use crate::icons::Icon;
use crate::streamer::covers;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const CONTEXT: &str = "Composer";

struct HasKeys;

impl Global for HasKeys {}

actions!(composer, [Send, Cancel]);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Comment,
    Reply,
    Edit,
}

pub enum ComposerEvent {
    Send(String),
    Cancel,
}

// The box a comment is written in.
pub struct Composer {
    purpose: Purpose,
    input: Entity<TextInput>,
    avatar: Option<SharedString>,
    emojis: Rc<EmojiShelf>,
    picker: Option<(Entity<EmojiPicker>, Subscription)>,
    before: SharedString,
    is_sending: bool,
    _edits: Subscription,
}

impl EventEmitter<ComposerEvent> for Composer {}

// The emoji of one page of comments. Most people never open the picker, so its list is only made then.
#[derive(Default)]
pub struct EmojiShelf {
    set: EmojiSet,
    choices: OnceCell<Rc<EmojiChoices>>,
}

impl EmojiShelf {
    pub fn new(set: EmojiSet) -> Self {
        Self { set, choices: OnceCell::new() }
    }

    // What was written here, as it's going to look.
    pub fn typed(&self, text: String) -> RichText {
        RichText { text: text.into(), ..RichText::default() }.with_pictures(|name| self.set.picture(name))
    }

    fn choices(&self) -> Rc<EmojiChoices> {
        self.choices.get_or_init(|| Rc::new(EmojiChoices::new(&self.set))).clone()
    }
}

impl Purpose {
    fn placeholder(self, cx: &App) -> SharedString {
        match self {
            Self::Comment => word(Word::AddComment, cx),
            Self::Reply => "Add a reply...".into(),
            Self::Edit => SharedString::default(),
        }
    }

    fn button(self, cx: &App) -> SharedString {
        match self {
            Self::Comment => "Comment".into(),
            Self::Reply => word(Word::Reply, cx),
            Self::Edit => word(Word::Save, cx),
        }
    }

    // What to tell someone when it didn't work.
    pub fn outcome<T>(self, answer: Result<CommentAnswer<T>, EditFailure>) -> Result<T, SharedString> {
        let refused = match self {
            Self::Comment => "Your comment wasn't posted. Try again.",
            Self::Reply => "Your reply wasn't posted. Try again.",
            Self::Edit => "Your changes weren't saved. Try again.",
        };
        let lost = match self {
            Self::Comment => "YouTube didn't answer. Check if your comment is there before you post it again.",
            Self::Reply => "YouTube didn't answer. Check if your reply is there before you post it again.",
            Self::Edit => "YouTube didn't answer, so it's unclear whether your changes were saved.",
        };
        match answer {
            Ok(CommentAnswer::Done(done)) => Ok(done),
            Ok(CommentAnswer::Refused(reason)) => Err(reason.map_or(refused.into(), SharedString::from)),
            Err(failure) => {
                log::warn!("a comment wasn't sent: {failure}");
                Err(match failure {
                    EditFailure::Refused(_) => refused.into(),
                    EditFailure::Unclear(_) => lost.into(),
                })
            }
        }
    }
}

impl Composer {
    // Once for all, as they're never taken back.
    pub fn bind_keys(cx: &mut App) {
        if cx.has_global::<HasKeys>() {
            return;
        }
        cx.set_global(HasKeys);
        cx.bind_keys([
            KeyBinding::new("ctrl-enter", Send, Some(CONTEXT)),
            KeyBinding::new("cmd-enter", Send, Some(CONTEXT)),
            KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        ]);
    }

    pub fn new(
        purpose: Purpose,
        text: impl Into<SharedString>,
        avatar: Option<SharedString>,
        emojis: Rc<EmojiShelf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let before = text.into();
        let input = cx.new(|cx| {
            let mut input = TextInput::with_lines(purpose.placeholder(cx), cx);
            input.set_text(before.clone(), cx);
            input
        });
        let edits = cx.subscribe(&input, |_, _, _: &Edited, cx| cx.notify());
        Self { purpose, input, avatar, emojis, picker: None, before, is_sending: false, _edits: edits }
    }

    pub fn has_failed(&mut self, cx: &mut Context<Self>) {
        self.is_sending = false;
        cx.notify();
    }

    // What is on its way can't be taken back, and without the box nobody would hear what became of it.
    fn cancel(&self, cx: &mut Context<Self>) {
        if !self.is_sending {
            cx.emit(ComposerEvent::Cancel);
        }
    }

    // Whether somebody has written something that isn't sent yet, or is on its way.
    pub fn has_draft(&self, cx: &App) -> bool {
        let text = self.input.read(cx).text();
        self.is_sending || (!text.trim().is_empty() && *text != self.before)
    }

    fn can_send(&self, cx: &App) -> bool {
        let text = self.input.read(cx).text();
        !self.is_sending && !text.trim().is_empty() && (self.purpose != Purpose::Edit || *text != self.before)
    }

    fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            return self.close_picker(window, cx);
        }
        let choices = self.emojis.choices();
        let picker = cx.new(|cx| EmojiPicker::new(choices, cx));
        window.focus(&picker.focus_handle(cx), cx);
        let events = cx.subscribe_in(&picker, window, |this, _, event, window, cx| match event {
            EmojiEvent::Pick(text) => {
                this.input.update(cx, |input, cx| input.replace_text_in_range(None, text, window, cx));
            }
            EmojiEvent::Close => this.close_picker(window, cx),
        });
        self.picker = Some((picker, events));
        cx.notify();
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    // Whether someone types here, or looks for an emoji.
    pub fn is_in_use(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle(cx).is_focused(window)
            || self.picker.as_ref().is_some_and(|(picker, _)| picker.focus_handle(cx).is_focused(window))
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.can_send(cx) {
            self.is_sending = true;
            cx.emit(ComposerEvent::Send(self.input.read(cx).text().trim().to_owned()));
            cx.notify();
        }
    }
}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let is_focused = self.focus_handle(cx).is_focused(window);
        let avatar = match self.purpose {
            Purpose::Comment => Some(40.0),
            Purpose::Reply => Some(24.0),
            Purpose::Edit => None,
        };
        let line = div().absolute().left_0().right_0().top_full();
        let line = if is_focused {
            line.h(px(2.0)).bg(theme.text)
        } else {
            line.h(px(1.0)).bg(shade(theme, 0x909090, 0x909090))
        };
        let input = div()
            .relative()
            .w_full()
            .pb(px(3.0))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(self.input.clone())
            .child(line);
        let hover = theme.chip_hover;
        let emoji = focusable("pick-emoji", theme)
            .size(px(40.0))
            .ml(px(-8.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .when(self.picker.is_some(), |button| button.bg(theme.chip))
            .hover(move |style| style.bg(hover))
            .aria_label("Emoji")
            .tooltip(tooltip("Emoji"))
            .child(Icon::Emoji.view(24.0, theme.text))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_picker(window, cx)));
        let picker = self.picker.as_ref().map(|(picker, _)| div().mt_2().child(picker.clone()));
        let buttons = div()
            .mt(px(8.5))
            .flex()
            .gap_2()
            .child(emoji)
            .child(div().flex_1())
            .child(
                text_button("cancel-comment", word(Word::Cancel, cx), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .child(
                filled_button("send-comment", self.purpose.button(cx), self.can_send(cx), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
            );
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Send, _, cx| this.send(cx)))
            .on_action(cx.listener(|this, _: &Cancel, _, cx| this.cancel(cx)))
            // The text would lose the focus to a button.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .w_full()
            .flex()
            .gap_4()
            .children(
                avatar
                    .filter(|_| !hides(Part::CommentPictures, cx))
                    .map(|size| picture(self.avatar.clone().filter(|_| !covers(Cover::Account, cx)), size, theme)),
            )
            .child(div().flex_1().min_w_0().child(input).child(buttons).children(picker))
    }
}
