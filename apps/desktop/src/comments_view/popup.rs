use std::rc::Rc;

use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, KeyBinding, Pixels, Point, SharedString, Window, actions,
    anchored, deferred, div, point, px,
};

use super::parts::{filled_button, text_button};
use crate::icons::Icon;
use crate::motion::Presence;
use crate::popover::{Origin, card, popover};
use crate::theme::{Theme, black};

const CONTEXT: &str = "CommentPopup";

actions!(comment_popup, [Close]);

#[derive(Clone, Copy)]
pub enum Choice {
    SignIn,
    Edit,
    AskToDelete,
    Delete,
}

type OnChoice = Rc<dyn Fn(Choice, &mut Window, &mut App)>;

pub enum Content {
    // The question for someone who isn't signed in.
    SignIn,
    Menu { can_edit: bool, can_delete: bool },
    Delete { title: SharedString, message: SharedString },
}

// What opens above the comments: a menu or a question.
pub struct Popup {
    open: Option<Open>,
    focus: FocusHandle,
}

struct Open {
    content: Content,
    position: Point<Pixels>,
    on_choice: OnChoice,
    presence: Presence,
}

impl Popup {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.bind_keys([KeyBinding::new("escape", Close, Some(CONTEXT))]);
        Self { open: None, focus: cx.focus_handle() }
    }

    pub fn open(
        &mut self,
        content: Content,
        position: Point<Pixels>,
        on_choice: impl Fn(Choice, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = Some(Open { content, position, on_choice: Rc::new(on_choice), presence: Presence::opening() });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.presence.set(false);
            cx.notify();
        }
    }

    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(on_choice) = self.open.as_ref().map(|open| open.on_choice.clone()) else { return };
        self.close(cx);
        // The answer can open the next question.
        window.defer(cx, move |window, cx| on_choice(choice, window, cx));
    }

    fn render_sign_in(theme: &Theme, cx: &Context<Self>) -> Div {
        content(theme)
            .min_w(px(301.0))
            .whitespace_nowrap()
            .p_6()
            .child(title("Want to join the conversation?".into()))
            .child(message("Sign in to continue".into(), theme))
            .child(
                filled_button("sign-in-to-comment", word(Word::SignIn, cx), true, theme)
                    .mt_4()
                    .w_full()
                    .on_click(cx.listener(|this, _, window, cx| this.choose(Choice::SignIn, window, cx))),
            )
    }

    fn render_menu(can_edit: bool, can_delete: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let entries =
            [(can_edit, Icon::Edit, "Edit", Choice::Edit), (can_delete, Icon::Delete, "Delete", Choice::AskToDelete)];
        let entries = entries.into_iter().filter(|(is_shown, ..)| *is_shown).map(|(_, icon, label, choice)| {
            div()
                .id(label)
                .h(px(36.0))
                .pl_4()
                .pr_9()
                .flex()
                .items_center()
                .gap_4()
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .child(icon.view(24.0, theme.text))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(choice, window, cx)))
        });
        content(theme).py_2().text_size(px(14.0)).children(entries)
    }

    fn render_delete(question: SharedString, text: SharedString, theme: &Theme, cx: &Context<Self>) -> Div {
        let content = content(theme).text_area("question").selectable(true);
        content.w(px(360.0)).p_6().child(title(question)).child(message(text, theme)).child(
            div()
                .mt_6()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    text_button("keep-comment", word(Word::Cancel, cx), theme)
                        .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                )
                .child(
                    text_button("delete-comment", "Delete", theme)
                        .text_color(theme.link)
                        .on_click(cx.listener(|this, _, window, cx| this.choose(Choice::Delete, window, cx))),
                ),
        )
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute();
        let Some((open, look)) = self.open.as_ref().and_then(|open| Some((open, open.presence.look(cx)?))) else {
            self.open = None;
            return root;
        };
        let theme = cx.global::<Theme>();
        let viewport = window.viewport_size();
        let is_question = matches!(open.content, Content::Delete { .. });
        let radius = if matches!(open.content, Content::SignIn) { 24.0 } else { 12.0 };
        let content: AnyElement = match &open.content {
            Content::SignIn => Self::render_sign_in(theme, cx).into_any_element(),
            Content::Menu { can_edit, can_delete } => {
                Self::render_menu(*can_edit, *can_delete, theme, cx).into_any_element()
            }
            Content::Delete { title, message } => {
                Self::render_delete(title.clone(), message.clone(), theme, cx).into_any_element()
            }
        };
        let origin = if is_question { Origin::CENTER } else { Origin::Mouse(open.position) };
        let card = popover(look, origin, card(theme).rounded(px(radius)), content);
        let card = if is_question {
            div().w(viewport.width).h(viewport.height).flex().items_center().justify_center().child(card)
        } else {
            div().child(card)
        };
        let position = if is_question { point(px(0.0), px(0.0)) } else { open.position };
        // Keeps the page still, and takes the click that closes the popup.
        let backdrop = div()
            .w(viewport.width)
            .h(viewport.height)
            .when(is_question, |backdrop| backdrop.bg(black(0.5 * look.value)))
            .when(!look.is_leaving, |backdrop| {
                backdrop.occlude().on_any_mouse_down(cx.listener(|this, _, _, cx| this.close(cx)))
            });
        let root = root.when(!look.is_leaving, |root| {
            root.track_focus(&self.focus)
                .key_context(CONTEXT)
                .on_action(cx.listener(|this, _: &Close, _, cx| this.close(cx)))
        });
        root.child(deferred(anchored().position(point(px(0.0), px(0.0))).child(backdrop)).with_priority(1)).child(
            deferred(anchored().position(position).snap_to_window_with_margin(px(8.0)).child(card)).with_priority(2),
        )
    }
}

fn content(theme: &Theme) -> Div {
    div()
        .occlude()
        .cursor_default()
        .text_color(theme.text)
        // The popup would lose the focus.
        .on_any_mouse_down(|_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
}

fn title(text: SharedString) -> Div {
    div().text_size(px(20.0)).line_height(px(28.0)).font_weight(FontWeight::SEMIBOLD).child(text)
}

fn message(text: SharedString, theme: &Theme) -> Div {
    div().mt_1().text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary).child(text)
}
