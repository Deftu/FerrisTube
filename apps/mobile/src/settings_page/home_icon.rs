use std::sync::Arc;

use ferristube_phone_sys::{HomeIcon, change_home_icon, home_icon};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme, white};
use gpui::prelude::*;
use gpui::{
    App, Asset, Context, DevicePixels, Div, ImageCacheError, RenderImage, Role, Stateful, SvgSize, Window, div, img,
    px, rgb, size as size_of,
};

use super::SettingsPage;
use super::rows::SIDE;
use crate::destination::PageEvent;
use crate::letters::Grows;
use crate::press::Touchable;

const LOGO: u32 = 0xf4511e;
const TILE: f32 = 56.0;
const RADIUS: f32 = 14.0;
const ROW: f32 = 80.0;

impl SettingsPage {
    pub(super) fn render_home_icons(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        div().children(HomeIcon::ALL.map(|icon| self.render_home_icon(icon, theme, cx)))
    }

    fn render_home_icon(&self, icon: HomeIcon, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_chosen = self.home_icon == icon;
        div()
            .id(icon.name())
            .role(Role::RadioButton)
            .aria_label(icon.name())
            .aria_selected(is_chosen)
            .w_full()
            .tall(ROW)
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap_4()
            .ripples(theme)
            .child(tile(icon, theme))
            .child(div().flex_1().min_w_0().text_size(px(16.0)).line_height(px(22.0)).child(icon.name()))
            .children(is_chosen.then(|| Icon::Check.view(24.0, theme.text)))
            .on_click(cx.listener(move |this, _, _, cx| this.choose_home_icon(icon, cx)))
    }

    // Only the system knows which one it shows, so the page asks it again after each answer.
    fn choose_home_icon(&mut self, icon: HomeIcon, cx: &mut Context<Self>) {
        if self.home_icon == icon || self.icon_change.is_some() {
            return;
        }
        let answer = change_home_icon(icon);
        self.icon_change = Some(cx.spawn(async move |this, cx| {
            let error = match answer.await {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(format!("{error:#}")),
                Err(_) => Some("there was no answer".to_owned()),
            };
            let _ = this.update(cx, |this, cx| {
                this.icon_change = None;
                this.home_icon = home_icon();
                if let Some(error) = error {
                    log::warn!("the app's icon wasn't changed: {error}");
                    cx.emit(PageEvent::Say("Couldn't change the icon".into()));
                }
                cx.notify();
            });
        }));
    }
}

// As a launcher shows it.
fn tile(icon: HomeIcon, theme: &Theme) -> Div {
    let tile = div().relative().flex_none().size(px(TILE)).rounded(px(RADIUS)).overflow_hidden();
    let plain = |tile: Div| tile.bg(white(1.0)).border_1().border_color(theme.outline);
    let middle = || div().absolute().inset_0().flex().items_center().justify_center();
    match icon {
        HomeIcon::FerrisTube => plain(tile).child(middle().child(Icon::Logo.view(TILE * 0.72, rgb(LOGO)))),
        HomeIcon::YouTube => plain(tile)
            .child(middle().child(Icon::YouTube.view(TILE * 0.68, rgb(BRAND))))
            .child(middle().child(Icon::YouTubePlay.view(TILE * 0.68, white(1.0)))),
        HomeIcon::ClassicTv => {
            let picture = move |window: &mut Window, cx: &mut App| {
                #[expect(clippy::cast_possible_truncation, reason = "a tile has few pixels")]
                let side = (TILE * window.scale_factor()).ceil() as i32;
                window.use_asset::<Television>(&side, cx)
            };
            tile.child(img(picture).size_full())
        }
    }
}

// Drawn at the size it's shown at: scaled down from one large picture, its thin lines would break up.
struct Television;

impl Asset for Television {
    type Source = i32;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(side: i32, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let drawing = renderer.parse_svg(include_bytes!("../../../desktop/assets/classic-tv.svg"))?;
            let side = DevicePixels(side);
            Ok(renderer.render_parsed(&drawing, SvgSize::ExactSize(size_of(side, side)))?)
        }
    }
}
