use std::rc::Rc;
use std::time::Duration;

use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    App, Autocapitalize, Context, Entity, EntityInputHandler, EventEmitter, Role, ScrollHandle, SharedString,
    Subscription, TextInputAction, TextInputConfiguration, Window, div, px,
};

use crate::destination::PageEvent;
use crate::drafts::{Drafts, Stage, Way, Writing};
use crate::field::{focus, menu_area};
use crate::sheet::{Entry, Menu};
use crate::top_bar::icon_button;

// All guessed.
const OPEN: Duration = Duration::from_millis(200);
const CLOSE: Duration = Duration::from_millis(150);
const SHADE: f32 = 0.5;
const TALLEST: f32 = 140.0;
const LINE: f32 = 22.0;
const LETTERS: f32 = 16.0;
const SIDE: f32 = 16.0;
const RISES: f32 = 60.0;

// The field for a comment, right above the keyboard and over everything else. It only edits a draft, which is there
// again whenever the field opens.
pub struct Composer {
    open: Option<Open>,
    presence: Presence,
    scroll: ScrollHandle,
}

struct Open {
    writing: Writing,
    input: Entity<TextInput>,
    _edits: Subscription,
}

impl EventEmitter<PageEvent> for Composer {}

impl Composer {
    pub fn new() -> Self {
        Self { open: None, presence: Presence::hidden().lasting(OPEN, CLOSE), scroll: ScrollHandle::new() }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn open(&mut self, writing: Writing, window: &mut Window, cx: &mut Context<Self>) {
        let draft = Drafts::of(cx).read(cx).of_writing(&writing);
        let text = match draft {
            Some((_, Stage::Sending)) => return cx.emit(PageEvent::Say("Sending...".into())),
            Some((text, _)) => text,
            None => writing.start.clone(),
        };
        let keyboard = TextInputConfiguration {
            suggestions: true,
            autocorrect: true,
            autocapitalize: Autocapitalize::Sentences,
            input_action: TextInputAction::Enter,
        };
        let placeholder = match writing.way {
            Way::Comment { .. } => "Add a comment...",
            Way::Reply(_) => "Add a reply...",
            Way::Edit(_) => "",
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::with_lines(placeholder, cx).with_keyboard(keyboard);
            input.set_text(text, cx);
            input
        });
        let edits = cx.subscribe_in(&input, window, |this, _, _: &Edited, window, cx| this.on_edit(window, cx));
        focus(&input, window, cx);
        self.scroll = ScrollHandle::new();
        self.scroll.scroll_to_bottom();
        self.open = Some(Open { writing, input, _edits: edits });
        self.presence.set(true);
        cx.notify();
    }

    // The draft stays.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.presence.set(false);
            window.blur(cx);
            cx.notify();
        }
    }

    fn on_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open { writing, input, .. }) = self.open.as_ref().filter(|_| self.presence.is_shown()) else { return };
        let text = input.read(cx).text().clone();
        Drafts::of(cx).update(cx, |drafts, cx| drafts.keep(writing, &text, cx));
        // The line that somebody writes at the end of has to be in sight.
        let cursor = input.update(cx, |input, cx| input.selected_text_range(true, window, cx));
        if cursor.is_some_and(|cursor| cursor.range.end >= text.encode_utf16().count()) {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    fn can_send(&self, cx: &App) -> bool {
        let Some(Open { writing, input, .. }) = &self.open else { return false };
        let text = input.read(cx).text();
        self.is_open() && !text.trim().is_empty() && (writing.is_once() || *text != writing.start)
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref().filter(|_| self.can_send(cx)) else { return };
        let (writing, text, drafts) = (open.writing.clone(), open.input.read(cx).text().clone(), Drafts::of(cx));
        let is_unsure = matches!(drafts.read(cx).of_writing(&writing), Some((_, Stage::Unsure)));
        if is_unsure && writing.is_once() {
            let composer = cx.weak_entity();
            let send = move |window: &mut Window, cx: &mut App| {
                drafts.update(cx, |drafts, cx| drafts.send(&writing, &text, true, cx));
                let _ = composer.update(cx, |composer, cx| composer.close(window, cx));
            };
            let entries = vec![Entry::new(Icon::Send, "Post again", Rc::new(send))];
            let title = Some("It may be posted already".into());
            // The keyboard would lie over the question.
            window.blur(cx);
            return cx.emit(PageEvent::Menu(Menu { title, entries, ..Menu::default() }));
        }
        drafts.update(cx, |drafts, cx| drafts.send(&writing, &text, false, cx));
        self.close(window, cx);
    }

    fn heading(&self) -> Option<SharedString> {
        let writing = &self.open.as_ref()?.writing;
        match writing.way {
            Way::Comment { .. } => None,
            Way::Reply(_) => writing.to.as_ref().map(|to| format!("Reply to {to}").into()),
            Way::Edit(_) => Some("Edit comment".into()),
        }
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let look = self.presence.look(cx);
        if look.is_none() {
            self.open = None;
        }
        let (Some(look), Some(open)) = (look, &self.open) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>().clone();
        let insets = window.insets();
        let below = insets.ime.bottom.max(insets.safe_area.bottom);
        let can_send = self.can_send(cx);
        let send = icon_button("send", Icon::Send, "Send", 24.0, &theme)
            .when(!can_send, |button| button.opacity(0.4))
            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
        let field = div()
            .id("writing")
            .flex_1()
            .min_w_0()
            .max_h(px(TALLEST))
            .py(px(12.0))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .text_size(px(LETTERS))
            .line_height(px(LINE))
            .child(div().relative().w_full().child(open.input.clone()).child(menu_area(open.input.clone())));
        let heading = self.heading().map(|heading| {
            let heading = div().w_full().pt_3().truncate().child(heading);
            heading.text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary)
        });
        page.child(
            div()
                .id("composer-shade")
                .role(Role::Button)
                .aria_label("Close")
                .absolute()
                .inset_0()
                .occlude()
                .bg(black(SHADE * look.value))
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .bottom(below - px(RISES * (1.0 - look.value)))
                .opacity(look.value)
                .occlude()
                .pl(insets.safe_area.left + px(SIDE))
                .pr(insets.safe_area.right)
                .bg(theme.menu)
                .children(heading)
                .child(div().w_full().flex().items_end().child(field).child(send)),
        )
        // What is below it, as the system's bar or the keyboard while it comes up.
        .child(div().absolute().left_0().bottom_0().w_full().h(below).occlude().bg(theme.menu).opacity(look.value))
    }
}
