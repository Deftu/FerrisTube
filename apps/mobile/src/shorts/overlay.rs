use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_gpui_sys::paint_video;
use ferristube_innertube::Target;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::{APPEAR, VANISH};
use ferristube_ui::short::{About, Label};
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, Corners, Div, FontWeight, ObjectFit, Pixels, Role, SharedString, Size, Stateful,
    Window, canvas, div, img, linear_color_stop, linear_gradient, point, px, rgb, size,
};

use super::buttons::{column, presses};
use super::panel::{Panel, SHEET};
use super::short::{Short, ShortEvent, Trouble};
use super::{left_of, space};
use crate::account::Deed;
use crate::destination::Destination;
use crate::letters::{Grows, are_large};
use crate::player::Player;
use crate::video_row::avatar;

// A wait has no sign for this long, as most are over by then.
pub const PATIENCE: Duration = Duration::from_millis(600);
// YouTube's Shorts are this much wider than high. For one that hasn't loaded yet.
const SHAPE: (f32, f32) = (9.0, 16.0);
// Guessed, as everything below. A Short fills the page if that cuts off no more than this share of it.
const MOST_CUT: f32 = 0.2;
const SIDE: f32 = 12.0;
const BELOW: f32 = 24.0;
const AVATAR: f32 = 32.0;
const SHADE: f32 = 280.0;
const SIDE_SHADE: f32 = 96.0;
const TOP_SHADE: f32 = 110.0;
const MARK: f32 = 72.0;
const LABELS: usize = 2;
const SHOW: Duration = Duration::from_millis(150);
const HIDE: Duration = Duration::from_millis(120);

// Where a picture of this shape goes. `covered` is how much of the way a sheet has come, which leaves the part above it.
fn picture_place(page: Size<Pixels>, top: Pixels, (width, height): (f32, f32), covered: f32) -> Bounds<Pixels> {
    let (wide, high) = (f32::from(page.width) / width.max(1.0), f32::from(page.height) / height.max(1.0));
    let (whole, filled) = (wide.min(high), wide.max(high));
    let scale = if 1.0 - whole / filled <= MOST_CUT { filled } else { whole };
    let full =
        Bounds::centered_at(point(page.width / 2.0, page.height / 2.0), size(px(width * scale), px(height * scale)));
    if covered <= 0.0 {
        return full;
    }
    let free = (page.height * (1.0 - SHEET) - top).max(px(1.0));
    let scale = (f32::from(page.width) / width.max(1.0)).min(f32::from(free) / height.max(1.0));
    let middle = point(page.width / 2.0, top + free / 2.0);
    let above = Bounds::centered_at(middle, size(px(width * scale), px(height * scale)));
    let mix = |from: Pixels, to: Pixels| from + (to - from) * covered;
    Bounds {
        origin: point(mix(full.origin.x, above.origin.x), mix(full.origin.y, above.origin.y)),
        size: size(mix(full.size.width, above.size.width), mix(full.size.height, above.size.height)),
    }
}

impl Short {
    fn shape(&self) -> (f32, f32) {
        let shown = self.clip.as_ref().map(|clip| clip.playback().stats());
        let shown = shown.filter(|stats| stats.width > 0).map(|stats| (stats.width, stats.height));
        let known = self.loaded.as_ref().map(|loaded| (loaded.video.width, loaded.video.height));
        #[expect(clippy::cast_precision_loss, reason = "no video is that large")]
        let shape =
            shown.or(known.filter(|(width, _)| *width > 0)).map(|(width, height)| (width as f32, height as f32));
        shape.unwrap_or(SHAPE)
    }

    fn render_picture(&self, page: Size<Pixels>, top: Pixels) -> impl IntoElement + use<> {
        let place = picture_place(page, top, self.shape(), self.covered);
        let picture = self.clip.as_ref().map(|clip| clip.picture.clone());
        let video = picture.map(|picture| {
            canvas(|_, _, _| (), move |bounds, (), window, _| paint_video(window, bounds, Corners::default(), picture))
                .absolute()
                .size_full()
        });
        let poster =
            (!self.has_picture).then(|| img(self.poster.clone()).absolute().size_full().object_fit(ObjectFit::Cover));
        div()
            .absolute()
            .left(place.origin.x)
            .top(place.origin.y)
            .w(place.size.width)
            .h(place.size.height)
            .children(video)
            .children(poster)
    }

    fn render_label(&self, index: usize, label: &Label, cx: &Context<Self>) -> Stateful<Div> {
        let icon = label.target.as_ref().map(|target| match target {
            Target::Search(_) => Icon::Search,
            Target::Web(_) => Icon::External,
            Target::Channel(_) => Icon::Account,
            Target::Video { .. } | Target::Short(_) => Icon::Play,
            Target::Post(_) => Icon::Comment,
        });
        div()
            .id(("label", index))
            .role(Role::Button)
            .aria_label(label.text.clone())
            .tall(28.0)
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .rounded(px(6.0))
            .bg(black(0.4))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .children(icon.map(|icon| icon.view(16.0, white(1.0))))
            .child(div().min_w_0().truncate().child(label.text.clone()))
            .when_some(label.target.clone(), |row, target| {
                row.on_click(presses(cx, move |this, cx| this.follow(&target, cx)))
            })
    }

    fn render_about(&self, about: &About, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let id = about.channel_id.clone();
        let channel = div()
            .id("owner")
            .role(Role::Button)
            .aria_label(about.channel_name.clone())
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(avatar(about.avatar.clone(), AVATAR, theme))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(about.handle.clone()),
            )
            .on_click(presses(cx, move |_, cx| Self::go(Destination::channel(id.to_string()), cx)));
        let title = (!about.texts.plain_title.is_empty()).then(|| {
            div()
                .id("title")
                .w_full()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(about.texts.plain_title.clone())
                .on_click(presses(cx, |_, cx| cx.emit(ShortEvent::Open(Panel::Description))))
        });
        let labels = about.labels.iter().take(LABELS).enumerate();
        div()
            .absolute()
            .left(px(SIDE))
            .right(px(column() + SIDE))
            .bottom(px(BELOW))
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .when(!about.labels.is_empty(), |words| {
                let labels = labels.map(|(index, label)| self.render_label(index, label, cx));
                words.child(div().max_w_full().flex().gap_2().children(labels))
            })
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(are_large(), Styled::flex_wrap)
                    .child(channel)
                    .children(self.subscribe.as_ref().map(|(button, _)| button.clone())),
            )
            .children(title)
            .child(Self::measure_about(self.about_top.clone()))
    }

    fn render_trouble(&self, cx: &Context<Self>) -> Option<Div> {
        let words = |text: SharedString| div().w_full().child(text);
        let page = div()
            .absolute()
            .inset_0()
            .px(px(column()))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(black(0.7))
            .text_center()
            .text_size(px(14.0))
            .line_height(px(20.0));
        match &self.trouble {
            Some(Trouble::Failed { message, needs_sign_in }) => {
                let sign_in = needs_sign_in.then(|| {
                    button("sign-in", word(Word::SignIn, cx))
                        .on_click(presses(cx, |_, cx| Self::needs(Deed::Watch, cx)))
                });
                let again =
                    button("try-again", text::common::TRY_AGAIN.get().into()).on_click(presses(cx, Self::try_again));
                Some(page.child(words(message.clone())).children(sign_in).child(again))
            }
            Some(Trouble::Warned { reason, detail, agree }) => {
                let detail = detail.clone().map(|detail| words(detail).text_color(white(0.7)));
                let agree = button("agree-to-warning", agree.clone()).on_click(presses(cx, Self::agree));
                Some(page.child(words(reason.clone())).children(detail).child(agree))
            }
            None => {
                let has_stopped = self.clip.as_ref().is_some_and(|clip| clip.playback().status().error.is_some());
                has_stopped.then(|| {
                    let again = button("try-again", text::common::TRY_AGAIN.get().into())
                        .on_click(presses(cx, Self::try_again));
                    page.child(words(text::shorts::STOPPED.get().into())).child(again)
                })
            }
        }
    }

    fn render_mark(&self) -> Option<Div> {
        let shown = self.mark.value();
        (shown > 0.0).then(|| {
            div().absolute().inset_0().flex().items_center().justify_center().opacity(shown).child(
                div()
                    .size(px(MARK))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(black(0.4))
                    .child(Icon::Play.view(MARK * 0.55, white(1.0))),
            )
        })
    }

    fn animate(&mut self, window: &Window) {
        let is_paused = self.is_current() && !self.is_playing() && self.trouble.is_none() && self.seeking.is_none();
        let (to, time, curve) = if is_paused { (1.0, SHOW, APPEAR) } else { (0.0, HIDE, VANISH) };
        self.mark.go(to, time, curve);
        if self.mark.is_running() {
            window.request_motion_frame();
        }
    }
}

fn button(id: &'static str, label: SharedString) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tall(36.0)
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .bg(white(0.2))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

fn shades() -> [Div; 3] {
    let fading = |angle: f32, darkest: f32| {
        linear_gradient(angle, linear_color_stop(black(darkest), 0.0), linear_color_stop(black(0.0), 1.0))
    };
    [
        div().absolute().bottom_0().left_0().w_full().h(px(SHADE)).bg(fading(0.0, 0.6)),
        div().absolute().top_0().bottom_0().right_0().w(px(SIDE_SHADE)).bg(fading(270.0, 0.35)),
        div().absolute().top_0().left_0().w_full().h(px(TOP_SHADE)).bg(fading(180.0, 0.45)),
    ]
}

impl Render for Short {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.schedule_frame(window, cx);
        self.animate(window);
        let page = space(window);
        self.set_place(left_of(window), page.width);
        let top = window.insets().safe_area.top;
        let free = 1.0 - self.covered;
        let trouble = self.render_trouble(cx);
        let is_plain = trouble.is_none();
        let is_quiet = self.seeking.is_some() || self.is_fast();
        // Nothing covers the picture that a finger looks for.
        let words = if is_quiet { 0.0 } else { free };
        let about =
            self.about.as_ref().filter(|_| words > 0.0).map(|about| self.render_about(about, cx).opacity(words));
        let buttons = (words > 0.0).then(|| self.render_buttons(f32::from(page.height), cx).opacity(words));
        let waits = is_plain && self.is_waiting();
        let label = if self.is_playing() { text::player::PAUSE.get() } else { text::player::PLAY.get() };
        let fast: Option<AnyElement> = self.is_fast().then(|| {
            div().absolute().top(top).left_0().w_full().h(px(56.0)).child(Player::render_hold()).into_any_element()
        });
        div()
            .id("short")
            .role(Role::Button)
            .aria_label(label)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x000000))
            .text_color(white(1.0))
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
            .child(self.render_picture(page, top))
            .when(free > 0.0, |short| short.children(shades().map(|shade| shade.opacity(free))))
            .children(trouble)
            .when(waits, |short| short.child(Player::render_spinner(f32::from(page.width) / 3.0)))
            .children(self.render_mark().map(|mark| mark.when(!is_plain, |mark| mark.opacity(0.0))))
            .children(about)
            // After the words, which they stay above.
            .children(self.render_captions(page.height * (SHEET * self.covered)).filter(|_| is_plain))
            .children(buttons)
            .children(fast)
            .children(self.render_time())
            .when(self.clip.is_some() && is_plain && free >= 1.0, |short| short.child(self.render_seek_bar(cx)))
    }
}
