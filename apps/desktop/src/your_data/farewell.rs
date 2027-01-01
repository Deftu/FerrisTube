use std::thread::sleep;
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedReceiver;
use futures::{FutureExt, StreamExt};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions,
    div, px, relative, size,
};
use gpui_platform::application;

use super::forget::{Outcome, tell};
use super::words;
use crate::dialog::dialog_button;
use crate::fonts;
use crate::icons::Assets;
use crate::theme::{Appearance, Theme};

// Most of the time it's over by then, and nobody needs a window for that.
const WITHOUT_WINDOW: Duration = Duration::from_millis(1500);
const LOOK_EVERY: Duration = Duration::from_millis(20);
const WIDTH: f32 = 480.0;
const HEIGHT: f32 = 320.0;

pub enum News {
    Progress(f32),
    Done(Outcome),
}

// Blocks until everything is deleted, and until somebody has read what stayed.
pub fn show(mut news: UnboundedReceiver<News>, appearance: Appearance) {
    let start = Instant::now();
    let mut progress = 0.0;
    while start.elapsed() < WITHOUT_WINDOW {
        match news.next().now_or_never() {
            Some(Some(News::Done(Outcome::Done(left)))) if left.is_empty() => return,
            Some(Some(News::Done(outcome))) => return open(news, Some(outcome), progress, appearance),
            Some(Some(News::Progress(part))) => progress = part,
            // Whoever deletes has crashed, and there's nothing to tell.
            Some(None) => return,
            None => sleep(LOOK_EVERY),
        }
    }
    open(news, None, progress, appearance);
}

fn open(news: UnboundedReceiver<News>, outcome: Option<Outcome>, progress: f32, appearance: Appearance) {
    application().with_assets(Assets).run(move |cx: &mut App| {
        fonts::load(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("FerrisTube".into()), ..TitlebarOptions::default() }),
            is_resizable: false,
            ..WindowOptions::default()
        };
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(options, move |window, cx| {
            cx.set_global(Theme::chosen(appearance, window.appearance(), cx));
            let farewell = cx.new(|cx| Farewell::new(news, outcome, progress, window, cx));
            // On a Mac, the program ends with its window, and the deleting with it.
            let this = farewell.clone();
            window.on_window_should_close(cx, move |_, cx| this.read(cx).outcome.is_some());
            farewell
        })
        .detach();
        cx.activate(true);
    });
}

struct Farewell {
    progress: f32,
    // Nothing while it deletes.
    outcome: Option<Outcome>,
    close: FocusHandle,
}

impl Farewell {
    fn new(
        mut news: UnboundedReceiver<News>,
        outcome: Option<Outcome>,
        progress: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let close = cx.focus_handle();
        window.focus(&close, cx);
        cx.spawn(async move |this, cx| {
            while let Some(news) = news.next().await {
                let told = this.update(cx, |this, cx| {
                    match news {
                        // A hundredth is as little as anybody sees.
                        News::Progress(part) if part - this.progress < 0.01 => return,
                        News::Progress(part) => this.progress = part,
                        News::Done(outcome) => this.outcome = Some(outcome),
                    }
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
            // Whoever deletes has crashed.
            let _ = this.update(cx, |this, cx| {
                if this.outcome.is_none() {
                    cx.quit();
                }
            });
        })
        .detach();
        Self { progress, outcome, close }
    }
}

impl Render for Farewell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let outcome = self.outcome.as_ref();
        let title = match outcome {
            None => words::DELETING,
            Some(Outcome::InUse) => words::NOTHING_DONE,
            Some(Outcome::Done(left)) if left.is_empty() => words::ALL_GONE,
            Some(Outcome::Done(_)) => words::SOME_LEFT,
        };
        let lines: Vec<SharedString> = outcome.map(tell).unwrap_or_default();
        let bar = outcome.is_none().then(|| {
            let part = div().h_full().w(relative(self.progress.clamp(0.0, 1.0))).rounded_full().bg(theme.link);
            div().w_full().h(px(4.0)).rounded_full().bg(theme.chip_hover).child(part)
        });
        let close = outcome.is_some().then(|| {
            dialog_button("close", words::CLOSE, theme)
                .track_focus(&self.close)
                .on_click(|_, window, _| window.remove_window())
        });
        div()
            .size_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .bg(theme.background)
            .text_color(theme.text)
            .font_family(theme.font.clone())
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .flex_none()
                    .text_size(px(20.0))
                    .line_height(px(28.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(bar)
            .child(
                div()
                    .id("left")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_color(theme.text_secondary)
                    .children(lines.into_iter().map(|line| div().child(line))),
            )
            .child(div().flex_none().flex().justify_end().children(close))
    }
}
