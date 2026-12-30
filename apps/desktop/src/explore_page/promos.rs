use std::time::Duration;

use ferristube_innertube::Promo;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, EventEmitter, FontWeight, ImageSource, Img, MouseButton, MouseDownEvent, ObjectFit,
    SharedString, Stateful, Task, Window, black, div, img, linear_color_stop, linear_gradient, px, rgb,
};

use crate::card_details::DOT;
use crate::cards::{Thumbnail, avatar, hides_counts};
use crate::context_menu::ContextMenu;
use crate::feed_view::MARGIN;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::guide::page_width;
use crate::motion::{APPEAR, Transition};
use crate::navigation::{PageEvent, Place};
use crate::strip::Strip;
use crate::theme::{BRAND, Theme, white};

const FADE: Duration = Duration::from_millis(250);
const LARGE_FROM: f32 = 792.0;
const LEAD_HEIGHT: f32 = 460.0;
const BOX_HEIGHT: f32 = 490.0;
const SMALL_HEIGHT: f32 = 380.0;
const MAX_TEXT: f32 = 800.0;
const THUMBNAIL_ASPECT: f32 = 16.0 / 9.0;
const THUMBNAIL_GAP: f32 = 8.0;
// From the bottom of a thumbnail to that of the line under it.
const MARK: f32 = 4.0;
const ARROW: f32 = 40.0;

// The videos at the top of a page, one at a time. It goes through them once, or until someone picks one.
pub struct Promos {
    promos: Vec<View>,
    // Across the whole page, or a box in it.
    is_lead: bool,
    shown: usize,
    before: Option<usize>,
    change: Transition,
    turns_left: usize,
    is_hovered: bool,
    turn: Option<Task<()>>,
    strip: Strip,
}

struct View {
    video_id: SharedString,
    title: SharedString,
    details: Option<SharedString>,
    details_without_views: Option<SharedString>,
    picture: Thumbnail,
    thumbnail: Thumbnail,
    channel: Option<SharedString>,
    channel_avatar: Option<ImageSource>,
    badge: Option<SharedString>,
    button: Option<SharedString>,
    time: Duration,
}

impl EventEmitter<PageEvent> for Promos {}

impl From<Promo> for View {
    fn from(promo: Promo) -> Self {
        let parts: Vec<_> = promo.details.iter().flat_map(|details| details.split(DOT)).collect();
        let details_without_views = match parts[..] {
            [channel, _, date] => Some(format!("{channel}{DOT}{date}").into()),
            _ => None,
        };
        Self {
            video_id: promo.video_id.into(),
            title: promo.title.split_whitespace().collect::<Vec<_>>().join(" ").into(),
            details: promo.details.map(Into::into),
            details_without_views,
            picture: Thumbnail::of(promo.picture.map(Into::into)),
            thumbnail: Thumbnail::of(promo.thumbnail.map(Into::into)),
            channel: promo.channel.map(Into::into),
            channel_avatar: promo.channel_avatar.map(Into::into),
            badge: promo.badge.map(Into::into),
            button: promo.button.map(Into::into),
            time: promo.time,
        }
    }
}

impl View {
    fn place(&self) -> Place {
        Place::video(self.video_id.to_string())
    }

    fn look(&self, cx: &App) -> (SharedString, Option<ImageSource>) {
        self.picture.look(&self.video_id, &self.title, cx)
    }
}

impl Promos {
    pub fn new(promos: Vec<Promo>, is_lead: bool) -> Self {
        Self {
            turns_left: if promos.len() > 1 { promos.len() } else { 0 },
            promos: promos.into_iter().map(Into::into).collect(),
            is_lead,
            shown: 0,
            before: None,
            change: Transition::at(1.0),
            is_hovered: false,
            turn: None,
            strip: Strip::default(),
        }
    }

    pub fn are(&self, promos: &[Promo]) -> bool {
        self.promos.len() == promos.len()
            && self.promos.iter().zip(promos).all(|(own, other)| *own.video_id == other.video_id)
    }

    fn show(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.shown {
            self.before = Some(self.shown);
            self.shown = index;
            self.change = Transition::at(0.0);
            self.change.go(1.0, FADE, APPEAR);
        }
        cx.notify();
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        self.turns_left = 0;
        self.turn = None;
        self.show(index, cx);
    }

    // The next frame starts the time again, so nothing goes on while this is out of view.
    fn wait(&mut self, window: &Window, cx: &Context<Self>) {
        let is_still = self.is_hovered || cx.reduce_motion() || !window.is_window_active();
        if self.turns_left == 0 || self.turn.is_some() || is_still {
            return;
        }
        let Some(time) = self.promos.get(self.shown).map(|promo| promo.time) else { return };
        self.turn = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| {
                this.turn = None;
                if !this.is_hovered {
                    this.turns_left = this.turns_left.saturating_sub(1);
                    this.show((this.shown + 1) % this.promos.len(), cx);
                }
            });
        }));
    }

    fn set_hovered(&mut self, is_hovered: bool, cx: &mut Context<Self>) {
        self.is_hovered = is_hovered;
        if is_hovered {
            self.turn = None;
        }
        cx.notify();
    }

    fn render_picture(&self, index: usize, opacity: f32, [width, height]: [f32; 2], cx: &App) -> Option<Div> {
        let promo = self.promos.get(index)?;
        let (_, picture) = promo.look(cx);
        let picture_width = (height * THUMBNAIL_ASPECT).min(width);
        let is_beside = picture_width < width;
        let radius = px(if self.is_lead { 0.0 } else { 16.0 });
        let fill = move |source: ImageSource| {
            img(source)
                .size_full()
                .aspect_ratio(picture_width / height)
                .object_fit(ObjectFit::Cover)
                .rounded_tr(radius)
                .rounded_br(radius)
                .when(!is_beside, |picture| picture.rounded_tl(radius).rounded_bl(radius))
        };
        let picture = with_original(picture?, promo.picture.original(), fill);
        let shade = linear_gradient(
            90.0,
            linear_color_stop(black().opacity(if is_beside { 1.0 } else { 0.85 }), 0.0),
            linear_color_stop(black().opacity(if is_beside { 0.0 } else { 0.4 }), 0.7),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px(picture_width))
                .h(px(height))
                .opacity(opacity)
                .child(picture)
                // One pixel more, or the picture's edge shows beside it.
                .child(div().absolute().top_0().bottom_0().right_0().left(px(-1.0)).bg(shade)),
        )
    }

    fn render_text(&self, promo: &View, is_large: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let (title, _) = promo.look(cx);
        let details = if hides_counts(cx) { &promo.details_without_views } else { &promo.details };
        let details = details.clone().map(|details| {
            div()
                .truncate()
                .text_size(px(if is_large { 18.0 } else { 14.0 }))
                .line_height(px(if is_large { 26.0 } else { 20.0 }))
                .font_weight(FontWeight::MEDIUM)
                .child(details)
        });
        let (size, line) = match (is_large, self.is_lead) {
            (true, true) => (48.0, 66.0),
            (true, false) => (48.0, 58.0),
            (false, _) => (28.0, 38.0),
        };
        let place = promo.place();
        let title = focusable("promo-title", theme)
            .border_0()
            .focus_visible(|style| style.underline())
            .headline()
            .text_size(px(size))
            .line_height(px(line))
            .line_clamp(2)
            .text_ellipsis()
            .child(title)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Go(place.clone()));
            }));
        let channel = promo.channel.clone().map(|name| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(white(0.7))
                .children(promo.channel_avatar.as_ref().map(|image| avatar(Some(image), 28.0, theme)))
                .child(div().min_w_0().truncate().child(name))
                .children(promo.badge.clone().map(|badge| {
                    div()
                        .flex_none()
                        .px_1()
                        .rounded(px(2.0))
                        .bg(rgb(BRAND))
                        .text_color(white(1.0))
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .child(badge)
                }))
        });
        let place = promo.place();
        let button = promo.button.clone().map(|label| {
            div().flex().pt_2().child(
                focusable("promo-button", theme)
                    .h(px(40.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(white(1.0))
                    .hover(|style| style.bg(white(0.85)))
                    .text_color(black())
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(PageEvent::Go(place.clone()));
                    })),
            )
        });
        let text = div().max_w(px(MAX_TEXT)).flex().flex_col();
        if self.is_lead {
            text.gap(px(if is_large { 26.0 } else { 8.0 })).children(details).child(title)
        } else {
            text.gap(px(if is_large { 16.0 } else { 8.0 })).child(title).children(details).children(channel)
        }
        .children(button)
    }

    fn render_thumbnails(&self, width: f32, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let size = if self.is_lead { 72.0 } else { 96.0 };
        let height = size / THUMBNAIL_ASPECT;
        let thumbnails = self.promos.iter().enumerate().map(|(index, promo)| {
            let is_shown = index == self.shown;
            let (title, picture) = promo.thumbnail.look(&promo.video_id, &promo.title, cx);
            let fill = move |source: ImageSource| {
                img(source)
                    .size_full()
                    .aspect_ratio(THUMBNAIL_ASPECT)
                    .rounded(px(4.0))
                    .object_fit(ObjectFit::Cover)
                    .when(!is_shown, |picture| picture.opacity(0.6))
            };
            let picture = picture.map(|picture| with_original(picture, promo.thumbnail.original(), fill));
            focusable(("promo", index), theme)
                .border_0()
                .w(px(size))
                .aria_label(title)
                .rounded(px(4.0))
                .hover(|style| style.opacity(0.85))
                .focus_visible(|style| style.bg(white(0.5)))
                .child(div().w_full().h(px(height)).rounded(px(4.0)).bg(white(0.1)).children(picture))
                .child(div().mt(px(MARK - 2.0)).h(px(2.0)).when(is_shown, |mark| mark.bg(white(1.0))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.pick(index, cx);
                }))
        });
        let line = div().gap(px(THUMBNAIL_GAP)).children(thumbnails);
        let step = (width * 0.75).max(size);
        self.strip.view("promos", line, [width, step, (height - ARROW) / 2.0], window, cx)
    }
}

fn with_original(
    picture: ImageSource,
    original: Option<ImageSource>,
    fill: impl Fn(ImageSource) -> Img + 'static,
) -> Img {
    let shown = fill(picture);
    match original {
        Some(original) => shown.with_fallback(move || fill(original.clone()).into_any_element()),
        None => shown,
    }
}

impl Render for Promos {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.wait(window, cx);
        let is_fading = self.change.is_running() && !cx.reduce_motion();
        if is_fading {
            window.request_animation_frame();
        }
        let opacity = if is_fading { self.change.value() } else { 1.0 };
        let page = page_width(window, cx);
        let is_large = page >= LARGE_FROM;
        let width = if self.is_lead { page } else { page - 2.0 * MARGIN };
        let height = match (is_large, self.is_lead) {
            (false, _) => SMALL_HEIGHT,
            (true, true) => LEAD_HEIGHT,
            (true, false) => BOX_HEIGHT,
        };
        let (text_left, line_left) = match (self.is_lead, is_large) {
            (false, true) => (64.0, 40.0),
            _ => (MARGIN, MARGIN),
        };
        let theme = cx.global::<Theme>();
        let Some(promo) = self.promos.get(self.shown) else { return div().id("promos") };
        let size = [width, height];
        // The next one loads before its turn.
        let next = (self.turns_left > 0).then(|| (self.shown + 1) % self.promos.len());
        let before = self.before.filter(|_| is_fading);
        let (place, menu_place) = (promo.place(), promo.place());
        let video_id = promo.video_id.clone();
        let line_bottom = if self.is_lead { 52.0 } else { 45.0 };
        div()
            .id("promos")
            .relative()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .bg(black())
            .when(!self.is_lead, |promos| promos.rounded(px(16.0)))
            .text_color(white(1.0))
            .cursor_pointer()
            .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| this.set_hovered(*is_hovered, cx)))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(place.clone()))))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let menu = ContextMenu::video(event.position, menu_place.clone(), &video_id, None);
                    cx.emit(PageEvent::Menu(menu));
                }),
            )
            .children(next.and_then(|index| self.render_picture(index, 0.0, size, cx)))
            .children(before.and_then(|index| self.render_picture(index, 1.0 - opacity, size, cx)))
            .children(self.render_picture(self.shown, opacity, size, cx))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .px(px(text_left))
                    .when(!self.is_lead || !is_large, |text| text.pb(px(100.0)))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(self.render_text(promo, is_large, theme, cx).opacity(opacity)),
            )
            .when(self.promos.len() > 1, |promos| {
                let line = self.render_thumbnails(width - 2.0 * line_left, window, cx);
                promos.child(div().absolute().left(px(line_left)).bottom(px(line_bottom)).child(line))
            })
    }
}
