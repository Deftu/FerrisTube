use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_innertube::{ChatOffer, Target};
use ferristube_ui::chat::{LINE, TEXT};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent,
    SharedString, Stateful, Transformation, Window, div, list, percentage, px,
};

use super::super::hold_page;
use super::menu::{ROW, has_menu};
use super::{ChatPanel, ChatPanelEvent, State};
use crate::autoscroll::Scroller;
use crate::buttons::{BUTTON, pill, strong};
use crate::form::{menu, menu_entry, reachable};
use crate::icons::Icon;
use crate::rich_text::OnOpen;
use crate::scrollbar::scrollbar;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const HEADER: f32 = 56.0;
// With its line.
const TICKERS: f32 = 49.0;
const RADIUS: f32 = 12.0;
const DOWN: f32 = 36.0;
const MOST_FOR_BANNERS: f32 = 0.5;

impl ChatPanel {
    fn title(&self) -> SharedString {
        let current = self.views.iter().find(|view| view.is_current).or_else(|| self.views.first());
        let fallback = if self.is_replay() { "Live chat replay" } else { "Live chat" };
        current.map_or(fallback.into(), |view| view.name.clone().into())
    }

    fn render_header(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let button = |id: &'static str, icon: Icon, label: &'static str| {
            reachable(div().id(id), theme.text)
                .size(px(BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .aria_label(label)
                .tooltip(tooltip(label))
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .child(icon.view(24.0, theme.text))
        };
        let header = div().h(px(HEADER)).flex_none().flex().items_center().px_2().border_b_1();
        let header = header.border_color(theme.outline);
        if let Some(people) = self.people.as_ref().filter(|_| self.shows_people) {
            let back = button("chat-back", Icon::Back, "Back");
            return header
                .gap_2()
                .child(back.on_click(cx.listener(|this, _, _, cx| this.show_people(false, cx))))
                .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).child(people.title.clone()));
        }
        let title = div().text_size(px(16.0)).font_weight(FontWeight::BOLD).child(self.title());
        let has_views = self.views.len() > 1;
        let views = self.is_choosing_view.then(|| {
            let entries = self.views.iter().enumerate().map(|(index, view)| {
                let about = view.description.clone().map(|about| {
                    div().text_size(px(12.0)).text_color(theme.text_secondary).child(SharedString::from(about))
                });
                menu_entry(index, "", view.is_current, theme)
                    .h_auto()
                    .py_2()
                    .w(px(300.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(14.0)).child(SharedString::from(view.name.clone())))
                            .children(about),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_view(index, cx)))
            });
            let this = cx.weak_entity();
            menu(entries.collect(), theme, window, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.is_choosing_view = false;
                    cx.notify();
                });
            })
        });
        let selector = div()
            .id("chat-views")
            .h(px(BUTTON))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(8.0))
            .child(title)
            .when(has_views, |selector| {
                selector
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .child(Icon::ExpandMore.view(20.0, theme.text))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.is_choosing_view = true;
                        cx.notify();
                    }))
            });
        let more = button("chat-more", Icon::More, "More options");
        let more = more.on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
            this.open_menu(event.position(), window, cx);
        }));
        // The window has a button of its own for that.
        let hide = (!self.is_popped).then(|| {
            let label = if self.is_replay() { "Hide chat replay" } else { "Hide chat" };
            button("hide-chat", Icon::Close, label).on_click(cx.listener(|this, _, _, cx| this.set_hidden(true, cx)))
        });
        header
            .justify_between()
            .child(div().relative().child(selector).children(views))
            .child(div().flex().child(more).children(hide))
    }

    fn render_banners(&self, theme: &Theme, on_open: &OnOpen, cx: &Context<Self>) -> Div {
        let this = cx.weak_entity();
        let tickers = (!self.shown.tickers.is_empty()).then(|| {
            self.shown.tickers.view(|id| {
                let (this, id) = (this.clone(), id.clone());
                div().id(id.clone()).on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let opened = &mut this.shown.tickers.opened;
                        *opened = if opened.as_ref() == Some(&id) { None } else { Some(id.clone()) };
                        cx.notify();
                    });
                })
            })
        });
        let pinned = self.shown.pinned.as_ref().map(|pinned| {
            div().id("pinned-message").w_full().cursor_pointer().child(pinned.view(theme, on_open)).on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some(pinned) = &mut this.shown.pinned {
                        pinned.is_open = !pinned.is_open;
                    }
                    cx.notify();
                }),
            )
        });
        let poll = self.shown.poll.as_ref().map(|poll| {
            div().id("chat-poll").w_full().cursor_pointer().child(poll.view(theme)).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(poll) = &mut this.shown.poll {
                        poll.is_open = !poll.is_open;
                    }
                    cx.notify();
                },
            ))
        });
        let part = |part: AnyElement| div().w_full().flex_none().border_b_1().border_color(theme.outline).child(part);
        // The messages need room too, also on a small window.
        let others = 2.0 * HEADER + if tickers.is_some() { TICKERS } else { 0.0 };
        let banners = div()
            .id("chat-banners")
            .w_full()
            .flex_none()
            .max_h(px((self.height - others) * MOST_FOR_BANNERS))
            .overflow_y_scroll()
            .children(poll.map(|poll| part(poll.into_any_element())))
            .children(pinned.map(|pinned| part(pinned.into_any_element())));
        let is_picking = self.composer.as_ref().is_some_and(|(composer, _)| composer.read(cx).is_picking);
        div()
            .w_full()
            .flex_none()
            .children(tickers.map(|tickers| part(tickers.into_any_element())))
            .when(!is_picking, |parts| parts.child(banners))
    }

    fn render_messages(&self, theme: &Theme, on_open: &OnOpen, cx: &Context<Self>) -> Div {
        let this = cx.weak_entity();
        let open = on_open.clone();
        let rows = move |index: usize, _: &mut Window, cx: &mut App| {
            let row = this.update(cx, |this, cx| {
                this.shown.rows.get(index).map(|row| {
                    let theme = cx.global::<Theme>();
                    let view = row.view(index, theme, &open);
                    let line = div().id(SharedString::from(row.item.id.clone())).w_full().child(view);
                    if !has_menu(&row.item) {
                        return line.into_any_element();
                    }
                    let item = row.item.clone();
                    line.group(ROW)
                        .relative()
                        .child(Self::render_more(&row.item, theme, cx))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_item_menu(&item, event.position, window, cx);
                            }),
                        )
                        .into_any_element()
                })
            });
            row.ok().flatten().unwrap_or_else(|| div().into_any_element())
        };
        let messages = self.shown.list.clone();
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
                .cursor_pointer()
                .child(row.view(usize::MAX - 1, theme, on_open))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.shown.tickers.opened = None;
                    cx.notify();
                }))
        });
        let is_loading = self.state == State::Loading;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .on_scroll(move |event, window, cx| {
                let scrolled = -messages.scroll_px_offset_for_scrollbar().y;
                hold_page(event, scrolled, messages.max_offset_for_scrollbar().y, window, cx);
            })
            .child(list(self.shown.list.clone(), rows).with_selectable_rows().size_full())
            .child(scrollbar(&Scroller::List(self.shown.list.clone())))
            .when(self.shown.is_held(), |area| area.child(self.render_down(theme, cx)))
            .children(opened)
            .children(self.reactions.view())
            .when(is_loading, |area| {
                let spinner = Icon::Spinner.view(32.0, theme.text_secondary).with_animation(
                    "chat-spinner",
                    Animation::new(Duration::from_millis(900)).repeat(),
                    |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
                );
                area.child(div().absolute().inset_0().flex().items_center().justify_center().child(spinner))
            })
    }

    fn render_down(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let button = div()
            .id("newest-messages")
            .occlude()
            .size(px(DOWN))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme.link)
            .shadow_md()
            .cursor_pointer()
            .hover(|style| style.opacity(0.9))
            .tooltip(tooltip("Go to the newest messages"))
            .child(Icon::Down.view(20.0, theme.background))
            .on_click(cx.listener(|this, _, _, cx| {
                let paint = this.paint(cx);
                this.shown.go_down(&paint);
                cx.notify();
            }));
        div().absolute().bottom_2().left_0().right_0().flex().justify_center().child(button)
    }

    fn render_note(text: impl Into<SharedString>, icon: Icon, button: Option<Stateful<Div>>, theme: &Theme) -> Div {
        div()
            .w_full()
            .min_h(px(HEADER))
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .text_color(theme.text_secondary)
            .child(icon.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().child(text.into()))
            .children(button)
    }

    fn render_footer(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let note = match &self.state {
            State::Over => Some(Self::render_note("The chat has ended.", Icon::Info, None, theme)),
            State::Lost(message) => {
                let again =
                    pill("retry-chat", theme).child("Try again").on_click(cx.listener(|this, _, _, cx| this.retry(cx)));
                Some(Self::render_note(message.clone(), Icon::Info, Some(again), theme))
            }
            State::Loading | State::Open => None,
        };
        let is_signed_in = self.line.as_ref().is_some_and(|line| line.who.is_some());
        let closed = || {
            let closed = self.closed.as_ref()?;
            let is_for_members =
                closed.icon.as_deref().is_some_and(|icon| icon.contains("SPONSORSHIPS") || icon.contains("MEMBERS"));
            let button = if !is_signed_in {
                Some(
                    strong("chat-sign-in", theme)
                        .child(word(Word::SignIn, cx))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatPanelEvent::SignIn))),
                )
            } else if is_for_members && self.channel_id.is_some() {
                Some(strong("chat-join", theme).child("Join").on_click(cx.listener(|this, _, _, cx| this.join(cx))))
            } else {
                None
            };
            let icon = if is_for_members { Icon::Memberships } else { Icon::Lock };
            Some(Self::render_note(closed.reason.clone(), icon, button, theme))
        };
        let composer = || Some(div().w_full().child(self.composer.as_ref()?.0.clone()));
        let input = note.or_else(composer).or_else(closed);
        let reconnecting = self.shown.reconnecting().filter(|_| self.state == State::Open);
        let reconnecting = reconnecting
            .map(|message| div().w_full().px_4().py_2().text_color(theme.text_secondary).child(message.to_owned()));
        if input.is_none() && reconnecting.is_none() {
            return None;
        }
        let footer = div().w_full().flex_none().border_t_1().border_color(theme.outline);
        Some(footer.children(reconnecting).children(input))
    }

    pub(super) fn on_open(&self, cx: &Context<Self>) -> OnOpen {
        let this = cx.weak_entity();
        Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(ChatPanelEvent::Open(target.clone())));
        })
    }

    pub fn total_height(&self) -> f32 {
        match (&self.offer, self.is_hidden) {
            (Some(ChatOffer::Open(_)), false) => self.height,
            _ => HEADER + 2.0,
        }
    }
}

impl Render for ChatPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.on_draw(window, cx);
        let theme = cx.global::<Theme>().clone();
        let frame = div()
            .size_full()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.outline)
            .overflow_hidden()
            .text_size(px(TEXT))
            .line_height(px(LINE))
            .text_color(theme.text);
        match &self.offer {
            None => return div().into_any_element(),
            Some(ChatOffer::Closed(reason)) => {
                let reason = Self::render_note(reason.clone(), Icon::Info, None, &theme).justify_center();
                return frame.child(reason).into_any_element();
            }
            Some(ChatOffer::Open(link)) if self.is_hidden => {
                let hover = theme.chip;
                let label = if link.is_replay { "Show chat replay" } else { "Show chat" };
                let show = div()
                    .id("show-chat")
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| this.set_hidden(false, cx)));
                return frame.child(show).into_any_element();
            }
            Some(ChatOffer::Open(_)) => {}
        }
        if let Some((composer, _)) = &self.composer {
            let width = self.width;
            composer.update(cx, |composer, _| composer.width = width);
        }
        let on_open = self.on_open(cx);
        let frame = frame
            .flex()
            .flex_col()
            .child(self.render_header(&theme, window, cx))
            .child(self.menu.clone())
            .child(self.confirm.clone());
        if let Some(people) = self.people.as_ref().filter(|_| self.shows_people) {
            return frame.child(self.render_people(people, &theme, cx)).into_any_element();
        }
        frame
            .child(self.render_banners(&theme, &on_open, cx))
            .child(self.render_messages(&theme, &on_open, cx))
            .children(self.render_footer(&theme, cx))
            .into_any_element()
    }
}
