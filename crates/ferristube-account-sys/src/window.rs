// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use anyhow::{Context, Result};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::run_return::EventLoopExtRunReturn;
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;
use tao::window::WindowBuilder;
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

use crate::{SignIn, SignInPage};

// The first three are wry's own defaults, which setting any argument replaces. The rest stop
// Google from binding the session to a key that only this webview holds: a bound session stops
// working for the app after a few hours.
#[cfg(windows)]
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,\
                            DeviceBoundSessions,EnableBoundSessionCredentials";

// Runs an event loop that can't share a process with another UI toolkit's.
pub fn sign_in(page: SignInPage) -> Result<SignIn> {
    let mut events = EventLoopBuilder::<()>::with_user_event().build();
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
                let _ = landed.send_event(());
            }
        },
    );
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(BROWSER_ARGS);
    // WebKit there keeps what it knows in the user's own library folder, where nobody would delete it.
    #[cfg(target_os = "macos")]
    let builder = builder.with_incognito(true);
    // A window of Wayland only takes it as a widget.
    #[cfg(target_os = "linux")]
    let webview = builder.build_gtk(window.default_vbox().context("the sign-in window has no room")?);
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window);
    let webview = webview.context("opening the sign-in page")?;

    let mut result = Ok(SignIn::Cancelled);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(()) => match webview.cookies_for_url(&page.landing) {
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
            _ => {}
        }
    });
    result
}
