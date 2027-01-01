use anyhow::Result;
use ferristube_backend::{Word, word};
use ferristube_innertube::{Card, SearchResults};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, ScrollHandle, SharedString, Task, Window, div, px,
};

use crate::backend::Backend;
use crate::buttons::pill;
use crate::cards::{VideoCard, spinner};
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::icons::Icon;
use crate::motion::Presence;
use crate::streamer::channel_label;
use crate::text_input::TextInput;
use crate::theme::Theme;

const WIDTH: f32 = 640.0;
const LIST: f32 = 400.0;
const PICTURE: f32 = 120.0;
const MOST: usize = 20;

// Searches for videos to put into a playlist.
pub struct AddVideos {
    presence: Presence,
    field: Entity<TextInput>,
    found: Vec<Found>,
    status: Status,
    load: Option<Task<()>>,
    scroll: ScrollHandle,
    close: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
}

struct Found {
    video: VideoCard,
    is_added: bool,
    button: FocusHandle,
}

#[derive(PartialEq, Eq)]
enum Status {
    Asking,
    Loading,
    Ready,
    Failed,
}

pub enum AddEvent {
    Add { video_id: String, title: SharedString },
    Closed,
}

impl EventEmitter<AddEvent> for AddVideos {}

impl AddVideos {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            field: cx.new(|cx| TextInput::new("Search YouTube, or paste a link", cx)),
            found: Vec::new(),
            status: Status::Asking,
            load: None,
            scroll: ScrollHandle::new(),
            close: cx.focus_handle(),
            back: None,
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset();
        self.field.update(cx, |field, cx| field.set_text(String::new(), cx));
        self.back = window.focused(cx);
        self.presence.set(true);
        window.focus(&self.field.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // For when another playlist opens.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.load = None;
        self.presence.set(false);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(cx);
        cx.emit(AddEvent::Closed);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
    }

    fn reset(&mut self) {
        self.found.clear();
        self.status = Status::Asking;
        self.load = None;
        self.scroll = ScrollHandle::new();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.field.read(cx).text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.reset();
        self.status = Status::Loading;
        let backend = cx.global::<Backend>();
        let youtube = backend.youtube.clone();
        let found = backend.run(async move { youtube.search(&query, None).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| this.receive(found, cx));
        }));
        cx.notify();
    }

    fn receive(&mut self, found: Result<SearchResults>, cx: &mut Context<Self>) {
        self.load = None;
        match found {
            Ok(results) => {
                let cards = results.sections.into_iter().flat_map(|section| section.cards);
                let videos = cards.filter_map(|card| if let Card::Video(video) = card { Some(video) } else { None });
                let found = videos.take(MOST).map(|video| Found {
                    // Whoever searches sees them, and searches only find what everyone can see.
                    video: VideoCard::public(video),
                    is_added: false,
                    button: cx.focus_handle(),
                });
                self.found = found.collect();
                self.status = Status::Ready;
            }
            Err(error) => {
                log::warn!("the search for videos to add: {error:#}");
                self.status = Status::Failed;
            }
        }
        cx.notify();
    }

    fn add(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(found) = self.found.get_mut(index).filter(|found| !found.is_added) else { return };
        found.is_added = true;
        let video = &found.video;
        cx.emit(AddEvent::Add { video_id: video.video_id.to_string(), title: video.title.clone() });
        cx.notify();
    }

    // It isn't in the playlist after all.
    pub fn take_back(&mut self, video_id: &str, cx: &mut Context<Self>) {
        for found in self.found.iter_mut().filter(|found| found.video.video_id == video_id) {
            found.is_added = false;
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.field.focus_handle(cx);
        let buttons = self.found.iter().map(|found| &found.button);
        let stops: Vec<_> = [&field].into_iter().chain(buttons).chain([&self.close]).collect();
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {
                if let Some(index) = self.found.iter().position(|found| found.button.is_focused(window)) {
                    self.scroll.scroll_to_item(index);
                }
            }
            None if event.keystroke.key == "enter" && field.is_focused(window) => self.search(cx),
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_field(&self, window: &Window, theme: &Theme, cx: &Context<Self>) -> Div {
        let focus = self.field.focus_handle(cx);
        let border = if focus.is_focused(window) { theme.link } else { theme.outline };
        div()
            .mt_4()
            .h(px(40.0))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .rounded_full()
            .border_1()
            .border_color(border)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.field.clone()))
    }

    fn render_found(&self, index: usize, found: &Found, theme: &Theme, cx: &Context<Self>) -> Div {
        let video = &found.video;
        let (title, picture) = video.look(cx);
        let channel = video.channel.as_ref().map(|channel| channel_label(channel, video.channel_id.as_ref(), cx));
        let label: SharedString = if found.is_added { word(Word::Added, cx) } else { "Add".into() };
        let button = pill(("add-video", index), theme)
            .track_focus(&found.button)
            .aria_label(format!("{label}: {title}"))
            .when(found.is_added, |button| button.child(Icon::Check.view(20.0, theme.text)))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.add(index, cx)));
        let text = div()
            .flex_1()
            .min_w_0()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(theme.text_secondary)
            .child(
                div()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(title),
            )
            .children(channel.map(|channel| div().truncate().child(channel)));
        div()
            .flex()
            .items_center()
            .gap_3()
            .py_1()
            .child(video.thumbnail.view_of(picture, PICTURE, PICTURE * 9.0 / 16.0, theme))
            .child(text)
            .child(div().flex_none().child(button))
    }

    fn render_results(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let middle = || div().h(px(120.0)).flex().items_center().justify_center().text_color(theme.text_secondary);
        match self.status {
            Status::Asking => middle().child("Type something and press Enter.").into_any_element(),
            Status::Loading => middle().child(spinner(theme)).into_any_element(),
            Status::Failed => middle().child("The search didn't work. Press Enter to try again.").into_any_element(),
            Status::Ready if self.found.is_empty() => middle().child("No videos found.").into_any_element(),
            Status::Ready => div()
                .id("found-videos")
                .mt_3()
                .max_h(px(LIST))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(self.found.iter().enumerate().map(|(at, found)| self.render_found(at, found, theme, cx)))
                .into_any_element(),
        }
    }
}

impl Render for AddVideos {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let close = dialog_button("close-add-videos", "Done", theme)
            .track_focus(&self.close)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let body = div().child(self.render_field(window, theme, cx)).child(self.render_results(theme, cx));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: "Add videos".into(),
            body: body.into_any_element(),
            buttons: vec![close],
        };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
