use std::sync::Arc;

use ferristube_gpui_sys::{ProgramIcon, SYSTEM, set_shortcut_icons, set_window_icon};
use gpui::prelude::*;
use gpui::{
    App, Asset, DevicePixels, Div, ImageCacheError, RenderImage, SvgSize, Window, div, img, px, rgb, size as size_of,
};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::backend::Backend;
use crate::icons::Icon;
use crate::settings::Settings;

const ORANGE: u32 = 0xf4511e;
const RED: u32 = 0xff0033;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum AppIcon {
    #[default]
    FerrisTube,
    YouTube,
    ClassicTv,
}

impl AppIcon {
    pub const ALL: [Self; 3] = [Self::FerrisTube, Self::YouTube, Self::ClassicTv];

    pub fn name(self) -> &'static str {
        match self {
            Self::FerrisTube => "FerrisTube",
            Self::YouTube => "YouTube",
            Self::ClassicTv => "Classic TV",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::FerrisTube => "ferristube",
            Self::YouTube => "youtube",
            Self::ClassicTv => "classic-tv",
        }
    }

    pub fn program_icon(self) -> ProgramIcon {
        ProgramIcon { number: self.number(), picture: self.picture() }
    }

    // Its number inside the executable, which the build script gives it.
    fn number(self) -> u16 {
        match self {
            Self::FerrisTube => 1,
            Self::YouTube => 2,
            Self::ClassicTv => 3,
        }
    }

    // A PNG.
    pub fn picture(self) -> &'static [u8] {
        let icons: &[u8] = match self {
            Self::FerrisTube => include_bytes!("../assets/logo.ico"),
            Self::YouTube => include_bytes!("../assets/youtube.ico"),
            Self::ClassicTv => include_bytes!("../assets/classic-tv.ico"),
        };
        // The biggest one is the last one in the file.
        let start = icons.windows(PNG.len()).rposition(|bytes| bytes == PNG);
        &icons[start.unwrap_or(icons.len())..]
    }

    pub fn view(self, size: f32) -> Div {
        let view = div().relative().flex_none().size(px(size));
        match self {
            Self::FerrisTube => view.child(Icon::Logo.view(size, rgb(ORANGE))),
            Self::YouTube => view
                .child(Icon::YouTube.view(size, rgb(RED)))
                .child(Icon::YouTubePlay.view(size, rgb(0xffffff)).absolute().inset_0()),
            Self::ClassicTv => {
                let picture = move |window: &mut Window, cx: &mut App| {
                    let side = (size * window.scale_factor()).ceil() as i32;
                    window.use_asset::<ClassicTv>(&side, cx)
                };
                view.child(img(picture).size_full())
            }
        }
    }

    // An installer makes shortcuts with the default icon.
    pub fn restore(self, window: &Window, cx: &App) {
        if !SYSTEM.changes_icons {
            return;
        }
        self.show(window);
        if self != Self::default() {
            self.show_on_shortcuts(cx);
        }
    }

    fn show(self, window: &Window) {
        if let Err(error) = set_window_icon(window, self.program_icon()) {
            log::warn!("the window kept its icon: {error:#}");
        }
    }

    pub fn choose(self, window: &Window, cx: &mut App) {
        cx.global_mut::<Settings>().app_icon = self;
        cx.global::<Settings>().save(cx);
        self.show(window);
        self.show_on_shortcuts(cx);
        cx.refresh_windows();
    }

    fn show_on_shortcuts(self, cx: &App) {
        let number = self.number();
        cx.global::<Backend>().forget(async move { spawn_blocking(move || set_shortcut_icons(number)).await? });
    }
}

// Drawn at the size it's shown at: scaled down from one large picture, its thin lines would break up.
struct ClassicTv;

impl Asset for ClassicTv {
    type Source = i32;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(side: i32, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let drawing = renderer.parse_svg(include_bytes!("../assets/classic-tv.svg"))?;
            let side = DevicePixels(side);
            Ok(renderer.render_parsed(&drawing, SvgSize::ExactSize(size_of(side, side)))?)
        }
    }
}

// An icon that this version doesn't have becomes the default one.
impl From<String> for AppIcon {
    fn from(id: String) -> Self {
        Self::ALL.into_iter().find(|icon| icon.id() == id).unwrap_or_default()
    }
}

impl From<AppIcon> for String {
    fn from(icon: AppIcon) -> Self {
        icon.id().to_owned()
    }
}
