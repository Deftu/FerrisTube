use std::f32::consts::TAU;
use std::time::Duration;

use anyhow::Result;
use ferristube_gpui_sys::Progress;
use gpui::prelude::*;
use gpui::{
    App, BorderStyle, Bounds, Context, Entity, Hsla, MouseButton, Path, PathBuilder, Pixels, SharedString,
    Subscription, Task, Window, canvas, div, outline, point, px, rgb,
};

use crate::downloads::{RoundDone, Total};
use crate::downloads_panel::DownloadsPanel;
use crate::icons::Icon;
use crate::theme::{BRAND, Theme};
use crate::top_bar::round_button;

const RING: f32 = 2.5;
const DOT: f32 = 8.0;
const TICK: Duration = Duration::from_secs(2);

// Its own view, so that a new number draws nothing else again.
pub struct DownloadsButton {
    total: Entity<Total>,
    panel: Entity<DownloadsPanel>,
    // Shows a tick for a moment.
    tick: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl DownloadsButton {
    pub fn new(panel: Entity<DownloadsPanel>, cx: &mut Context<Self>) -> Self {
        let total = Total::of(cx);
        let subscriptions = [
            cx.observe(&total, |_, _, cx| cx.notify()),
            cx.subscribe(&total, |this, _, _: &RoundDone, cx| {
                this.tick = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(TICK).await;
                    let _ = this.update(cx, |this, cx| {
                        this.tick = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            }),
        ];
        Self { total, panel, tick: None, _subscriptions: subscriptions }
    }
}

impl Render for DownloadsButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let total = self.total.read(cx);
        let ring = match total.progress() {
            Progress::None | Progress::Failed(_) => None,
            Progress::Unknown => Some((0, theme.link)),
            Progress::Running(percent) => Some((percent, theme.link)),
            Progress::Paused(percent) => Some((percent, theme.text_secondary)),
        };
        let is_ticked = self.tick.is_some() && ring.is_none();
        let icon = if is_ticked { Icon::DownloadDone } else { Icon::Download };
        let name = words(total);
        let track = theme.chip_hover;
        let panel = self.panel.clone();
        round_button("downloads-button", icon, name.clone(), theme)
            .rounded_full()
            .aria_label(name)
            .children(ring.map(|(percent, color)| render_ring(percent, color.into(), track.into())))
            .when(total.unseen() > 0, |button| {
                let dot = div().absolute().top(px(5.0)).right(px(5.0)).size(px(DOT));
                button.child(dot.rounded_full().bg(rgb(BRAND)))
            })
            // The keys go on working for the page after a click.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| panel.update(cx, |panel, cx| panel.toggle(window, cx)))
    }
}

fn words(total: &Total) -> SharedString {
    let videos = || match total.active() {
        1 => "1 video".to_owned(),
        count => format!("{count} videos"),
    };
    match (total.progress(), total.unseen()) {
        (Progress::Running(percent), _) => format!("Downloading {}, {percent}%", videos()).into(),
        (Progress::Unknown, _) => format!("Downloading {}", videos()).into(),
        (Progress::Paused(percent), _) => format!("Downloads paused at {percent}%").into(),
        (_, 0) => "Downloads".into(),
        (_, 1) => "A download failed".into(),
        (_, count) => format!("{count} downloads failed").into(),
    }
}

fn render_ring(percent: u8, color: Hsla, track: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let circle = outline(bounds, track, BorderStyle::Solid);
        window.paint_quad(circle.corner_radii(bounds.size.width / 2.0).border_widths(px(RING)));
        match arc(bounds, percent) {
            Ok(Some(arc)) => window.paint_path(arc, color),
            Ok(None) => {}
            Err(error) => log::warn!("the ring of the downloads: {error:#}"),
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset(px(1.0))
}

// Clockwise from the top.
fn arc(bounds: Bounds<Pixels>, percent: u8) -> Result<Option<Path>> {
    if percent == 0 {
        return Ok(None);
    }
    let radius = (bounds.size.width - px(RING)) / 2.0;
    let center = bounds.center();
    // A whole circle would end where it starts, which draws nothing.
    let (sin, cos) = (TAU * f32::from(percent.min(99)) / 100.0).sin_cos();
    let mut path = PathBuilder::stroke(px(RING));
    path.move_to(point(center.x, center.y - radius));
    path.arc_to(
        point(radius, radius),
        px(0.0),
        percent > 50,
        true,
        point(center.x + radius * sin, center.y - radius * cos),
    );
    path.build().map(Some)
}
