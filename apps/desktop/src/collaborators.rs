use std::cell::Cell;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{ChannelBell, Collaborator};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, ElementId, Empty, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, ImageSource,
    KeyDownEvent, MouseButton, MouseDownEvent, ScrollHandle, SharedString, Stateful, Subscription, Window, div, point,
    px,
};

use crate::cards::{avatar, hides_counts};
use crate::context_menu::ContextMenu;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::extensions::hides;
use crate::form::focusable;
use crate::icons::Icon;
use crate::images::picture;
use crate::motion::Presence;
use crate::navigation::{PageEvent, Place};
use crate::streamer::{channel_label, is_hidden_channel};
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};
use crate::theme::Theme;

const WIDTH: f32 = 480.0;
const ROW: f32 = 64.0;
const PICTURE: f32 = 48.0;
// Of two pictures that share the place of one.
const SMALL: f32 = 0.65;
const RING: f32 = 2.0;

// The channels that made a video together.
pub struct Collaborators(Vec<Member>);

struct Member {
    id: SharedString,
    name: SharedString,
    avatar: Option<ImageSource>,
    details: Option<SharedString>,
    is_verified: bool,
    // Nothing if it isn't known, and can't be changed here.
    is_subscribed: Cell<Option<bool>>,
}

impl Collaborators {
    // Nothing for a video by one channel.
    pub fn new(found: Vec<Collaborator>) -> Option<Rc<Self>> {
        let members = found.into_iter().map(|found| Member {
            id: found.id.into(),
            name: found.name.into(),
            avatar: found.avatar.map(picture),
            details: found.details.map(Into::into),
            is_verified: found.is_verified,
            is_subscribed: Cell::new(found.is_subscribed),
        });
        let members: Vec<_> = members.collect();
        (members.len() > 1).then(|| Rc::new(Self(members)))
    }

    pub fn has_subscribed_to_all(&self) -> bool {
        self.0.iter().all(|member| member.is_subscribed.get() == Some(true))
    }

    pub fn show_subscription(&self, channel: &str, is_subscribed: bool) {
        self.0
            .iter()
            .filter(|member| member.id == channel)
            .for_each(|member| member.is_subscribed.set(Some(is_subscribed)));
    }

    // Two of the pictures, one lying on the other.
    pub fn pictures(&self, size: f32, theme: &Theme, cx: &App) -> Div {
        let small = (size * SMALL).round();
        let photo = |member: &Member| member.avatar.clone().filter(|_| !is_hidden_channel(Some(&member.id), cx));
        let picture = |member: &Member| avatar(photo(member).as_ref(), small, theme);
        let first = self.0.first().map(|member| div().absolute().top_0().left_0().child(picture(member)));
        let second = self.0.get(1).map(|member| {
            let ring = div().absolute().bottom(px(-RING)).right(px(-RING)).p(px(RING)).rounded_full();
            ring.bg(theme.page()).child(picture(member))
        });
        div().relative().flex_none().size(px(size)).children(first).children(second)
    }
}

// Opens the window with all of them.
pub fn opens_collaborators<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    collaborators: &Rc<Collaborators>,
    cx: &Context<T>,
) -> Stateful<Div> {
    let collaborators = collaborators.clone();
    div().id(id).cursor_pointer().on_click(cx.listener(move |_, _, _, cx| {
        cx.stop_propagation();
        cx.emit(PageEvent::Collaborators(collaborators.clone()));
    }))
}

pub struct CollaboratorsDialog {
    presence: Presence,
    shown: Option<Rc<Collaborators>>,
    rows: Vec<Row>,
    scroll: ScrollHandle,
    close: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    wants_focus: bool,
}

struct Row {
    name: FocusHandle,
    subscribe: Option<(Entity<SubscribeButton>, Subscription)>,
}

// One of the channels was subscribed to, or the other way round.
pub struct SubscriptionChanged {
    pub channel: SharedString,
    pub is_subscribed: bool,
}

impl EventEmitter<PageEvent> for CollaboratorsDialog {}
impl EventEmitter<SubscriptionChanged> for CollaboratorsDialog {}

impl CollaboratorsDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            shown: None,
            rows: Vec::new(),
            scroll: ScrollHandle::new(),
            close: cx.focus_handle(),
            back: None,
            wants_focus: false,
        }
    }

    pub fn open(&mut self, collaborators: Rc<Collaborators>, cx: &mut Context<Self>) {
        self.rows = collaborators.0.iter().map(|member| Self::row(member, cx)).collect();
        self.shown = Some(collaborators);
        self.scroll = ScrollHandle::new();
        self.presence.set(true);
        self.wants_focus = true;
        cx.notify();
    }

    fn row(member: &Member, cx: &mut Context<Self>) -> Row {
        let name = cx.focus_handle();
        let Some(is_subscribed) = member.is_subscribed.get() else { return Row { name, subscribe: None } };
        let subscribe = cx.new(SubscribeButton::new);
        subscribe.update(cx, |button, cx| {
            // YouTube doesn't send the choices for the bell here.
            let bell = ChannelBell::default();
            button.set(member.id.clone(), member.name.clone(), is_subscribed, bell, cx);
        });
        let events = cx.subscribe(&subscribe, |this, _, event, cx| match event {
            SubscribeEvent::Page(event) => cx.emit(event.clone()),
            SubscribeEvent::Changed { channel, is_subscribed } => {
                if let Some(shown) = &this.shown {
                    shown.show_subscription(channel, *is_subscribed);
                }
                cx.emit(SubscriptionChanged { channel: channel.clone(), is_subscribed: *is_subscribed });
            }
        });
        Row { name, subscribe: Some((subscribe, events)) }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.wants_focus = false;
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn go(&mut self, channel: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(PageEvent::Go(Place::channel(channel)));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let button = |row: &Row| row.subscribe.as_ref().map(|(button, _)| button.focus_handle(cx));
        let buttons: Vec<_> = self.rows.iter().map(button).collect();
        let rows = self.rows.iter().zip(&buttons).enumerate();
        let stops = rows.flat_map(|(index, (row, button))| {
            [Some(&row.name), button.as_ref()].into_iter().flatten().map(move |stop| (index, stop))
        });
        let (places, stops): (Vec<_>, Vec<_>) = stops.chain([(self.rows.len(), &self.close)]).unzip();
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {
                let place = stops.iter().position(|stop| stop.is_focused(window)).and_then(|stop| places.get(stop));
                if let Some(&row) = place {
                    let top = px(row as f32 * ROW).min(self.scroll.max_offset().y);
                    self.scroll.set_offset(point(px(0.0), -top));
                }
            }
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_row(&self, index: usize, member: &Member, row: &Row, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_hidden = is_hidden_channel(Some(&member.id), cx);
        let photo = member.avatar.as_ref().filter(|_| !is_hidden);
        let picture = (!hides(Part::ChannelPictures, cx)).then(|| avatar(photo, PICTURE, theme));
        let details = member.details.clone().filter(|_| !hides_counts(cx) && !is_hidden);
        let name = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .text_size(px(16.0))
            .line_height(px(22.0))
            .font_weight(FontWeight::MEDIUM)
            .child(div().truncate().child(channel_label(&member.name, Some(&member.id), cx)))
            .when(member.is_verified, |name| name.child(Icon::Verified.view(12.0, theme.text_secondary)));
        let details = details.map(|details| {
            div().truncate().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(details)
        });
        let (id, asked) = (member.id.clone(), member.id.clone());
        let link = focusable(("collaborator", index), theme)
            .track_focus(&row.name)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .children(picture)
            .child(div().flex_1().min_w_0().child(name).children(details))
            .on_click(cx.listener(move |this, _, window, cx| this.go(&id, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Menu(ContextMenu::channel(event.position, &asked)));
                }),
            );
        div()
            .flex_none()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap_3()
            .child(
                link.when(row.subscribe.is_none(), |link| link.child(Icon::Forward.view(24.0, theme.text_secondary))),
            )
            .children(row.subscribe.as_ref().map(|(button, _)| button.clone()))
    }
}

impl Render for CollaboratorsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((look, shown)) = self.presence.look(cx).zip(self.shown.clone()) else {
            return Empty.into_any_element();
        };
        if self.wants_focus {
            self.wants_focus = false;
            self.back = window.focused(cx);
            cx.defer_in(window, |this, window, cx| {
                let first = this.rows.first().map_or(&this.close, |row| &row.name).clone();
                window.focus(&first, cx);
            });
        }
        let theme = cx.global::<Theme>();
        let rows = shown.0.iter().zip(&self.rows).enumerate();
        let rows = rows.map(|(index, (member, row))| self.render_row(index, member, row, theme, cx));
        let close = dialog_button("close-collaborators", word(Word::Close, cx), theme)
            .track_focus(&self.close)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: word(Word::Collaborators, cx),
            body: div().pt_3().flex().flex_col().children(rows).into_any_element(),
            buttons: vec![close],
        };
        let this = cx.weak_entity();
        let dialog =
            dialog.view_scrolled(Some(&self.scroll), theme, window, move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.close(window, cx));
            });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
