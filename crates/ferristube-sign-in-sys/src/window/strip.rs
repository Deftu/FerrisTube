#[cfg(not(target_os = "linux"))]
use anyhow::{Context, Result};
use ferristube_sign_in_page::Offer;
#[cfg(target_os = "linux")]
use gtk::prelude::*;
#[cfg(target_os = "linux")]
use gtk::{Button, Label, Orientation};
#[cfg(not(target_os = "linux"))]
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::EventLoopProxy;
#[cfg(not(target_os = "linux"))]
use tao::window::Window;
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
#[cfg(not(target_os = "linux"))]
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use super::Told;

#[cfg(not(target_os = "linux"))]
const HEIGHT: f64 = 52.0;

// Of the strip, and of the page below it.
#[cfg(not(target_os = "linux"))]
pub fn places(window: &Window) -> (Rect, Rect) {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let place = |top: f64, height: f64| Rect {
        position: LogicalPosition::new(0.0, top).into(),
        size: LogicalSize::new(size.width, height).into(),
    };
    (place(0.0, HEIGHT), place(HEIGHT, (size.height - HEIGHT).max(0.0)))
}

#[cfg(not(target_os = "linux"))]
pub fn build(offer: &Offer, window: &Window, context: &mut WebContext, proxy: EventLoopProxy<Told>) -> Result<WebView> {
    let [text, button] = [&offer.text, &offer.button].map(|text| escaped(text));
    let page = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>
:root {{ color-scheme: light dark; }}
body {{ margin: 0; height: 100vh; box-sizing: border-box; padding: 0 16px; display: flex; align-items: center;
  justify-content: space-between; gap: 12px; font: 13px system-ui, sans-serif; user-select: none; cursor: default;
  background: light-dark(#f2f2f2, #212121); color: light-dark(#0f0f0f, #f1f1f1); }}
button {{ flex: none; height: 32px; padding: 0 14px; border: 0; border-radius: 16px; font: inherit; font-weight: 600;
  background: light-dark(#0f0f0f, #f1f1f1); color: light-dark(#fff, #0f0f0f); }}
</style></head><body><span>{text}</span><button onclick="window.ipc.postMessage('browser')">{button}</button></body></html>"#
    );
    let builder = WebViewBuilder::new_with_web_context(context)
        .with_html(page)
        .with_bounds(places(window).0)
        .with_focused(false)
        .with_ipc_handler(move |_| {
            let _ = proxy.send_event(Told::UseBrowser);
        });
    // Both have to be the same, because they share a folder.
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(super::BROWSER_ARGS);
    #[cfg(target_os = "macos")]
    let builder = builder.with_incognito(true);
    builder.build_as_child(window).context("opening the strip above the sign-in page")
}

#[cfg(not(target_os = "linux"))]
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "linux")]
pub fn build(offer: &Offer, room: &gtk::Box, proxy: EventLoopProxy<Told>) {
    let strip = gtk::Box::new(Orientation::Horizontal, 12);
    strip.set_border_width(8);
    let button = Button::with_label(&offer.button);
    button.connect_clicked(move |_| {
        let _ = proxy.send_event(Told::UseBrowser);
    });
    strip.pack_start(&Label::new(Some(&offer.text)), false, false, 8);
    strip.pack_end(&button, false, false, 0);
    room.pack_start(&strip, false, false, 0);
    strip.show_all();
}
