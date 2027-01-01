use anyhow::Result;
use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    App, ClipboardItem, Context, Direction, Div, Empty, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseButton, Role, ScrollHandle, SharedString, Stateful, Subscription, Task, Toggled, Window, div,
    point, px,
};
use url::Url;

use crate::backend::Backend;
use crate::browser::open_in_browser;
use crate::buttons::pill;
use crate::clean_link::clean_link;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::PageEvent;
use crate::player::clock;
use crate::settings::Settings;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const WIDTH: f32 = 560.0;
const TIME_WIDTH: f32 = 96.0;
const SITE: &str = "https://www.youtube.com";

// Where else the link can go. Each opens in the browser, or in the program for mail.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    // The code for a website, in place of the link.
    Embed,
    WhatsApp,
    Facebook,
    X,
    Reddit,
    Email,
}

const WAYS: [(Way, &str); 6] = [
    (Way::Embed, "Embed"),
    (Way::WhatsApp, "WhatsApp"),
    (Way::Facebook, "Facebook"),
    (Way::X, "X"),
    (Way::Reddit, "Reddit"),
    (Way::Email, "Email"),
];

impl Way {
    fn address(self, link: &str) -> Option<String> {
        let (page, name) = match self {
            Self::Embed => return None,
            Self::WhatsApp => ("https://api.whatsapp.com/send/", "text"),
            Self::Facebook => ("https://www.facebook.com/sharer/sharer.php", "u"),
            Self::X => ("https://x.com/intent/post", "url"),
            Self::Reddit => ("https://www.reddit.com/submit", "url"),
            Self::Email => ("mailto:", "body"),
        };
        Url::parse_with_params(page, [(name, link)]).ok().map(Into::into)
    }
}

// The link to a video, which can start at a chosen time, or to something else.
pub struct ShareDialog {
    presence: Presence,
    link: String,
    // The page of the player on other websites, if it has one.
    embed: Option<String>,
    is_embedding: bool,
    // What the box shows, with the time.
    shown: SharedString,
    // Nothing for a video without an end.
    duration: Option<f64>,
    starts_late: bool,
    time: Entity<TextInput>,
    load: Option<Task<()>>,
    scroll: ScrollHandle,
    toggle: FocusHandle,
    copy: FocusHandle,
    ways: [FocusHandle; WAYS.len()],
    close: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    _edits: Subscription,
}

#[derive(Clone)]
pub struct Shared {
    link: String,
    embed: Option<String>,
    // What YouTube wants to see for a link of its own.
    code: Option<String>,
    // In seconds, with the length of the video.
    position: Option<(f64, f64)>,
}

impl Shared {
    pub fn video(id: &str, code: Option<String>, position: Option<(f64, f64)>) -> Self {
        Self { link: format!("https://youtu.be/{id}"), embed: Some(format!("{SITE}/embed/{id}")), code, position }
    }

    pub fn short(id: &str) -> Self {
        Self { link: format!("https://youtube.com/shorts/{id}"), ..Self::video(id, None, None) }
    }

    pub fn playlist(id: &str) -> Self {
        let embed = Some(format!("{SITE}/embed/videoseries?list={id}"));
        Self { embed, ..Self::link(format!("{SITE}/playlist?list={id}")) }
    }

    pub fn link(link: String) -> Self {
        Self { link, embed: None, code: None, position: None }
    }
}

impl EventEmitter<PageEvent> for ShareDialog {}

impl ShareDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let time = cx.new(|cx| TextInput::new("0:00", cx));
        let edits = cx.subscribe(&time, |this, _, _: &Edited, cx| this.on_edited(cx));
        Self {
            presence: Presence::hidden(),
            link: String::new(),
            embed: None,
            is_embedding: false,
            shown: SharedString::default(),
            duration: None,
            starts_late: false,
            time,
            load: None,
            scroll: ScrollHandle::new(),
            toggle: cx.focus_handle(),
            copy: cx.focus_handle(),
            ways: WAYS.map(|_| cx.focus_handle()),
            close: cx.focus_handle(),
            back: None,
            _edits: edits,
        }
    }

    pub fn open(&mut self, shared: Shared, window: &mut Window, cx: &mut Context<Self>) {
        self.link = shared.link;
        self.embed = shared.embed;
        self.is_embedding = false;
        self.duration = shared.position.map(|(_, duration)| duration);
        self.starts_late = false;
        let position = shared.position.map_or(0.0, |(position, _)| position);
        self.time.update(cx, |time, cx| time.set_text(clock(position), cx));
        // YouTube's own link only differs in the code that tells it who shared it.
        self.load = shared.code.filter(|_| !cx.global::<Settings>().clean_links).map(|code| Self::load(code, cx));
        self.back = window.focused(cx);
        self.presence.set(true);
        window.focus(&self.copy, cx);
        self.update_link(cx);
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    fn load(code: String, cx: &Context<Self>) -> Task<()> {
        let backend = cx.global::<Backend>();
        let youtube = backend.youtube.clone();
        let link = backend.run(async move { youtube.share_link(&code).await });
        cx.spawn(async move |this, cx| {
            let link: Result<String> = link.await;
            let _ = this.update(cx, |this, cx| {
                match link {
                    Ok(link) => this.link = link,
                    Err(error) => log::warn!("YouTube sent no link to share: {error:#}"),
                }
                this.load = None;
                this.update_link(cx);
            });
        })
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.load = None;
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    // Typing a time says enough.
    fn on_edited(&mut self, cx: &mut Context<Self>) {
        self.starts_late = !self.time.read(cx).text().trim().is_empty();
        self.update_link(cx);
    }

    fn start(&self, cx: &App) -> Option<u64> {
        let start = read_time(self.time.read(cx).text())?;
        self.duration.is_some_and(|duration| (start as f64) < duration).then_some(start)
    }

    fn is_time_wrong(&self, cx: &App) -> bool {
        self.starts_late && self.start(cx).is_none()
    }

    fn update_link(&mut self, cx: &mut Context<Self>) {
        self.shown = match self.embed.as_ref().filter(|_| self.is_embedding) {
            Some(page) => self.embed_code(page, cx).into(),
            None => self.whole_link(cx).into(),
        };
        cx.notify();
    }

    // Like the one that the website shows.
    fn embed_code(&self, page: &str, cx: &App) -> String {
        let start = self.start(cx).filter(|_| self.starts_late);
        let start = start.map(|start| format!("?start={start}")).unwrap_or_default();
        format!(
            "<iframe width=\"560\" height=\"315\" src=\"{page}{start}\" title=\"YouTube video player\" \
             frameborder=\"0\" allow=\"accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; \
             picture-in-picture; web-share\" referrerpolicy=\"strict-origin-when-cross-origin\" \
             allowfullscreen></iframe>"
        )
    }

    fn whole_link(&self, cx: &App) -> String {
        let link = if cx.global::<Settings>().clean_links { clean_link(&self.link) } else { self.link.as_str().into() };
        match self.start(cx).filter(|_| self.starts_late) {
            Some(start) => {
                let joint = if link.contains('?') { '&' } else { '?' };
                format!("{link}{joint}t={start}")
            }
            None => link.into_owned(),
        }
    }

    fn offers(&self, way: Way) -> bool {
        way != Way::Embed || self.embed.is_some()
    }

    fn take(&mut self, way: Way, cx: &mut Context<Self>) {
        match way.address(&self.whole_link(cx)) {
            None => {
                self.is_embedding = !self.is_embedding;
                self.update_link(cx);
            }
            Some(address) if way == Way::Email => cx.open_url(&address),
            Some(address) => open_in_browser(&address, cx),
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.shown.to_string()));
        let notice = if self.is_embedding { "Code copied to clipboard" } else { "Link copied to clipboard" };
        cx.emit(PageEvent::Notice(notice.into()));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let time = self.time.focus_handle(cx);
        let can_start = self.duration.is_some();
        let ways = WAYS.iter().zip(&self.ways).filter(|((way, _), _)| self.offers(*way)).map(|(_, focus)| focus);
        let stops: Vec<_> = [&self.copy]
            .into_iter()
            .chain(ways)
            .chain([&self.toggle, &time].into_iter().filter(|_| can_start))
            .chain([&self.close])
            .collect();
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {
                if self.copy.is_focused(window) {
                    self.scroll.set_offset(point(px(0.0), px(0.0)));
                } else {
                    self.scroll.scroll_to_bottom();
                }
            }
            None if event.keystroke.key == "enter" && time.is_focused(window) => {
                if !self.is_time_wrong(cx) {
                    self.copy(cx);
                }
            }
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_link(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (text, back) = (theme.inverse_text, theme.inverse);
        div()
            .mt_4()
            .pl_4()
            .pr_2()
            .min_h(px(56.0))
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.outline)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .map(|text| match self.is_embedding {
                        true => text.direction(Direction::LeftToRight).line_clamp(4),
                        false => text.truncate(),
                    })
                    .child(self.shown.clone()),
            )
            .child(
                focusable("copy-link", theme)
                    .track_focus(&self.copy)
                    .h(px(36.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .font_weight(FontWeight::MEDIUM)
                    .bg(back)
                    .text_color(text)
                    .child("Copy")
                    .hover(move |style| style.bg(back).opacity(0.85))
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            )
    }

    fn render_ways(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let ways = WAYS.iter().zip(&self.ways).filter(|((way, _), _)| self.offers(*way));
        let ways = ways.map(|((way, label), focus)| {
            let (way, is_embed) = (*way, *way == Way::Embed);
            let is_on = is_embed && self.is_embedding;
            let hint = if way == Way::Email { "opens your mail program" } else { "opens in browser" };
            pill(*label, theme)
                .track_focus(focus)
                .when(is_on, |button| button.bg(theme.inverse).text_color(theme.inverse_text))
                .when(is_embed, |button| button.aria_toggled(if is_on { Toggled::True } else { Toggled::False }))
                .when(!is_embed, |button| {
                    let hint = SharedString::from(format!("{label} ({hint})"));
                    button.aria_label(hint.clone()).tooltip(tooltip(hint))
                })
                .child(*label)
                .on_click(cx.listener(move |this, _, _, cx| this.take(way, cx)))
        });
        div().pt_4().flex().flex_wrap().gap_2().children(ways)
    }

    fn render_start(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let is_on = self.starts_late;
        let hover = theme.chip;
        let tick = div().size(px(18.0)).flex_none().rounded(px(2.0)).map(|tick| match is_on {
            true => tick.bg(theme.inverse).child(Icon::Check.view(18.0, theme.inverse_text)),
            false => tick.border_2().border_color(theme.text_secondary),
        });
        let toggle: Stateful<Div> = focusable("start-at", theme)
            .track_focus(&self.toggle)
            .role(Role::CheckBox)
            .aria_label("Start at")
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .h(px(40.0))
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .hover(move |style| style.bg(hover))
            .child(tick)
            .child("Start at")
            .on_click(cx.listener(|this, _, _, cx| {
                this.starts_late = !this.starts_late;
                this.update_link(cx);
            }));
        let focus = self.time.focus_handle(cx);
        let border = match focus.is_focused(window) {
            true => theme.link,
            false => theme.outline,
        };
        let field = div()
            .w(px(TIME_WIDTH))
            .h(px(36.0))
            .px_3()
            .flex()
            .items_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(border)
            .when(!is_on, |field| field.text_color(theme.text_secondary))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(div().flex_1().min_w_0().h_full().child(self.time.clone()));
        let end = self.duration.map(clock).unwrap_or_default();
        div().pt_3().flex().flex_wrap().items_center().gap_2().child(toggle).child(field).when(
            self.is_time_wrong(cx),
            |row| {
                let hint = format!("Type a time before {end}.");
                row.child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(hint))
            },
        )
    }
}

impl Render for ShareDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let start = self.duration.is_some().then(|| self.render_start(theme, window, cx));
        let close = dialog_button("close-share", word(Word::Close, cx), theme)
            .track_focus(&self.close)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: word(Word::Share, cx),
            body: div()
                .child(self.render_link(theme, cx))
                .child(self.render_ways(theme, cx))
                .children(start)
                .into_any_element(),
            buttons: vec![close],
        };
        let this = cx.weak_entity();
        let dialog = dialog.view_scrolled(Some(&self.scroll), theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

// "83", "1:23" and "0:01:23" are the same.
fn read_time(text: &str) -> Option<u64> {
    let mut seconds = 0_u64;
    let parts = text.trim().split(':');
    if parts.clone().count() > 3 {
        return None;
    }
    for part in parts {
        let part = part.trim();
        if part.is_empty() || !part.bytes().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        seconds = seconds.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    Some(seconds)
}
