mod bar;
mod channels;
mod cleaner;
mod history;
mod keys;
mod kind;
mod list_name;
mod menu;
mod question;
mod receipt;
mod store;
mod table;
mod uploads;
mod videos;
mod work;

use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, FontWeight, Role, Subscription, Window, div, px};

use self::channels::Channels;
use self::cleaner::Cleaner;
use self::kind::Kind;
pub use self::list_name::{ListName, grouped};
pub use self::store::{read as read_file, write as write_file};
use self::videos::Videos;
use self::work::estimate;
use crate::autoscroll::Scroller;
use crate::feed_view::list_width;
use crate::form::focusable;
use crate::navigation::{PageEvent, Place};
use crate::theme::Theme;

const TABS: f32 = 48.0;

// Between two channels.
pub const SUBSCRIPTION_PAUSE: Duration = Channels::PAUSE;

// How long it takes to change this many, if that's worth saying.
pub fn subscription_time(count: usize) -> Option<String> {
    estimate::<Channels>(count)
}

pub struct CleanupPage {
    list: ListName,
    videos: Entity<Cleaner<Videos>>,
    channels: Entity<Cleaner<Channels>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEvent> for CleanupPage {}

impl CleanupPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        keys::bind(cx);
        let (videos, channels) = (cx.new(Cleaner::new), cx.new(Cleaner::new));
        let subscriptions = [
            cx.subscribe(&videos, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&channels, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
        ];
        Self { list: ListName::WatchLater, videos, channels, _subscriptions: subscriptions }
    }

    pub fn open(&mut self, list: ListName, cx: &mut Context<Self>) {
        self.list = list;
        match list {
            ListName::WatchLater => self.videos.update(cx, Cleaner::open),
            ListName::Subscriptions => self.channels.update(cx, Cleaner::open),
        }
        cx.notify();
    }

    // Not while it changes something.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        match self.list {
            ListName::WatchLater => self.videos.update(cx, Cleaner::load_anew),
            ListName::Subscriptions => self.channels.update(cx, Cleaner::load_anew),
        }
    }

    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.videos.update(cx, Cleaner::forget);
        self.channels.update(cx, Cleaner::forget);
    }

    pub fn title(&self) -> &'static str {
        "Clean up"
    }

    pub fn scroller(&self, cx: &App) -> Scroller {
        match self.list {
            ListName::WatchLater => self.videos.read(cx).scroller(),
            ListName::Subscriptions => self.channels.read(cx).scroller(),
        }
    }
}

impl Render for CleanupPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let tab = |list: ListName| {
            let is_selected = list == self.list;
            let (hover, line) = (theme.text, theme.text_secondary);
            focusable(list.title(), theme)
                .role(Role::Tab)
                .aria_selected(is_selected)
                .group("tab")
                .relative()
                .h(px(TABS))
                .flex()
                .items_center()
                .when(!is_selected, |tab| tab.text_color(theme.text_secondary))
                .hover(move |style| style.text_color(hover))
                .child(list.title())
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(2.0))
                        .when(is_selected, |underline| underline.bg(theme.text))
                        .when(!is_selected, |underline| underline.group_hover("tab", move |style| style.bg(line))),
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Place::Cleanup(list)))))
        };
        let width = px(list_width(window, cx));
        let title = div().text_size(px(24.0)).line_height(px(32.0)).font_weight(FontWeight::BOLD).child("Clean up");
        let tabs = div().flex().gap_6().text_size(px(16.0)).font_weight(FontWeight::MEDIUM);
        let tabs = tabs.children([ListName::WatchLater, ListName::Subscriptions].map(tab));
        let header = div().flex_none().w_full().pt_5().border_b_1().border_color(theme.outline);
        let page = div().size_full().flex().flex_col().text_size(px(14.0)).line_height(px(20.0));
        let page = page.child(header.child(div().w(width).mx_auto().child(title).child(tabs)));
        let list = div().flex_1().min_h_0();
        page.child(match self.list {
            ListName::WatchLater => list.child(self.videos.clone()),
            ListName::Subscriptions => list.child(self.channels.clone()),
        })
    }
}
