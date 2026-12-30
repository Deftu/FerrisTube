use std::cell::Cell;

use ferristube_innertube::{Product, RichText, Shop};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, ImageSource, ObjectFit, SharedString, Stateful, Window, div, img, px};

use super::WatchPage;
use super::details::{Details, heading};
use crate::browser::open_in_browser;
use crate::form::focusable;
use crate::icons::Icon;
use crate::rich_text::rich_text;
use crate::strip::Strip;
use crate::theme::{Theme, white};
use crate::tooltip::tooltip;

const PRODUCT: f32 = 160.0;
const GAP: f32 = 12.0;
const RADIUS: f32 = 12.0;
const EDGE: f32 = 2.0;

// The channel's own store. Everything in it opens in the browser.
pub struct ShopView {
    title: SharedString,
    vendor: Option<SharedString>,
    url: Option<SharedString>,
    notice: Option<Notice>,
    products: Vec<ProductView>,
    strip: Strip,
}

struct Notice {
    label: SharedString,
    text: RichText,
    is_open: Cell<bool>,
}

struct ProductView {
    title: SharedString,
    price: Option<SharedString>,
    vendor: Option<SharedString>,
    button: Option<SharedString>,
    picture: Option<ImageSource>,
    url: SharedString,
}

impl From<Shop> for ShopView {
    fn from(shop: Shop) -> Self {
        Self {
            title: shop.title.into(),
            vendor: shop.vendor.map(Into::into),
            url: shop.url.map(Into::into),
            notice: shop.about.map(|notice| Notice {
                label: notice.label.into(),
                text: notice.text,
                is_open: Cell::new(false),
            }),
            products: shop.products.into_iter().map(Into::into).collect(),
            strip: Strip::default(),
        }
    }
}

impl From<Product> for ProductView {
    fn from(product: Product) -> Self {
        Self {
            title: product.title.into(),
            price: product.price.map(Into::into),
            vendor: product.vendor.map(Into::into),
            button: product.button.map(Into::into),
            picture: product.picture.map(Into::into),
            url: product.url.into(),
        }
    }
}

impl WatchPage {
    pub(super) fn render_shop(
        &self,
        details: &Details,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let shop = details.shop.as_ref()?;
        let theme = cx.global::<Theme>();
        let title = heading(shop.title.clone()).flex_1().min_w_0().truncate();
        let title = match shop.url.clone() {
            Some(url) => focusable("shop", theme)
                .ml(px(-EDGE))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(4.0))
                .hover(|style| style.underline())
                .child(title.flex_initial())
                .child(Icon::External.view(18.0, theme.text_secondary))
                .on_click(move |_, _, cx| open_in_browser(&url, cx))
                .into_any_element(),
            None => title.into_any_element(),
        };
        let hover = theme.chip;
        let help = shop.notice.as_ref().map(|notice| {
            focusable("shop-notice", theme)
                .size(px(36.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hover(move |style| style.bg(hover))
                .aria_label(notice.label.clone())
                .tooltip(tooltip(notice.label.clone()))
                .child(Icon::Help.view(20.0, theme.text_secondary))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_shop_notice(cx)))
        });
        let notice = shop.notice.as_ref().filter(|notice| notice.is_open.get()).map(|notice| {
            let text = rich_text("shop-notice-text".into(), &notice.text, self.opens_links(cx));
            div().p_3().rounded(px(RADIUS)).bg(theme.chip).child(text)
        });
        let vendor = shop.vendor.clone().map(|vendor| div().text_color(theme.text_secondary).child(vendor));
        let products = shop.products.iter().enumerate().map(|(index, product)| product.view(index, theme));
        let size = [width, width - PRODUCT, PRODUCT / 2.0 - 20.0];
        let line = div().ml(px(-EDGE)).gap(px(GAP)).children(products);
        let header = div().flex().items_center().gap_2().child(title).children(help);
        Some(
            div()
                .pt_6()
                .flex()
                .flex_col()
                .gap_2()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(div().child(header).children(vendor))
                .children(notice)
                .child(shop.strip.view("products", line, size, window, cx)),
        )
    }

    fn toggle_shop_notice(&self, cx: &mut Context<Self>) {
        let notice = self.details.as_ref().and_then(|details| details.shop.as_ref()?.notice.as_ref());
        if let Some(notice) = notice {
            notice.is_open.set(!notice.is_open.get());
            cx.notify();
        }
    }
}

impl ProductView {
    fn view(&self, index: usize, theme: &Theme) -> Stateful<Div> {
        let (url, hover) = (self.url.clone(), theme.chip);
        let small = |text: SharedString| {
            div().truncate().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text)
        };
        let button = div()
            .flex()
            .items_center()
            .gap_1()
            .text_color(theme.link)
            .font_weight(FontWeight::MEDIUM)
            .children(self.button.clone())
            .child(Icon::External.view(16.0, theme.link));
        focusable(("product", index), theme)
            .w(px(PRODUCT))
            .flex()
            .flex_col()
            .rounded(px(RADIUS + 2.0))
            .hover(move |style| style.bg(hover))
            // The pictures are made for a white page.
            .child(div().w_full().h(px(PRODUCT - 4.0)).rounded(px(RADIUS)).bg(white(1.0)).children(
                self.picture.clone().map(|picture| {
                    img(picture).size_full().aspect_square().rounded(px(RADIUS)).object_fit(ObjectFit::Contain)
                }),
            ))
            .child(
                div()
                    .p_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .h(px(40.0))
                            .line_clamp(2)
                            .text_ellipsis()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.title.clone()),
                    )
                    .children(self.price.clone().map(|price| div().truncate().child(price)))
                    .children(self.vendor.clone().map(small))
                    .child(button),
            )
            .on_click(move |_, _, cx| open_in_browser(&url, cx))
    }
}
