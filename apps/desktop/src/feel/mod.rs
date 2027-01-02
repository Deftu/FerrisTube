mod choice;
mod meter;
mod saved;
mod startup;

use std::time::Duration;

use ferristube_gpui_sys::{
    BatteryWatch, Showing, WindowPlace, are_animations_on, has_own_shape, keep_on_top, screen_room, set_smallest_size,
    show_window,
};
use ferristube_links_sys::Registry;
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{AnyWindowHandle, App, Context, Entity, Global, Pixels, Size, Subscription, Task, Window, px, size};

pub use self::meter::FrameMeter;
pub use self::saved::{
    Animations, FRAME_RATES, FrameRate, OpensAs, PerRow, SCROLL_SPEEDS, SEE_THROUGH, SIZES, SPEEDS, SavedFeel,
    TOOLTIP_DELAYS, place,
};
use self::startup::Startup;
pub use self::startup::{START_FLAG, forget_start};
use crate::background::IS_SUPPORTED as CAN_RUN_IN_BACKGROUND;
use crate::motion::set_speed;
use crate::on_top::is_on_top;
use crate::player::Zoom;
use crate::settings::Settings;

// In its usual size, everything still has its place in a window like this.
pub const SMALLEST_WINDOW: Size<Pixels> = Size { width: px(720.0), height: px(480.0) };
// After the last change of the window's place.
const SETTLE: Duration = Duration::from_millis(500);

// Does what was chosen for the app's look, its movement and its window.
pub struct Feel {
    window: AnyWindowHandle,
    applied: Applied,
    startup: Startup,
    is_on_battery: bool,
    battery: Option<(BatteryWatch, Task<()>)>,
    settle: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

#[derive(Clone, PartialEq)]
struct Applied {
    saved: SavedFeel,
    keeps_running: bool,
}

struct Handle {
    _feel: Entity<Feel>,
}

impl Global for Handle {}

impl Feel {
    // Goes before the first window.
    pub fn prepare(cx: &mut App) {
        let saved = cx.global::<Settings>().feel.clone();
        follow(&saved, false, cx);
    }

    // How the window opens: whether it shows at once, or only with `place`.
    pub fn is_shown_at_once(is_hidden: bool, cx: &App) -> bool {
        let saved = &cx.global::<Settings>().feel;
        // A window that opens without showing forgets the size it was asked for.
        let has_usual_size = match saved.opens_as {
            OpensAs::Usual => true,
            OpensAs::AsLeft => saved.window.is_none(),
            OpensAs::Maximized => false,
        };
        !is_hidden && has_usual_size
    }

    pub fn place(window: &mut Window, showing: Showing, cx: &App) {
        let saved = &cx.global::<Settings>().feel;
        let place = saved.window.filter(|_| saved.opens_as == OpensAs::AsLeft);
        show_window(window, place, saved.opens_as == OpensAs::Maximized, showing, cx);
    }

    pub fn start(registry: Registry, window: &mut Window, cx: &mut App) {
        FrameMeter::start(window, cx);
        let handle = window.window_handle();
        let feel = cx.new(|cx| {
            let mut this = Self {
                window: handle,
                applied: Applied::now(cx),
                startup: Startup::new(registry),
                is_on_battery: false,
                battery: None,
                settle: None,
                _subscriptions: [
                    cx.observe_global::<Settings>(Self::follow_settings),
                    cx.observe_window_activation(window, |this, window, cx| {
                        // They may come back from Windows' settings.
                        if window.is_window_active() {
                            follow(&this.applied.saved, this.is_on_battery, cx);
                        }
                    }),
                    cx.observe_window_bounds(window, |this, _, cx| this.on_moved(cx)),
                ],
            };
            this.watch_battery(cx);
            this.start_up(cx);
            this
        });
        let applied = feel.read(cx).applied.clone();
        fit(applied.saved.scale(), window, cx);
        if applied.saved.stays_on_top {
            keep_on_top(window, true);
        }
        cx.set_global(Handle { _feel: feel });
    }

    fn start_up(&self, cx: &mut Context<Self>) {
        if !self.applied.starts() {
            return self.startup.set(false, false, cx);
        }
        let is_blocked = self.startup.is_blocked(cx);
        cx.spawn(async move |this, cx| {
            let is_blocked = is_blocked.await;
            let _ = this.update(cx, |this, cx| {
                if is_blocked {
                    let settings = cx.global_mut::<Settings>();
                    settings.feel.starts_with_windows = false;
                    cx.global::<Settings>().save(cx);
                } else if this.applied.starts() {
                    this.startup.set(true, false, cx);
                }
            });
        })
        .detach();
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let new = Applied::now(cx);
        if new == self.applied {
            return;
        }
        let old = std::mem::replace(&mut self.applied, new);
        let new = &self.applied;
        if old.starts() != new.starts() {
            self.startup.set(new.starts(), new.starts(), cx);
        }
        if old.saved.scale() != new.saved.scale() || old.saved.stays_on_top != new.saved.stays_on_top {
            let (window, saved) = (self.window, new.saved.clone());
            let has_turned = old.saved.stays_on_top != saved.stays_on_top;
            // The settings can change while the window is borrowed.
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    fit(saved.scale(), window, cx);
                    if has_turned {
                        keep_on_top(window, is_on_top(cx));
                    }
                });
            });
        }
        if new.saved.opens_as == OpensAs::AsLeft && old.saved.opens_as != OpensAs::AsLeft {
            self.on_moved(cx);
        }
        self.watch_battery(cx);
        follow(&self.applied.saved, self.is_on_battery, cx);
        cx.refresh_windows();
    }

    fn watch_battery(&mut self, cx: &mut Context<Self>) {
        if !self.applied.saved.slows_on_battery {
            self.battery = None;
            self.is_on_battery = false;
        } else if self.battery.is_none() {
            match BatteryWatch::start() {
                Ok((watch, mut changes)) => {
                    let task = cx.spawn(async move |this, cx| {
                        while let Some(is_on) = changes.next().await {
                            if this.update(cx, |this, cx| this.set_on_battery(is_on, cx)).is_err() {
                                break;
                            }
                        }
                    });
                    self.battery = Some((watch, task));
                }
                Err(error) => log::warn!("nobody tells whether the computer runs on battery: {error:#}"),
            }
        }
    }

    fn set_on_battery(&mut self, is_on: bool, cx: &mut Context<Self>) {
        self.is_on_battery = is_on;
        follow(&self.applied.saved, is_on, cx);
    }

    fn on_moved(&mut self, cx: &mut Context<Self>) {
        let window = self.window;
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.on_settled(window, cx));
            });
        }));
    }

    fn on_settled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On its way into or out of full screen, the window has the size of neither.
        if Zoom::look(cx).is_some() {
            return self.on_moved(cx);
        }
        self.settle = None;
        // Another screen can have less room.
        fit(self.applied.saved.scale(), window, cx);
        self.keep_place(window, cx);
    }

    fn keep_place(&mut self, window: &Window, cx: &mut Context<Self>) {
        // While all of the window is a video, its size says nothing about the next start.
        let is_usual =
            !window.is_fullscreen() && !has_own_shape(window) && window.viewport_size().width >= SMALLEST_WINDOW.width;
        if self.applied.saved.opens_as != OpensAs::AsLeft || !is_usual {
            return;
        }
        let place = WindowPlace::of(window);
        if place.is_some() && place != self.applied.saved.window {
            self.applied.saved.window = place;
            cx.global_mut::<Settings>().feel.window = place;
            cx.global::<Settings>().save(cx);
        }
    }
}

impl Applied {
    fn now(cx: &App) -> Self {
        let settings = cx.global::<Settings>();
        Self { saved: settings.feel.clone(), keeps_running: settings.keeps_running && CAN_RUN_IN_BACKGROUND }
    }

    // Without the icon beside the clock, nobody would find a hidden window.
    fn starts(&self) -> bool {
        self.saved.starts_with_windows && self.keeps_running
    }
}

fn follow(saved: &SavedFeel, is_on_battery: bool, cx: &mut App) {
    let snapshot = saved.snapshot(is_on_battery);
    set_speed(snapshot.animation_speed);
    cx.set_feel(snapshot);
    let is_on_in_system = saved.animations != Animations::System || are_animations_on();
    cx.set_reduce_motion(saved.reduces_motion(is_on_in_system));
}

// Everything keeps enough room, on any screen.
fn fit(scale: f32, window: &mut Window, cx: &mut App) {
    let (width, height) = (f32::from(SMALLEST_WINDOW.width), f32::from(SMALLEST_WINDOW.height));
    let largest = screen_room(window).map_or(scale, |(across, down)| (across / width).min(down / height).max(1.0));
    let scale = scale.min(largest);
    if scale != window.ui_scale() {
        window.set_ui_scale(scale, cx);
        set_smallest_size(window, size(px(width * scale), px(height * scale)), cx);
    }
}
