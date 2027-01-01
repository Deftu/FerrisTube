use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_innertube::ChatForm;
use ferristube_ui::chat::ChatEmojis;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    App, Autocapitalize, Context, Entity, EntityInputHandler, EventEmitter, Focusable, Pixels, Role, ScrollHandle,
    SharedString, Subscription, TextInputAction, TextInputConfiguration, UniformListScrollHandle, Window, div, px, rgb,
};

use crate::destination::PageEvent;
use crate::drafts::{Drafts, Stage, Way, Writing};
use crate::field::{focus, menu_area};
use crate::letters::beside;
use crate::sheet::{Entry, Menu};
use crate::top_bar::icon_button;
use crate::trailer::MainPlayer;
use crate::watch::{Covered, emoji_grid};
use crate::wide::{READ, margin};

// All guessed.
const OPEN: Duration = Duration::from_millis(200);
const CLOSE: Duration = Duration::from_millis(150);
const SHADE: f32 = 0.5;
const TALLEST: f32 = 140.0;
const LINE: f32 = 22.0;
const LETTERS: f32 = 16.0;
const SIDE: f32 = 16.0;
const RISES: f32 = 60.0;
const EMOJIS: f32 = 264.0;
const TOO_LONG: u32 = 0xff4e45;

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
    // Whether emojis are where the keyboard would be.
    is_picking: bool,
    emojis: UniformListScrollHandle,
    _edits: Subscription,
    // For the seconds that a chat in slow mode still takes nothing.
    _drafts: Subscription,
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
        let placeholder: SharedString = match &writing.way {
            Way::Comment { .. } => word(Word::AddComment, cx),
            Way::Reply(_) => "Add a reply...".into(),
            Way::Edit(_) => "".into(),
            Way::Chat(form) => form.placeholder.clone().map_or("Chat...".into(), SharedString::from),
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
        self.open = Some(Open {
            writing,
            input,
            is_picking: false,
            emojis: UniformListScrollHandle::new(),
            _edits: edits,
            _drafts: cx.observe(&Drafts::of(cx), |_, _, cx| cx.notify()),
        });
        self.presence.set(true);
        cx.notify();
    }

    // The draft stays.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.presence.set(false);
            window.blur(cx);
            cx.set_global(Covered::default());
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
        let fits = match &writing.way {
            Way::Chat(form) => length(form, &writing.emojis, text) <= form.longest && self.wait(cx).is_none(),
            _ => true,
        };
        self.is_open() && fits && !text.trim().is_empty() && (writing.is_once() || *text != writing.start)
    }

    fn wait(&self, cx: &App) -> Option<u64> {
        let writing = &self.open.as_ref()?.writing;
        matches!(writing.way, Way::Chat(_)).then(|| Drafts::of(cx).read(cx).wait_of_chat(&writing.about)).flatten()
    }

    fn toggle_emojis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        open.is_picking = !open.is_picking;
        if open.is_picking {
            window.blur(cx);
        } else {
            focus(&open.input, window, cx);
        }
        cx.set_global(Covered(px(if open.is_picking { EMOJIS } else { 0.0 })));
        cx.notify();
    }

    fn pick(&mut self, emoji: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.open {
            open.input.update(cx, |input, cx| input.replace_text_in_range(None, emoji, window, cx));
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref().filter(|_| self.can_send(cx)) else { return };
        let (writing, text, drafts) = (open.writing.clone(), open.input.read(cx).text().clone(), Drafts::of(cx));
        let is_chat = matches!(writing.way, Way::Chat(_));
        // A message has only one line.
        let text = if is_chat && text.contains('\n') { text.replace('\n', " ").into() } else { text };
        let is_unsure = matches!(drafts.read(cx).of_writing(&writing), Some((_, Stage::Unsure)));
        if is_unsure && writing.is_once() {
            let composer = cx.weak_entity();
            let send = move |window: &mut Window, cx: &mut App| {
                drafts.update(cx, |drafts, cx| drafts.send(&writing, &text, true, cx));
                let _ = composer.update(cx, |composer, cx| composer.close(window, cx));
            };
            let entries =
                vec![Entry::new(Icon::Send, if is_chat { "Send again" } else { "Post again" }, Rc::new(send))];
            let title = Some(if is_chat { "It may be in the chat already" } else { "It may be posted already" }.into());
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
            Way::Comment { .. } | Way::Chat(_) => None,
            Way::Reply(_) => writing.to.as_ref().map(|to| format!("Reply to {to}").into()),
            Way::Edit(_) => Some("Edit comment".into()),
        }
    }

    // Beside the field of a chat: how long the text is, or how long to wait.
    fn count(&self, form: &ChatForm, theme: &Theme, cx: &App) -> Option<impl IntoElement + use<>> {
        let Open { writing, input, .. } = self.open.as_ref()?;
        let count = length(form, &writing.emojis, input.read(cx).text());
        let longest = form.longest;
        let text = match self.wait(cx) {
            Some(seconds) => format!("{seconds} s"),
            None if count > 0 => format!("{count}/{longest}"),
            None => return None,
        };
        let color = if count > longest { rgb(TOO_LONG) } else { theme.text_secondary };
        let count = div()
            .flex_none()
            .h(px(beside(LETTERS, LINE) + 24.0))
            .flex()
            .items_center()
            .text_size(px(12.0))
            .text_color(color);
        Some(count.child(text))
    }

    // Beside a video that fills the screen, only the chat's part of it.
    fn chat_width(&self, cx: &App) -> Option<Pixels> {
        let is_chat = self.open.as_ref().is_some_and(|open| matches!(open.writing.way, Way::Chat(_)));
        let player = cx.try_global::<MainPlayer>().filter(|_| is_chat)?.0.upgrade()?;
        player.read(cx).chat_width()
    }

    fn render_emojis(&self, open: &Open, width: Pixels, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let grid = emoji_grid(&open.writing.emojis, width, &open.emojis, theme, move |emoji, window, cx| {
            let _ = this.update(cx, |this, cx| this.pick(emoji, window, cx));
        });
        // From edge to edge, beyond what is free beside the field.
        div().ml(px(-SIDE)).w(width).h(px(EMOJIS)).child(grid)
    }
}

fn length(form: &ChatForm, emojis: &ChatEmojis, text: &str) -> usize {
    form.length(text.trim(), &emojis.shortcuts)
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let look = self.presence.look(cx);
        if look.is_none() {
            self.open = None;
        }
        // A tap on the field brings the keyboard back.
        if let Some(open) = &mut self.open
            && open.is_picking
            && open.input.focus_handle(cx).is_focused(window)
        {
            open.is_picking = false;
            cx.set_global(Covered::default());
        }
        let (Some(look), Some(open)) = (look, &self.open) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>().clone();
        let safe = window.insets().safe_area;
        let below = window.keyboard().bottom.max(safe.bottom);
        let screen = window.viewport_size().width;
        let beside_video = self.chat_width(cx).map(|width| screen - width);
        let (left, inner, side) = match beside_video {
            Some(left) => (left, px(0.0), px(0.0)),
            None => (px(0.0), safe.left, margin(READ, window)),
        };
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
        let chat = match &open.writing.way {
            Way::Chat(form) => Some(form.as_ref()),
            _ => None,
        };
        let is_picking = open.is_picking;
        let width = screen - left - inner - safe.right - side * 2.0;
        let emojis = is_picking.then(|| self.render_emojis(open, width, &theme, cx));
        let (icon, label) = if is_picking { (Icon::Keyboard, "Keyboard") } else { (Icon::Emoji, "Emoji") };
        let emoji_button = icon_button("emoji", icon, label, 24.0, &theme)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_emojis(window, cx)));
        let count = chat.and_then(|form| self.count(form, &theme, cx));
        // The chat goes on above the field, and people want to see it.
        let shade = if chat.is_some() { 0.0 } else { SHADE };
        let heading = self.heading().map(|heading| {
            let heading = div().w_full().pt_3().truncate().child(heading);
            heading.text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary)
        });
        page.child(
            div()
                .id("composer-shade")
                .role(Role::Button)
                .aria_label(word(Word::Close, cx))
                .absolute()
                .inset_0()
                .occlude()
                .bg(black(shade * look.value))
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
        )
        .child(
            div()
                .absolute()
                .left(left)
                .right_0()
                .bottom(below - px(RISES * (1.0 - look.value)))
                .opacity(look.value)
                .occlude()
                .pl(inner + px(SIDE) + side)
                .pr(safe.right + side)
                .bg(theme.menu)
                .children(heading)
                .child(div().w_full().flex().items_end().child(field).children(count).child(emoji_button).child(send))
                .children(emojis),
        )
        // What is below it, as the system's bar or the keyboard while it comes up.
        .child(div().absolute().left(left).right_0().bottom_0().h(below).occlude().bg(theme.menu).opacity(look.value))
    }
}
