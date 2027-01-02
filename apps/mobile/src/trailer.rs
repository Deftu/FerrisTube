use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::{Backend, Loaded, Screen, normalization};
use ferristube_gpui_sys::{paint_video, request_present};
use ferristube_innertube::{RichText, Trailer as Found};
use ferristube_player::{Options, Phase};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::rich_text;
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Corners, EventEmitter, FontWeight, Global, Pixels, Role, Subscription, Task, WeakEntity,
    Window, canvas, div, px,
};

use crate::connection::Connection;
use crate::destination::{Destination, PageEvent};
use crate::letters::{TEXT, beside};
use crate::player::{Player, picture_in};
use crate::video::Video;
use crate::video_row::{ASPECT, thumbnail};
use crate::wide::{READ, is_large, page_width};

// On a large window, its words are beside it.
const MOST_WIDE: f32 = 480.0;
const RADIUS: f32 = 12.0;
const ROWS: u32 = 360;
// Guessed.
const SIDE: f32 = 12.0;
const SOUND: f32 = 40.0;
const LINE: f32 = 20.0;
const LINES: f32 = 3.0;

// The one that plays what the person picked. A trailer keeps quiet beside it.
pub struct MainPlayer(pub WeakEntity<Player>);

impl Global for MainPlayer {}

// The video at the top of a channel's page. It plays there without sound, unless something else plays.
pub struct Trailer {
    video: Rc<Video>,
    about: RichText,
    stage: Stage,
    is_muted: bool,
    loudness: Option<f64>,
    is_frame_scheduled: bool,
    // Whether the page was drawn since the first picture came. It shows the thumbnail before.
    has_picture: bool,
    _player: Option<Subscription>,
    _connection: Subscription,
}

enum Stage {
    // Until it's in sight.
    Waiting,
    Loading(#[expect(dead_code, reason = "dropping it ends the request")] Task<()>),
    Playing(Arc<Screen>),
    // It played, or it can't without an ad, or the person doesn't want that here.
    Over,
}

impl EventEmitter<PageEvent> for Trailer {}

impl Drop for Trailer {
    // The window's last picture can keep the playback alive.
    fn drop(&mut self) {
        self.stop();
    }
}

impl Trailer {
    pub fn new(found: Found, cx: &mut Context<Self>) -> Self {
        let player = cx.try_global::<MainPlayer>().and_then(|player| player.0.upgrade());
        let is_quiet = player.as_ref().is_none_or(|player| !player.read(cx).is_playing());
        let connection = cx.observe_global::<Connection>(|this, cx| {
            if !matches!(this.stage, Stage::Over) && !Connection::plays_trailers(cx) {
                this.end(cx);
            }
        });
        let player = player.map(|player| {
            cx.observe(&player, |this, player, cx| {
                if player.read(cx).is_playing() && !matches!(this.stage, Stage::Over) {
                    this.end(cx);
                }
            })
        });
        Self {
            video: Rc::new(found.video.into()),
            about: found.about,
            stage: if is_quiet && !cx.reduce_motion() { Stage::Waiting } else { Stage::Over },
            is_muted: true,
            loudness: None,
            is_frame_scheduled: false,
            has_picture: false,
            _player: player,
            _connection: connection,
        }
    }

    fn stop(&mut self) {
        if let Stage::Playing(screen) = &self.stage {
            screen.playback.stop();
        }
        self.has_picture = false;
    }

    // For good, also because nobody can see it any more.
    pub fn end(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.stage = Stage::Over;
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if !Connection::plays_trailers(cx) {
            self.stage = Stage::Over;
            return;
        }
        let backend = cx.global::<Backend>().clone();
        let (youtube, id) = (backend.youtube.clone(), self.video.id.clone());
        let rows = Connection::limited(ROWS, cx);
        let load = backend.run(async move { Loaded::load_preview(&youtube, &id, rows).await });
        self.stage = Stage::Loading(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| {
                let opened = loaded.and_then(|loaded| {
                    let Some(loaded) = loaded else { return Ok(None) };
                    this.loudness = loaded.audio.loudness_db;
                    let options = Options { start: 0.0, playing: true, gain: this.gain(), speed: 1.0 };
                    loaded.open(&backend, &options, None).map(Some)
                });
                this.stage = match opened {
                    Ok(Some(screen)) => Stage::Playing(screen),
                    Ok(None) => Stage::Over,
                    Err(error) => {
                        log::warn!("the trailer didn't start: {error:#}");
                        Stage::Over
                    }
                };
                cx.notify();
            });
        }));
    }

    fn gain(&self) -> f32 {
        if self.is_muted { 0.0 } else { normalization(self.loudness) }
    }

    fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        self.is_muted = !self.is_muted;
        if let Stage::Playing(screen) = &self.stage {
            screen.playback.set_gain(self.gain());
        }
        cx.notify();
    }

    fn follow(&mut self, window: &Window, cx: &Context<Self>) {
        let Stage::Playing(screen) = &self.stage else { return };
        if self.is_frame_scheduled {
            return;
        }
        self.is_frame_scheduled = true;
        let this = cx.weak_entity();
        window.on_refresh_after(screen.playback.rest(), move |window, cx| {
            let _ = this.update(cx, |this, cx| this.on_frame(window, cx));
        });
    }

    fn on_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_frame_scheduled = false;
        let Stage::Playing(screen) = &self.stage else { return };
        let status = screen.playback.status();
        if status.error.is_some() || status.phase == Phase::Ended || !window.is_visible() {
            return self.end(cx);
        }
        if screen.playback.poll() {
            request_present(window);
        }
        if !self.has_picture && screen.playback.stats().width > 0 {
            self.has_picture = true;
            cx.notify();
        }
        self.follow(window, cx);
    }
}

impl Render for Trailer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.stage, Stage::Waiting) && window.is_visible() {
            self.start(cx);
        }
        self.follow(window, cx);
        let (is_large, whole) = (is_large(window), page_width(window));
        let width = if is_large { (whole / 2.0).min(MOST_WIDE) } else { whole };
        let radius = if is_large { RADIUS } else { 0.0 };
        let theme = cx.global::<Theme>();
        let screen = if let Stage::Playing(screen) = &self.stage { Some(screen.clone()) } else { None };
        let sound = screen.as_ref().map(|_| {
            let (icon, label) = if self.is_muted {
                (Icon::VolumeOff, text::player::UNMUTE.get())
            } else {
                (Icon::VolumeHigh, text::watch::MUTE.get())
            };
            div()
                .id("sound")
                .role(Role::Button)
                .aria_label(label)
                .absolute()
                .right(px(SIDE))
                .top(px(SIDE))
                .size(px(SOUND))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(black(0.6))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_sound(cx);
                }))
                .child(icon.view(24.0, white(1.0)))
        });
        let picture = screen.map(|screen| {
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, (), window, _| {
                    let stats = screen.playback.stats();
                    if stats.width > 0 {
                        paint_video(window, picture_in(bounds, &stats), Corners::default(), screen);
                    }
                },
            )
            .absolute()
            .inset_0()
        });
        let opened = self.video.clone();
        let linker = cx.weak_entity();
        let about = (!self.about.text.is_empty()).then(|| {
            let on_open = Rc::new(move |target: &_, _: &mut Window, cx: &mut App| {
                let go = PageEvent::Go(Destination::of(target));
                let _ = linker.update(cx, |_, cx| cx.emit(go));
            });
            rich_text("trailer-text".into(), &self.about, on_open)
                .shortened(px(beside(TEXT, LINES * LINE)), theme.background)
        });
        div()
            .id("trailer")
            .role(Role::Button)
            .aria_label(self.video.title.clone())
            .w_full()
            .pb_4()
            .when(is_large, |row| row.px(px(SIDE)).pt(px(SIDE)).flex())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.end(cx);
                cx.emit(PageEvent::Open(opened.clone()));
            }))
            .child(
                div()
                    .relative()
                    .child(thumbnail(&self.video, self.video.thumbnail.clone(), width, width / ASPECT, radius, theme))
                    .children(picture)
                    .children(sound),
            )
            .child(
                div()
                    .px(px(SIDE))
                    .map(|words| if is_large { words.flex_1().min_w_0().max_w(px(READ)) } else { words.pt(px(SIDE)) })
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(px(14.0))
                    .line_height(px(LINE))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::MEDIUM)
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(self.video.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(self.video.line.clone()),
                    )
                    .children(about),
            )
    }
}
