use anyhow::Result;
use ferristube_gpui_sys::{bring_to_front, is_window_hidden};
use ferristube_tray_sys::{Labels, Pick, Tray, TrayIcon};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::prelude::*;
use gpui::{AnyWindowHandle, App, Context, Entity, Global, Subscription, Task, Window};

use crate::app_icon::AppIcon;
use crate::root::Root;
use crate::settings::Settings;

pub const IS_SUPPORTED: bool = Tray::IS_SUPPORTED;

// Goes on without the window once that is closed, as an icon beside the clock.
pub struct Background {
    window: AnyWindowHandle,
    // Nothing while there should be no icon.
    wanted: Option<AppIcon>,
    shown: Option<AppIcon>,
    tray: Option<Tray>,
    change: Option<Task<()>>,
    picks: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

struct Handle {
    _background: Entity<Background>,
}

impl Global for Handle {}

impl Background {
    pub fn start(window: &mut Window, cx: &mut Context<Root>) {
        let main = window.window_handle();
        let background = cx.new(|cx| {
            let mut this = Self {
                window: main,
                wanted: None,
                shown: None,
                tray: None,
                change: None,
                picks: None,
                _subscriptions: [
                    cx.observe_global::<Settings>(Self::follow_settings),
                    cx.on_app_quit(|this, _| {
                        this.change = None;
                        let tray = this.tray.take();
                        async move {
                            let _until_the_end = tray;
                        }
                    }),
                ],
            };
            this.follow_settings(cx);
            this
        });
        let (root, this) = (cx.weak_entity(), background.clone());
        window.on_window_should_close(cx, move |window, cx| {
            // Without the icon, nobody would find the way back.
            if this.read(cx).tray.is_none() {
                return true;
            }
            root.update(cx, |root, cx| root.hide(window, cx)).is_err()
        });
        cx.set_global(Handle { _background: background });
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let settings = cx.global::<Settings>();
        let wanted = (settings.keeps_running && IS_SUPPORTED).then_some(settings.app_icon);
        if wanted == self.wanted {
            return;
        }
        self.wanted = wanted;
        if wanted.is_none() {
            self.show_window(cx);
        }
        // Windows can call back into GPUI while it changes the icon, so nothing is borrowed meanwhile.
        if self.change.is_none() {
            self.change = Some(cx.spawn(async move |this, cx| {
                while let Ok(Some((tray, wanted))) = this.update(cx, Self::next_change) {
                    let changed = change(tray, wanted);
                    if this.update(cx, |this, cx| this.on_changed(changed, wanted, cx)).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    fn next_change(&mut self, _: &mut Context<Self>) -> Option<(Option<Tray>, Option<AppIcon>)> {
        if self.shown == self.wanted {
            self.change = None;
            return None;
        }
        Some((self.tray.take(), self.wanted))
    }

    fn on_changed(&mut self, changed: Result<Changed>, wanted: Option<AppIcon>, cx: &mut Context<Self>) {
        self.shown = wanted;
        match changed {
            Ok((tray, picks)) => {
                self.tray = tray;
                if let Some(picks) = picks {
                    self.listen(picks, cx);
                }
            }
            Err(error) => {
                log::error!("there is no icon beside the clock: {error:#}");
                self.show_window(cx);
            }
        }
    }

    fn listen(&mut self, mut picks: UnboundedReceiver<Pick>, cx: &Context<Self>) {
        let window = self.window;
        self.picks = Some(cx.spawn(async move |_, cx| {
            while let Some(pick) = picks.next().await {
                let _ = window.update(cx, |_, window, cx| match pick {
                    Pick::Open => bring_to_front(window, cx),
                    Pick::Quit => window.remove_window(),
                });
            }
        }));
    }

    fn show_window(&self, cx: &mut App) {
        let window = self.window;
        // The settings can change while the window is borrowed.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                if is_window_hidden(window) {
                    bring_to_front(window, cx);
                }
            });
        });
    }
}

// The icon, and what is picked there if it's a new one.
type Changed = (Option<Tray>, Option<UnboundedReceiver<Pick>>);

fn change(tray: Option<Tray>, wanted: Option<AppIcon>) -> Result<Changed> {
    let Some(icon) = wanted else { return Ok((None, None)) };
    let icon = icon.program_icon();
    let icon = TrayIcon { number: icon.number, picture: icon.picture };
    if let Some(tray) = tray {
        if let Err(error) = tray.set_icon(icon) {
            log::warn!("the icon beside the clock stayed the same: {error:#}");
        }
        return Ok((Some(tray), None));
    }
    let labels = Labels { name: "FerrisTube", open: "Open FerrisTube", quit: "Quit FerrisTube" };
    let (tray, picks) = Tray::show(&labels, icon)?;
    Ok((Some(tray), Some(picks)))
}
