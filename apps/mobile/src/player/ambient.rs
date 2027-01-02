use std::time::Duration;

use ferristube_ambient::{Ambient, INFO};
use ferristube_backend::saved_playback::filter;
use ferristube_gpui_sys::{Glow, paint_glow};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Bounds, Context, Pixels, canvas};

use super::page::picture_in;
use super::{Player, Stage};
use crate::sheet::Entry;
use crate::tools::Tools;

fn glow(ambient: &Ambient) -> Glow {
    Glow {
        spread: ambient.spread,
        edge: ambient.edge,
        fade_start: ambient.fade_start,
        fade_curve: ambient.fade_curve,
        blur: ambient.blur,
        fade_time: Duration::from_secs_f32(ambient.fade_time),
        covers_black_bars: ambient.fills_bars,
        brightness: ambient.brightness,
        contrast: ambient.contrast,
        saturation: ambient.saturation,
        opacity: 1.0,
    }
}

impl Player {
    // Not on a light page, whose black text needs it to stay as it is.
    pub(super) fn has_glow(&self, cx: &App) -> bool {
        let is_there = matches!(self.stage, Stage::Video) && self.content.is_some() && !self.zoom.is_on();
        is_there && cx.global::<Theme>().background.r < 0.5 && cx.global::<Tools>().ambient.is_some()
    }

    // The light around the picture, for something that lies behind the video. `place` is where the video is.
    pub(super) fn render_glow(&self, place: Bounds<Pixels>, cx: &App) -> Option<impl IntoElement + use<>> {
        let ambient = cx.global::<Tools>().ambient.filter(|_| self.has_glow(cx))?;
        let (screen, look, glow) = (self.screen()?.clone(), filter(self.look.filters), glow(&ambient));
        let paint = move |_, (), window: &mut _, _: &mut App| {
            let stats = screen.playback.stats();
            if stats.width == 0 || stats.height == 0 || stats.is_sphere {
                return;
            }
            #[expect(clippy::cast_precision_loss, reason = "no video is that large")]
            let aspect = stats.width as f32 / stats.height as f32;
            paint_glow(window, picture_in(place, &stats), aspect, &glow, look, screen);
        };
        Some(canvas(|_, _, _| (), paint).absolute().size_full())
    }

    pub(super) fn ambient_entry(&self, cx: &Context<Self>) -> Entry {
        let is_on = Tools::is_on(&INFO, cx);
        let toggle = Self::act(cx, move |this, cx| {
            Tools::change(&INFO, |choices| choices.is_on = Some(!is_on), cx);
            this.wake(cx);
        });
        Entry::new(Icon::AmbientLight, text::player::AMBIENT_LIGHT.get(), toggle).set_to(if is_on {
            text::common::ON.get()
        } else {
            text::common::OFF.get()
        })
    }
}
