use ferristube_backend::{Word, word};
use ferristube_gpui_sys::paint_video;
use ferristube_innertube::Target;
use ferristube_player::Phase;
use ferristube_tidy::Part;
use ferristube_ui::short::{About, Label};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Background, ClickEvent, Context, Corners, Direction, Div, FontWeight, HoverListenerMode,
    MouseButton, MouseDownEvent, ObjectFit, SharedString, Stateful, Window, canvas, div, img, linear_color_stop,
    linear_gradient, px, rgb, size,
};

use super::layout::{COLUMN, GAP};
use super::panel::Panel;
use super::short_view::{ShortEvent, ShortView, Stage};
use crate::buttons::{strong, tinted};
use crate::cards::avatar;
use crate::context_menu::ContextMenu;
use crate::extensions::hides;
use crate::icons::Icon;
use crate::motion::{APPEAR, HIDE_CONTROLS, SHOW_CONTROLS, VANISH};
use crate::navigation::{PageEvent, Place};
use crate::player::{
    BACKDROP, Layout, Look, PlayerView, Spot, Zoom, backdrop, button, picture_in, pill as player_pill,
};
use crate::shortcuts::Shortcut;
use crate::streamer::{TITLE_HIDDEN, channel_label, is_hidden_channel, without_handles};
use crate::theme::{Theme, black, white};

const PADDING: f32 = 16.0;
const SHADE: f32 = 124.0;
const SIDE_SHADE: f32 = 112.0;
const SHADE_IN_HDR: f32 = 200.0;
const SIDE_SHADE_IN_HDR: f32 = 144.0;
// How much of a shade stays as dark as at its edge, for the text on it. HDR would outshine it in a fading part.
const EVEN_IN_HDR: f32 = 0.6;

impl ShortView {
    // Moves what glides or fades, and asks for frames only until it has arrived.
    fn animate(&mut self, window: &Window, cx: &Context<Self>) {
        let is_visible = !self.is_gliding && self.is_hovered && !self.is_mouse_still
            || !self.is_playing()
            || self.seek_bar.is_dragged()
            || self.player.read(cx).is_volume_dragged();
        let (time, curve) = if is_visible { (SHOW_CONTROLS, APPEAR) } else { (HIDE_CONTROLS, VANISH) };
        self.controls.go(if is_visible { 1.0 } else { 0.0 }, time, curve);
        if self.feedback.is_running() || self.controls.is_running() || self.seek_bar.growth.is_running() {
            window.request_animation_frame();
        }
    }

    // Whether the display shows the video in HDR right now.
    pub(super) fn shows_hdr(&self) -> bool {
        self.frame.hdr.is_shown() && self.clip.as_ref().is_some_and(|clip| clip.is_hdr)
    }

    fn render_picture(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let picture = self.clip.as_ref().map(|clip| (clip.picture.clone(), clip.playback().stats()));
        let stats = picture.as_ref().map(|(_, stats)| stats.clone());
        let radius = px(self.frame.radius);
        // The ones above and below it stay where they are.
        let spot = self.is_current().then(|| Zoom::spot(cx));
        let zoom = self.zoom(cx);
        let video = picture.map(|(picture, _)| {
            move |window: &mut Window, spot: Spot| {
                paint_video(window, spot.picture, Corners::all(spot.picture_radius), picture);
            }
        });
        let is_above_page = zoom.is_some_and(Look::is_above_page);
        let (video, video_above) = if is_above_page { (None, video) } else { (video, None) };
        let above = zoom.filter(|_| is_above_page).map(|zoom| zoom.paint_above_page(video_above, cx));
        let picture = canvas(
            move |bounds, window, _| {
                let area = stats.map_or(bounds, |stats| picture_in(bounds, &stats));
                let live = Spot::new(bounds, area, radius, window);
                if let Some(spot) = &spot {
                    spot.set(Some(live));
                }
                live
            },
            move |_, live, window, _| match (video, zoom) {
                (Some(video), Some(zoom)) => zoom.paint(live, window, video),
                (Some(video), None) => video(window, live),
                (None, _) => {}
            },
        );
        div().absolute().inset_0().child(picture.size_full()).children(above)
    }

    fn zoom(&self, cx: &App) -> Option<Look> {
        Zoom::look(cx).filter(|_| self.is_current())
    }

    // Shows until the video has its first picture.
    fn render_poster(&self) -> Option<AnyElement> {
        if self.clip.as_ref().is_some_and(|clip| clip.playback().stats().width > 0) {
            return None;
        }
        let url = SharedString::from(self.link.thumbnail.clone()?);
        let poster = img(url).size_full().rounded(px(self.frame.radius)).object_fit(ObjectFit::Cover);
        Some(div().absolute().inset_0().child(poster).into_any_element())
    }

    fn render_controls(&self, layout: &Layout, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let opacity = self.controls.value();
        // The volume would open under a mouse that lies still, and take the wheel.
        if opacity <= 0.0 || self.is_gliding {
            return None;
        }
        let (icon, tip) = if self.is_playing() { (Icon::Pause, "Pause") } else { (Icon::Play, "Play") };
        let volume = self.player.update(cx, |player, cx| player.volume_control(layout, window, cx));
        let play = player_pill("play-pause", layout).child(
            button("play-short", icon, (tip, Shortcut::PlayPause), layout).on_click(cx.listener(
                |this, _, window, cx| {
                    this.focus(window, cx);
                    this.toggle_playing(cx);
                },
            )),
        );
        Some(
            keeps_clicks("short-controls")
                .absolute()
                .top(px(PADDING))
                .left(px(PADDING))
                .direction(Direction::LeftToRight)
                .flex()
                .gap_2()
                .opacity(opacity)
                .child(play)
                .child(volume),
        )
    }

    fn render_about(&self, about: &About, cx: &Context<Self>) -> Stateful<Div> {
        let channel = Place::channel(about.channel_id.to_string());
        let link = |element: Stateful<Div>| {
            let place = channel.clone();
            element.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx)))
        };
        let menu_id = about.channel_id.clone();
        let theme = cx.global::<Theme>();
        let subscribe = if about.is_subscribed {
            tinted("subscribe", white(0.2), white(0.3), theme).text_color(white(1.0)).child(word(Word::Subscribed, cx))
        } else {
            strong("subscribe", theme).child(word(Word::Subscribe, cx))
        };
        let subscribe = subscribe.on_click(cx.listener(|this, _, _, cx| this.toggle_subscription(cx)));
        let channel_row = div()
            .flex()
            .items_center()
            .gap_2()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let menu = ContextMenu::channel(event.position, &menu_id);
                    cx.emit(ShortEvent::Page(PageEvent::Menu(menu)));
                }),
            )
            .when(!hides(Part::ChannelPictures, cx), |row| {
                let is_hidden = is_hidden_channel(Some(&about.channel_id), cx);
                let picture = avatar(about.avatar.as_ref().filter(|_| !is_hidden), 32.0, theme);
                row.child(link(div().id("owner-avatar")).flex_none().child(picture))
            })
            .child(
                link(div().id("owner"))
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(channel_label(&about.handle, Some(&about.channel_id), cx)),
            )
            .child(subscribe);
        let opens = |panel: Panel| cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ShortEvent::Toggle(panel)));
        let is_covered = self.is_title_covered(cx);
        let covered = is_covered.then(|| {
            div().flex().items_center().gap_3().text_size(px(14.0)).child(TITLE_HIDDEN).child(
                strong("show-title", theme).child("Show").on_click(cx.listener(|this, _, _, cx| {
                    this.uncover_title(cx);
                })),
            )
        });
        let title = (!is_covered && !about.texts.plain_title.is_empty()).then(|| {
            div()
                .id("title")
                .selectable(self.is_current)
                .cursor_pointer()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(without_handles(&about.texts.plain_title, cx))
                .on_click(opens(Panel::Description))
        });
        let right = if self.frame.is_edge_to_edge { COLUMN + PADDING } else { PADDING };
        // Room for the progress bar below it.
        keeps_clicks("short-about")
            .absolute()
            .left(px(PADDING))
            .right(px(right))
            .bottom(px(PADDING))
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(
                div().flex().flex_wrap().gap_2().max_w_full().children(
                    about.labels.iter().enumerate().map(|(index, label)| self.render_label(index, label, cx)),
                ),
            )
            .child(channel_row.max_w_full())
            .children(covered)
            .children(title)
            .child(Self::measure_about(self.about_top.clone()))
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
            .h(px(32.0))
            .pl_2()
            .pr_4()
            .flex()
            .items_center()
            .gap_2()
            .max_w_full()
            .rounded_full()
            .bg(backdrop(0.6, self.shows_hdr()))
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .children(icon.map(|icon| icon.view(24.0, white(1.0))))
            .child(div().min_w_0().truncate().child(label.text.clone()))
            .when_some(label.target.clone(), |row, target| {
                row.cursor_pointer()
                    .hover(|style| style.bg(black(0.8)))
                    .on_click(cx.listener(move |this, _, _, cx| this.follow(&target, cx)))
            })
    }

    fn render_message(&self, message: SharedString, needs_sign_in: bool, cx: &Context<Self>) -> Stateful<Div> {
        let label = if needs_sign_in { word(Word::SignIn, cx) } else { "Try again".into() };
        keeps_clicks("short-message")
            .selectable(true)
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .px_6()
            .rounded(px(self.frame.radius))
            .bg(black(0.8))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_center()
            .child(message)
            .child(
                tinted("retry-short", white(0.1), white(0.2), cx.global::<Theme>())
                    .text_color(white(1.0))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| match needs_sign_in {
                        true => cx.emit(ShortEvent::Page(PageEvent::SignIn)),
                        false => this.retry(cx),
                    })),
            )
    }

    fn message(&self) -> Option<(SharedString, bool)> {
        if let Stage::Failed { message, needs_sign_in, .. } = &self.stage {
            return Some((message.clone(), *needs_sign_in));
        }
        let has_stopped = self.clip.as_ref().is_some_and(|clip| clip.playback().status().error.is_some());
        has_stopped.then(|| ("The video stopped loading. Check your connection and try again.".into(), false))
    }
}

// A click on it doesn't pause the video behind it.
fn keeps_clicks(id: &'static str) -> Stateful<Div> {
    div().id(id).on_mouse_down(MouseButton::Left, |_, _, cx: &mut App| cx.stop_propagation())
}

fn fading(angle: f32, darkest: f32, is_hdr: bool) -> Background {
    let even = if is_hdr { EVEN_IN_HDR } else { 0.0 };
    linear_gradient(angle, linear_color_stop(backdrop(darkest, is_hdr), even), linear_color_stop(black(0.0), 1.0))
}

impl Render for ShortView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.schedule_frame(window, cx);
        self.animate(window, cx);
        let (width, height, radius) = (px(self.frame.width), px(self.frame.height), px(self.frame.radius));
        let is_hdr = self.shows_hdr();
        let (shade_height, side_shade) = if is_hdr { (SHADE_IN_HDR, SIDE_SHADE_IN_HDR) } else { (SHADE, SIDE_SHADE) };
        let layout = Layout { backdrop: backdrop(BACKDROP, is_hdr), ..Layout::new(size(width, height), false) };
        let message = self.message();
        let warning = match &self.stage {
            Stage::Warned(warned) => Some(warned.view(width, radius, |button| {
                button.on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.focus(window, cx);
                    this.agree(cx);
                }))
            })),
            _ => None,
        };
        let is_waiting = match &self.clip {
            Some(clip) => clip.playback().status().phase == Phase::Buffering,
            None => true,
        };
        let shade = fading(0.0, 0.4, is_hdr);
        let has_message = message.is_some() || warning.is_some();
        let controls = if has_message { None } else { self.render_controls(&layout, window, cx) };
        let is_edge_to_edge = self.frame.is_edge_to_edge;
        let uncovered = if is_edge_to_edge { 1.0 - self.covered } else { 1.0 };
        let about = self.about.as_ref().filter(|_| uncovered > 0.0);
        let buttons = (uncovered > 0.0).then(|| self.render_buttons(cx));
        let player = div()
            .id("short")
            .relative()
            .flex_none()
            .w(width)
            .h(height)
            .overflow_hidden()
            .rounded(radius)
            // A video that is still growing has a background of its own size.
            .when(!self.zoom(cx).is_some_and(Look::is_full), |short| short.bg(rgb(0x000000)))
            .text_color(rgb(0xffffff))
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                this.is_hovered = *is_hovered;
                cx.notify();
            }))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if matches!(event, ClickEvent::Mouse(_)) {
                    this.focus(window, cx);
                    this.toggle_playing(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let menu = ContextMenu::link(event.position, this.page_url());
                    cx.emit(ShortEvent::Page(PageEvent::Menu(menu)));
                }),
            )
            .when_some(self.zoom(cx), |short, zoom| short.opacity(zoom.player_opacity()))
            .child(self.render_picture(cx))
            .children(self.render_poster())
            .child(div().absolute().bottom_0().left_0().w_full().h(px(shade_height)).rounded_b(radius).bg(shade))
            .when(is_waiting && !has_message, |player| player.child(PlayerView::render_spinner()))
            .child(
                div().absolute().inset_0().direction(Direction::LeftToRight).child(self.feedback.view(&layout, true)),
            )
            .children(message.map(|(message, needs_sign_in)| self.render_message(message, needs_sign_in, cx)))
            .children(warning)
            .children(controls)
            .children(about.map(|about| self.render_about(about, cx).opacity(uncovered)))
            // After the words, which they stay above.
            .children(self.render_captions().filter(|_| !has_message))
            .when(self.clip.is_some() && !has_message, |player| {
                player
                    .child(self.render_seek_bar(cx).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
            });
        let short = if is_edge_to_edge {
            // The names of the buttons have to be readable over any video.
            let shade = fading(270.0, 0.5, is_hdr);
            let shade = div().absolute().top_0().bottom_0().right_0().w(px(side_shade)).bg(shade);
            let buttons = buttons.map(|buttons| {
                let buttons = keeps_clicks("short-buttons").child(buttons).opacity(uncovered);
                buttons.absolute().right(px(4.0)).bottom(px(24.0))
            });
            div().child(player.child(shade).children(buttons))
        } else {
            div().flex().gap(px(GAP)).child(player).children(buttons)
        };
        short.children(self.render_menu(window, cx))
    }
}
