// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

mod strip;

use anyhow::{Context, Result};
#[cfg(target_os = "macos")]
use ferristube_sign_in_page::is_sent_to;
use ferristube_sign_in_page::{SignIn, SignInPage};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::run_return::EventLoopExtRunReturn;
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;
use tao::window::WindowBuilder;
#[cfg(target_os = "macos")]
use url::Url;
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
use wry::cookie::Cookie;
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

enum Told {
    Landed,
    UseBrowser,
}

// The first three are wry's own defaults, which setting any argument replaces. The rest stop
// Google from binding the session to a key that only this webview holds: a bound session stops
// working for the app after a few hours.
#[cfg(windows)]
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,\
                            DeviceBoundSessions,EnableBoundSessionCredentials";

// Runs an event loop that can't share a process with another UI toolkit's.
pub fn sign_in(page: SignInPage) -> Result<SignIn> {
    let mut events = EventLoopBuilder::<Told>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(&page.title)
        .with_inner_size(LogicalSize::new(480.0, 720.0))
        .build(&events)
        .context("opening the sign-in window")?;

    let landed = events.create_proxy();
    let landing = page.landing.clone();
    let mut context = WebContext::new(Some(page.profile));
    let builder = WebViewBuilder::new_with_web_context(&mut context).with_url(&page.start).with_on_page_load_handler(
        move |event, url| {
            if matches!(event, PageLoadEvent::Finished) && url.starts_with(&landing) {
                let _ = landed.send_event(Told::Landed);
            }
        },
    );
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(BROWSER_ARGS);
    // WebKit there keeps what it knows in the user's own library folder, where nobody would delete it.
    #[cfg(target_os = "macos")]
    let builder = builder.with_incognito(true);
    #[cfg(not(target_os = "linux"))]
    let builder = if page.offer.is_some() { builder.with_bounds(strip::places(&window).1) } else { builder };
    // A window of Wayland only takes it as a widget.
    #[cfg(target_os = "linux")]
    let webview = {
        let room = window.default_vbox().context("the sign-in window has no room")?;
        if let Some(offer) = &page.offer {
            strip::build(offer, room, events.create_proxy());
        }
        builder.build_gtk(room)
    };
    #[cfg(not(target_os = "linux"))]
    let webview = if page.offer.is_some() { builder.build_as_child(&window) } else { builder.build(&window) };
    let webview = webview.context("opening the sign-in page")?;
    #[cfg(not(target_os = "linux"))]
    let strip = match &page.offer {
        Some(offer) => {
            let strip = strip::build(offer, &window, &mut context, events.create_proxy())?;
            // A page that doesn't fill the window doesn't get the keyboard by itself.
            let _ = webview.focus();
            Some(strip)
        }
        None => None,
    };

    let mut result = Ok(SignIn::Cancelled);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Told::UseBrowser) => {
                result = Ok(SignIn::UseBrowser);
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(Told::Landed) => match cookies_for(&webview, &page.landing) {
                Ok(cookies) if cookies.iter().any(|cookie| cookie.name() == page.proof_cookie) => {
                    let pairs: Vec<_> = cookies.iter().map(|c| format!("{}={}", c.name(), c.value())).collect();
                    result = Ok(SignIn::Cookies(pairs.join("; ")));
                    *flow = ControlFlow::Exit;
                }
                Ok(_) => {}
                Err(error) => {
                    result = Err(error).context("reading the sign-in cookies");
                    *flow = ControlFlow::Exit;
                }
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            // Below the strip, the page doesn't get the keyboard back by itself after another window had it.
            #[cfg(windows)]
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } if strip.is_some() => {
                let _ = webview.focus();
            }
            #[cfg(not(target_os = "linux"))]
            Event::WindowEvent { event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }, .. } => {
                if let Some(strip) = &strip {
                    let (top, rest) = strip::places(&window);
                    let _ = strip.set_bounds(top).and_then(|()| webview.set_bounds(rest));
                }
            }
            _ => {}
        }
    });
    result
}

#[cfg(not(target_os = "macos"))]
fn cookies_for(webview: &WebView, page: &str) -> Result<Vec<Cookie<'static>>> {
    Ok(webview.cookies_for_url(page)?)
}

// `cookies_for_url` leaves out those of the domain above there, and Google's sign-in is among them.
#[cfg(target_os = "macos")]
fn cookies_for(webview: &WebView, page: &str) -> Result<Vec<Cookie<'static>>> {
    let page = Url::parse(page)?;
    let mut cookies = webview.cookies()?;
    cookies
        .retain(|cookie| cookie.domain().is_some_and(|domain| is_sent_to(&page, domain, cookie.path().unwrap_or("/"))));
    Ok(cookies)
}
