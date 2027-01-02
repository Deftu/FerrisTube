use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_innertube::{ChatItem, ChatItemKind, Target};
use ferristube_text as text;
use ferristube_ui::chat::{LINE, TEXT, avatar};
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::OnOpen;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, Pixels, Role, SharedString, Stateful, TimedTransformation,
    Transformation, Window, div, list, px, relative,
};

use super::super::comments::again;
use super::{Covered, LiveChat, LiveChatEvent, State};
use crate::account::Deed;
use crate::chips::chips;
use crate::drafts::{Drafts, Stage};
use crate::letters::Grows;
use crate::press::Touchable;

// All guessed. The box to write in is the one of the comments.
const SIDE: f32 = 12.0;
const BOX: f32 = 36.0;
const FIELD_RADIUS: f32 = 8.0;
const ABOVE_FIELD: f32 = 7.0;
const AVATAR: f32 = 24.0;
const NOTE: f32 = 50.0;
const DOWN: f32 = 40.0;
const SPINNER: f32 = 40.0;
const TURN: Duration = Duration::from_millis(1100);
// Of the panel's height. The messages need room too.
const MOST_FOR_BANNERS: f32 = 0.4;
// Beside the numbers of the rows in the list.
const OPENED_TICKER: usize = usize::MAX - 1;

fn has_menu(item: &ChatItem) -> bool {
    let has_words = matches!(
        item.kind,
        ChatItemKind::Message(_) | ChatItemKind::SuperChat { .. } | ChatItemKind::Member { message: Some(_), .. }
    );
    item.menu.is_some() || has_words
}

impl LiveChat {
    pub fn title(&self) -> SharedString {
        if self.is_replay() { text::chat::TITLE_REPLAY.get() } else { text::chat::TITLE.get() }.into()
    }

    fn render_views(&self, theme: &Theme, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.views.len() < 2 {
            return None;
        }
        let chosen = self.views.iter().position(|view| view.is_current).unwrap_or(0);
        let names = self.views.iter().map(|view| SharedString::from(view.name.clone()));
        let this = cx.weak_entity();
        Some(chips(names, chosen, &self.view_scroll, theme, move |index, _, cx| {
            let _ = this.update(cx, |this, cx| this.choose_view(index, cx));
        }))
    }

    // What stays above the messages: who paid, a poll and the pinned message.
    fn render_banners(&self, theme: &Theme, on_open: &OnOpen, cx: &Context<Self>) -> [Option<AnyElement>; 2] {
        let part = |part: AnyElement| div().w_full().flex_none().border_b_1().border_color(theme.outline).child(part);
        let this = cx.weak_entity();
        let tickers = (!self.shown.tickers.is_empty()).then(|| {
            let tickers = self.shown.tickers.view(|id| {
                let (this, id) = (this.clone(), id.clone());
                div().id(id.clone()).on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let opened = &mut this.shown.tickers.opened;
                        *opened = if opened.as_ref() == Some(&id) { None } else { Some(id.clone()) };
                        cx.notify();
                    });
                })
            });
            part(tickers.restrict_scroll_to_axis().into_any_element())
        });
        let poll = self.shown.poll.as_ref().map(|poll| {
            let turn = cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(poll) = &mut this.shown.poll {
                    poll.is_open = !poll.is_open;
                }
                cx.notify();
            });
            part(
                div().id("chat-poll").w_full().ripples(theme).on_click(turn).child(poll.view(theme)).into_any_element(),
            )
        });
        let pinned = self.shown.pinned.as_ref().map(|pinned| {
            let turn = cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(pinned) = &mut this.shown.pinned {
                    pinned.is_open = !pinned.is_open;
                }
                cx.notify();
            });
            let view = pinned.view(theme, on_open);
            part(div().id("pinned-message").w_full().ripples(theme).on_click(turn).child(view).into_any_element())
        });
        let has_banners = poll.is_some() || pinned.is_some();
        // Their share of the height is that of the whole panel.
        let banners = div()
            .id("chat-banners")
            .w_full()
            .flex_none()
            .max_h(relative(MOST_FOR_BANNERS))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .children(poll)
            .children(pinned);
        [tickers.map(IntoElement::into_any_element), has_banners.then(|| banners.into_any_element())]
    }

    fn render_row(&self, index: usize, on_open: &OnOpen, cx: &Context<Self>) -> AnyElement {
        let Some(row) = self.shown.rows.get(index) else { return div().into_any_element() };
        let theme = cx.global::<Theme>();
        let line = div().id(SharedString::from(row.item.id.clone())).w_full().child(row.view(index, theme, on_open));
        if !has_menu(&row.item) {
            return line.into_any_element();
        }
        let (this, held) = (cx.weak_entity(), row.item.clone());
        line.ripples(theme)
            .holds(move |_, cx| {
                let _ = this.update(cx, |this, cx| this.offer(&held, cx));
            })
            .into_any_element()
    }

    fn render_messages(&self, theme: &Theme, on_open: &OnOpen, cx: &Context<Self>) -> Div {
        let open = on_open.clone();
        let rows = cx.processor(move |this, index: usize, _, cx| this.render_row(index, &open, cx));
        let opened = self.shown.tickers.opened().map(|row| {
            div()
                .id("opened-ticker")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .py_1()
                .bg(theme.menu)
                .shadow_lg()
                .child(row.view(OPENED_TICKER, theme, on_open))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.shown.tickers.opened = None;
                    cx.notify();
                }))
        });
        let spinner = (self.state == State::Loading).then(|| {
            let turn = TimedTransformation::rotation(TURN, Transformation::default());
            let spinner = Icon::Spinner.view(SPINNER, theme.text_secondary).with_timed_transformation(turn);
            div().absolute().inset_0().flex().items_center().justify_center().child(spinner)
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(list(self.shown.list.clone(), rows).size_full())
            .children(self.shown.is_held().then(|| Self::render_down(theme, cx)))
            .children(opened)
            .children(spinner)
    }

    fn render_down(theme: &Theme, cx: &Context<Self>) -> Div {
        let button = div()
            .id("newest-messages")
            .role(Role::Button)
            .aria_label(text::chat::GO_TO_NEWEST.get())
            .occlude()
            .size(px(DOWN))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme.inverse)
            .shadow_md()
            .lights_up_in(theme.inverse_text)
            .child(Icon::Down.view(22.0, theme.inverse_text))
            .on_click(cx.listener(|this, _, _, cx| this.go_down(cx)));
        div().absolute().bottom_2().left_0().right_0().flex().justify_center().child(button)
    }

    fn render_note(text: SharedString, icon: Icon, button: Option<Stateful<Div>>, theme: &Theme) -> Div {
        div()
            .w_full()
            .min_h(px(NOTE))
            .px(px(SIDE))
            .py(px(ABOVE_FIELD))
            .flex()
            .items_center()
            .gap(px(SIDE))
            .text_color(theme.text_secondary)
            .child(icon.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().child(text))
            .children(button)
    }

    // Where the person writes, with what is left of the last try.
    fn render_box(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let form = self.form.as_ref()?;
        let draft = self.draft(cx);
        let is_sending = matches!(draft, Some((_, Stage::Sending)));
        let (text, color) = match draft {
            Some((_, Stage::Sending)) => (text::common::SENDING.get().into(), theme.text_secondary),
            Some((text, _)) => (text, theme.text),
            None => {
                let words = form.placeholder.clone().map_or(text::chat::PLACEHOLDER.get().into(), SharedString::from);
                (words, theme.text_secondary)
            }
        };
        let (seconds, wait) = &self.wait;
        let field = div()
            .id("write-chat")
            .role(Role::Button)
            .aria_label(text::chat::WRITE.get())
            .flex_1()
            .min_w_0()
            .tall(BOX)
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(FIELD_RADIUS))
            .bg(theme.chip)
            .text_size(px(14.0))
            .text_color(color)
            .when(!is_sending, |field| field.ripples(theme).on_click(cx.listener(|this, _, _, cx| this.write(cx))))
            .child(div().flex_1().min_w_0().truncate().child(text))
            .children((*seconds > 0).then(|| div().flex_none().text_color(theme.text_secondary).child(wait.clone())));
        let picture = form.avatar.clone().map(SharedString::from);
        Some(
            div()
                .w_full()
                .px(px(SIDE))
                .py(px(ABOVE_FIELD))
                .flex()
                .items_center()
                .gap(px(SIDE))
                .child(avatar(picture, AVATAR, theme.chip.into()))
                .child(field),
        )
    }

    fn render_closed(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let closed = self.closed.as_ref()?;
        let icon = closed.icon.as_deref().unwrap_or_default();
        let is_for_members = icon.contains("SPONSORSHIPS") || icon.contains("MEMBERS");
        let button = |id: &'static str, label: SharedString| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .flex_none()
                .tall(BOX)
                .px_4()
                .flex()
                .items_center()
                .rounded_full()
                .bg(theme.inverse)
                .text_color(theme.inverse_text)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .lights_up_in(theme.inverse_text)
                .child(label)
        };
        let button = if !self.backend.youtube.account().is_signed_in() {
            let ask = cx.listener(|_, _, _, cx| cx.emit(LiveChatEvent::Needs(Deed::Chat)));
            Some(button("chat-sign-in", word(Word::SignIn, cx)).on_click(ask))
        } else if let Some(channel) = self.channel_id.as_ref().filter(|_| is_for_members) {
            let address = format!("https://www.youtube.com/channel/{channel}/join");
            let join = cx.listener(move |_, _, _, cx| cx.emit(LiveChatEvent::Outside(address.clone())));
            Some(button("chat-join", text::chat::JOIN.get().into()).on_click(join))
        } else {
            None
        };
        let icon = if is_for_members { Icon::Memberships } else { Icon::Lock };
        Some(Self::render_note(closed.reason.clone().into(), icon, button, theme))
    }

    fn render_footer(&self, below: Pixels, theme: &Theme, cx: &Context<Self>) -> Div {
        let reconnecting = self.shown.reconnecting().filter(|_| self.state == State::Open).map(|message| {
            let message = div().w_full().px(px(SIDE)).pt(px(ABOVE_FIELD)).child(message.to_owned());
            message.text_color(theme.text_secondary)
        });
        let input = match &self.state {
            State::Over => Some(Self::render_note(text::chat::ENDED.get().into(), Icon::Info, None, theme)),
            State::Lost(message) => {
                let again = again(theme).on_click(cx.listener(|this, _, _, cx| this.retry(cx)));
                Some(Self::render_note(message.clone(), Icon::Info, Some(again), theme))
            }
            State::Loading | State::Open => self.render_box(theme, cx).or_else(|| self.render_closed(theme, cx)),
        };
        let has_something = reconnecting.is_some() || input.is_some();
        let footer = div().flex_none().w_full().pb(below).when(has_something, |footer| footer.bg(theme.menu));
        footer.children(reconnecting).children(input)
    }
}

impl Render for LiveChat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = window.insets().safe_area;
        // The newest message stays in sight while somebody writes.
        let covered = cx.try_global::<Covered>().map_or(px(0.0), |covered| covered.0);
        let below = window.keyboard().bottom.max(safe.bottom + covered);
        let wait = Drafts::of(cx).read(cx).wait_of_chat(&self.video_id).unwrap_or_default();
        if wait != self.wait.0 {
            self.wait = (wait, text::chat::wait(&wait.to_string()).into());
        }
        let theme = cx.global::<Theme>().clone();
        let this = cx.weak_entity();
        let on_open: OnOpen = Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(LiveChatEvent::Follow(target.clone())));
        });
        // There's only room for the messages then.
        let is_writing = below > safe.bottom;
        let banners = if is_writing { [None, None] } else { self.render_banners(&theme, &on_open, cx) };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(TEXT))
            .line_height(px(LINE))
            .text_color(theme.text)
            .children(self.render_views(&theme, cx))
            .children(banners.into_iter().flatten())
            .child(self.render_messages(&theme, &on_open, cx))
            .child(self.render_footer(below, &theme, cx))
    }
}
