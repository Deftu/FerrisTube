use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_innertube::{ChatItem, ChatTicker};
use gpui::prelude::*;
use gpui::{Div, FontWeight, ScrollHandle, SharedString, Stateful, div, px, relative};

use super::paint::Paint;
use super::row::{Row, avatar};
use crate::argb::{color, readable_on};
use crate::theme::black;

const MOST: usize = 50;
const HEIGHT: f32 = 32.0;
const AVATAR: f32 = 24.0;

// Super Chats and new members, in a row above the chat until their time is up.
#[derive(Default)]
pub struct Tickers {
    all: Vec<Ticker>,
    pub opened: Option<Arc<str>>,
    pub scroll: ScrollHandle,
}

struct Ticker {
    row: Row,
    // Nothing if it's the name of its author.
    text: Option<SharedString>,
    label: SharedString,
    avatar: Option<SharedString>,
    ends: Instant,
    length: f64,
    color: u32,
    end_color: u32,
    text_color: u32,
}

fn look(item: &Arc<ChatItem>, text: Option<&SharedString>, paint: &Paint) -> (SharedString, Option<SharedString>) {
    let shown = paint.disguise(item);
    let author = shown.author.as_ref();
    let (name, avatar) = author.map(|author| (author.name.clone(), author.avatar.clone())).unwrap_or_default();
    (text.cloned().unwrap_or_else(|| name.into()), avatar.map(Into::into))
}

impl Tickers {
    pub fn add(&mut self, ticker: ChatTicker, paint: &Paint) {
        let Ok(left) = Duration::try_from_secs_f64(ticker.left) else { return };
        self.all.retain(|other| other.row.item.id != ticker.item.id);
        let (item, text) = (Arc::new(ticker.item), ticker.label.map(SharedString::from));
        let (label, avatar) = look(&item, text.as_ref(), paint);
        self.all.insert(
            0,
            Ticker {
                text,
                label,
                avatar,
                ends: Instant::now() + left,
                length: ticker.length.max(ticker.left).max(1.0),
                color: ticker.color,
                end_color: ticker.end_color,
                // A sticker comes without one.
                text_color: if ticker.text_color == 0 { readable_on(ticker.color) } else { ticker.text_color },
                row: Row::of(item, paint),
            },
        );
        self.all.truncate(MOST);
    }

    pub fn repaint(&mut self, paint: &Paint) {
        for ticker in &mut self.all {
            (ticker.label, ticker.avatar) = look(&ticker.row.item, ticker.text.as_ref(), paint);
            ticker.row = Row::of(ticker.row.item.clone(), paint);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.opened = None;
    }

    pub fn remove(&mut self, id: &str) {
        self.all.retain(|ticker| *ticker.row.item.id != *id);
    }

    pub fn remove_author(&mut self, channel_id: &str) {
        self.all.retain(|ticker| {
            let author = ticker.row.item.author.as_ref();
            author.and_then(|author| author.channel_id.as_deref()) != Some(channel_id)
        });
    }

    pub fn pass(&mut self) {
        let now = Instant::now();
        self.all.retain(|ticker| ticker.ends > now);
        if self.opened().is_none() {
            self.opened = None;
        }
    }

    pub fn opened(&self) -> Option<&Row> {
        let opened = self.opened.as_ref()?;
        self.all.iter().map(|ticker| &ticker.row).find(|row| row.item.id == *opened)
    }

    pub fn view(&self, on_open: impl Fn(&Arc<str>) -> Stateful<Div>) -> Stateful<Div> {
        let now = Instant::now();
        let chips = self.all.iter().map(|ticker| {
            let left = ticker.ends.saturating_duration_since(now).as_secs_f64() / ticker.length;
            on_open(&ticker.row.item.id)
                .relative()
                .flex_none()
                .h(px(HEIGHT))
                .pl_1()
                .pr_3()
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .cursor_pointer()
                .bg(color(ticker.end_color))
                .text_color(color(ticker.text_color))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(relative(left.clamp(0.0, 1.0) as f32))
                        .min_w(px(HEIGHT))
                        .rounded_full()
                        .bg(color(ticker.color)),
                )
                .child(avatar(ticker.avatar.clone(), AVATAR, black(0.2)))
                .child(div().relative().whitespace_nowrap().child(ticker.label.clone()))
        });
        div()
            .id("chat-tickers")
            .w_full()
            .flex_none()
            .flex()
            .gap_2()
            .px_4()
            .py_2()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .children(chips)
    }
}
