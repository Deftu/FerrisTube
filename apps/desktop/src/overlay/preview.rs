use ferristube_overlay::{Colors, Look, Style};
use gpui::prelude::*;
use gpui::{Div, FontWeight, Hsla, Rgba, div, linear_color_stop, linear_gradient, px, relative, rgb, rgba};

use crate::theme::Theme;

const TITLE: &str = "The title of the video";
const CHANNEL: &str = "The channel";
const RED: u32 = 0xff0033;
// How far the made-up video is.
const DONE: f32 = 0.4;
const SCALE: f32 = 0.62;

struct Tones {
    back: Rgba,
    front: Rgba,
    quiet: Rgba,
    line: Rgba,
}

impl From<Colors> for Tones {
    fn from(colors: Colors) -> Self {
        let [back, front, quiet, line] = match colors {
            Colors::Dark => [0x0f0f0feb, 0xffffffff, 0xffffffb3, 0xffffff40],
            Colors::Light => [0xfffffff0, 0x0f0f0fff, 0x0f0f0fb3, 0x0f0f0f26],
            Colors::Clear => [0x00000000, 0xffffffff, 0xffffffe0, 0xffffff66],
        }
        .map(rgba);
        Self { back, front, quiet, line }
    }
}

// Looks like the page in OBS, over something that could be a game.
pub fn preview(look: Look, theme: &Theme) -> Div {
    let scene = linear_gradient(135.0, linear_color_stop(rgb(0x4b6a8a), 0.0), linear_color_stop(rgb(0x6d8f6a), 1.0));
    div()
        .w_full()
        .h(px(140.0))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(px(12.0))
        .border_1()
        .border_color(theme.outline)
        .bg(scene)
        .child(overlay(look))
}

fn overlay(look: Look) -> Div {
    let tones = Tones::from(look.colors);
    let (width, height) = look.style.size();
    let size = |pixels: f32| px(pixels * SCALE);
    let picture = |height: f32, radius: f32| {
        div().flex_none().w(size(height * 16.0 / 9.0)).h(size(height)).rounded(size(radius)).bg(rgb(0x8a6fb0))
    };
    let text = |text: &'static str, pixels: f32, color: Rgba| {
        div()
            .truncate()
            .text_size(size(pixels))
            .line_height(size(pixels * 1.3))
            .text_color(Hsla::from(color))
            .child(text)
    };
    let title = |pixels: f32| text(TITLE, pixels, tones.front).font_weight(FontWeight::SEMIBOLD);
    let channel = |pixels: f32| look.has_channel.then(|| text(CHANNEL, pixels, tones.quiet));
    let track = |height: f32| {
        let done = div().h_full().w(relative(DONE)).bg(rgb(RED));
        div().flex_none().h(size(height)).overflow_hidden().bg(tones.line).child(done)
    };
    let frame = div()
        .relative()
        .flex()
        .items_center()
        .overflow_hidden()
        .w(size(width as f32))
        .max_w_full()
        .h(size(height as f32))
        .bg(tones.back);
    let words = div().flex_1().min_w_0().flex();
    match look.style {
        Style::Card | Style::Text => {
            let (padding, large) = if look.style == Style::Card { (16.0, 24.0) } else { (14.0, 22.0) };
            frame
                .gap(size(16.0))
                .px(size(padding))
                .rounded(size(16.0))
                .when(look.has_picture, |card| card.child(picture(108.0, 8.0)))
                .child(
                    words
                        .flex_col()
                        .gap(size(4.0))
                        .child(title(large))
                        .children(channel(17.0))
                        .when(look.has_progress, |words| words.child(track(5.0).mt(size(6.0)).rounded_full())),
                )
        }
        Style::Bar => frame
            .gap(size(12.0))
            .px(size(12.0))
            .rounded(size(12.0))
            .when(look.has_picture, |bar| bar.child(picture(44.0, 6.0)))
            .child(words.items_center().gap(size(12.0)).child(title(20.0)).children(channel(17.0)))
            .when(look.has_progress, |bar| bar.child(track(3.0).absolute().left_0().right_0().bottom_0())),
    }
}
