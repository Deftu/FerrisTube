use std::mem::take;

use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Stateful, div, px, rgb};

use super::controls::button;
use super::layout::Layout;
use super::view::PlayerView;
use crate::browser::open_in_browser;
use crate::icons::Icon;
use crate::theme::white;

const AD_CENTER: &str = "https://myadcenter.google.com/";
const WIDTH: f32 = 360.0;
const MARGIN: f32 = 24.0;

// Why this ad shows, over the ad. It waits while someone reads, as on the website.
#[derive(Default)]
pub struct AdReasons {
    is_open: bool,
    goes_on: bool,
}

impl PlayerView {
    pub(super) fn open_ad_reasons(&mut self, cx: &mut Context<Self>) {
        if !self.ad_reasons.is_open {
            self.ad_reasons = AdReasons { is_open: true, goes_on: self.is_playing() };
            self.set_playing(false, cx);
        }
    }

    pub(super) fn close_ad_reasons(&mut self, cx: &mut Context<Self>) -> bool {
        let AdReasons { is_open, goes_on } = take(&mut self.ad_reasons);
        if is_open && goes_on {
            self.set_playing(true, cx);
        }
        if is_open {
            cx.notify();
        }
        is_open
    }

    pub(super) fn render_ad_reasons(&self, layout: &Layout, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let ad = &self.ads.current.as_ref().filter(|_| self.ad_reasons.is_open && !self.is_small())?.ad;
        let reasons = ad.reasons.as_ref();
        let title = reasons.and_then(|reasons| reasons.title.clone()).unwrap_or_else(|| "Why this ad?".into());
        let lines = reasons.into_iter().flat_map(|reasons| &reasons.lines);
        let lines = lines.map(|line| div().flex().gap_2().child("•").child(div().min_w_0().child(line.clone())));
        let message = match reasons {
            Some(reasons) => reasons.message.clone(),
            None => Some("YouTube didn't say why you see this ad.".into()),
        };
        Some(
            div()
                .id("ad-reasons")
                .absolute()
                .left(px(layout.side))
                .bottom(px(layout.bar + MARGIN))
                .w(px(WIDTH.min(layout.width - 2.0 * layout.side)))
                .max_h(self.area.height - px(layout.bar + 2.0 * MARGIN))
                .overflow_y_scroll()
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .rounded(px(12.0))
                // Over the card of the ad, which would shine through.
                .bg(rgb(0x0f0f0f))
                .text_size(px(14.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(title))
                        .child(
                            button("close-ad-reasons", Icon::Close, word(Word::Close, cx), layout)
                                .tab_index(0)
                                .aria_label(word(Word::Close, cx))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.close_ad_reasons(cx);
                                })),
                        ),
                )
                .children(lines)
                .children(message.map(|message| div().text_color(white(0.8)).child(message)))
                .child(
                    div()
                        .id("ad-center")
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_color(self.dark.link)
                        .hover(|style| style.underline())
                        .focus_visible(|style| style.underline())
                        .child("Open Google's Ad Center")
                        .child(Icon::External.view(16.0, self.dark.link))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                            open_in_browser(AD_CENTER, cx);
                        })),
                ),
        )
    }
}
