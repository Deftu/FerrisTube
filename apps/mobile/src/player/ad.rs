use anyhow::{Result, anyhow};
use ferristube_backend::{AudioWish, Hdr, Loaded, Rows, normalization, unless_offline};
use ferristube_innertube::{AdEvent, Av1, BreakPlace, Refused};
use ferristube_links_sys::Registry;
use ferristube_player::{Options, Status};
use ferristube_ui::captions::Captioned;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{Context, FontWeight, Role, div, px, rgb};
use log::Level;
use url::Url;

use super::{Player, Stage};
use crate::connection::Connection;
use crate::letters::Grows;
use crate::press::Touchable;

impl Player {
    pub(super) fn next_ad(&mut self, cx: &mut Context<Self>) {
        let Some(ad) = self.ads.start_next() else {
            self.stage = Stage::Video;
            let place = self.breaks.running.take();
            let goes_on = !self.is_held_back && place != Some(BreakPlace::AfterVideo);
            if let Some(content) = self.content.as_ref().filter(|_| goes_on) {
                content.screen.playback.play();
            }
            if place.is_none() {
                self.start_captions(cx);
                self.grant_captions(cx);
            }
            self.wake(cx);
            return;
        };
        self.stage = Stage::Ad;
        self.hush.ad = self.coming.is_quiet(&ad);
        let (youtube, rows) = (self.backend.youtube.clone(), Connection::limited(self.rows, cx));
        let load = self.backend.run(async move {
            let video_id = ad.video_id.ok_or_else(|| anyhow!("the ad has no video"))?;
            Loaded::load(&youtube, &video_id, Rows::Shown(rows), Hdr::default(), Av1::Auto, &AudioWish::default()).await
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = loaded.and_then(|loaded| this.start_ad(&loaded)) {
                    log::log!(unless_offline(&error, Level::Warn), "an ad didn't load: {error:#}");
                    this.report_ad(AdEvent::Error);
                    // It would refuse the next one as well.
                    if error.downcast_ref::<Refused>().is_some_and(Refused::needs_sign_in) {
                        this.ads.skip_rest();
                    }
                    this.next_ad(cx);
                }
                this.wake(cx);
            });
        }));
        self.wake(cx);
    }

    fn start_ad(&mut self, loaded: &Loaded) -> Result<()> {
        let normalization = normalization(loaded.audio.loudness_db);
        let next = self.content.as_ref().map(|content| content.screen.clone());
        let options = Options {
            start: 0.0,
            playing: !self.is_held_back,
            gain: self.loudness(self.hush.ad) * normalization,
            speed: 1.0,
        };
        let screen = loaded.open(&self.backend, &options, next)?;
        if let Some(ad) = &mut self.ads.current {
            ad.screen = Some(screen);
            ad.normalization = normalization;
        }
        Ok(())
    }

    pub(super) fn report_ad(&self, event: AdEvent) {
        if let Some(running) = &self.ads.current {
            let (youtube, ad) = (self.backend.youtube.clone(), running.ad.clone());
            self.backend.forget(async move {
                youtube.report_ad(&ad, event).await;
                Ok(())
            });
        }
    }

    pub(super) fn tick_ad(&mut self, status: Option<&Status>, cx: &mut Context<Self>) {
        let events = self.ads.current.as_mut().map(|ad| ad.events(status)).unwrap_or_default();
        for &event in &events {
            self.report_ad(event);
        }
        if matches!(events.last(), Some(AdEvent::Complete | AdEvent::Error)) {
            self.next_ad(cx);
        }
    }

    fn skip_ad(&mut self, cx: &mut Context<Self>) {
        let Some(ad) = &self.ads.current else { return };
        let position = ad.screen.as_ref().map_or(0.0, |screen| screen.playback.position());
        if ad.seconds_until_skip(position).is_some_and(|left| left <= 0.0) {
            if ad.has_started {
                self.report_ad(AdEvent::Skip);
            }
            self.next_ad(cx);
        }
    }

    fn visit_advertiser(&mut self, cx: &mut Context<Self>) {
        let url = self.ads.current.as_ref().and_then(|running| Url::parse(running.ad.click_url.as_deref()?).ok());
        let Some(url) = url.filter(|url| matches!(url.scheme(), "http" | "https")) else { return };
        self.report_ad(AdEvent::Click);
        self.set_playing(false, cx);
        if let Err(error) = Registry::SYSTEM.open(&url, None) {
            log::error!("an ad's page wasn't opened: {error:#}");
        }
    }

    // `is_whole` is false for the small player, which has room for the skip button only.
    pub(super) fn render_ad(&self, is_whole: bool, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let running = self.ads.current.as_ref()?;
        let ad = &running.ad;
        let position = running.screen.as_ref().map_or(0.0, |screen| screen.playback.position());
        let left = ad.skip_after.map(|_| running.seconds_until_skip(position).unwrap_or(0.0));
        let skip = left.map(|left| {
            let button = div()
                .id("skip-ad")
                .occlude()
                .tall(36.0)
                .px_3()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(black(0.6))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM);
            if left > 0.0 {
                button.child(self.times.skip.clone())
            } else {
                button
                    .role(Role::Button)
                    .aria_label("Skip")
                    .lights_up_in(white(1.0))
                    .on_click(cx.listener(|this, _, _, cx| this.skip_ad(cx)))
                    .child("Skip")
                    .child(Icon::Next.view(18.0, white(1.0)))
            }
        });
        let visit = ad.click_url.as_ref().filter(|_| is_whole).map(|_| {
            div()
                .id("visit-advertiser")
                .role(Role::Button)
                .occlude()
                .tall(36.0)
                .px_3()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(white(1.0))
                .text_color(rgb(0x0f0f0f))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .on_click(cx.listener(|this, _, _, cx| this.visit_advertiser(cx)))
                .child(self.times.visit.clone())
                .child(Icon::External.view(16.0, rgb(0x0f0f0f)))
        });
        Some(
            div()
                .absolute()
                .left_0()
                .bottom_0()
                .w_full()
                .p_3()
                .pb_4()
                .flex()
                .items_end()
                .justify_between()
                .child(
                    div().min_w_0().flex().flex_col().items_start().gap_2().children(visit).child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(black(0.6))
                            .text_size(px(12.0))
                            .truncate()
                            .child(self.times.ad.clone()),
                    ),
                )
                .children(skip),
        )
    }
}
