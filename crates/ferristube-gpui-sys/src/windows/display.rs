mod light;
mod notices;

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::thread::spawn;

use anyhow::{Context, Result};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{App, Window};
use gpui_renderer_d3d11::{display_light, set_display_light};
use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PBT_APMPOWERSTATUSCHANGE, PM_NOREMOVE, PM_REMOVE, PeekMessageW,
    PostThreadMessageW, WM_APP, WM_DISPLAYCHANGE, WM_NCDESTROY, WM_POWERBROADCAST, WM_WINDOWPOSCHANGED,
};

use self::light::lights;
use self::notices::Notices;
use super::on_top::handle;

const SUBCLASS: usize = 4;
const LOOK: u32 = WM_APP;

// Asking Windows about its displays can take longer than a frame, so a thread of its own does it.
static WATCHER: OnceLock<Option<u32>> = OnceLock::new();
static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());

struct Watched {
    window: isize,
    changes: UnboundedSender<()>,
}

// Keeps up with what the window's display can show, and draws the window again when that changes. Windows says so when
// the window goes to another display, when HDR is switched, and when the brightness of SDR is changed.
pub fn watch_display(window: &Window, cx: &App) {
    let Some(watched) = handle(window) else { return };
    let (changes, mut heard) = unbounded();
    WATCHED.lock().push(Watched { window: watched.0 as isize, changes });
    let last = Box::into_raw(Box::new(monitor(watched)));
    // SAFETY: GPUI's window is alive while it's borrowed, and belongs to this thread. The window procedure frees `last`
    // when the window is destroyed.
    unsafe {
        if !SetWindowSubclass(watched, Some(procedure), SUBCLASS, last as usize).as_bool() {
            drop(Box::from_raw(last));
        }
    }
    look();
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        while heard.next().await.is_some() {
            if window.update(cx, |_, window, _| window.refresh()).is_err() {
                break;
            }
        }
    })
    .detach();
}

// Whether the window's display is in HDR mode, as far as that's known by now.
pub fn shows_hdr(window: &Window) -> bool {
    handle(window).is_some_and(|window| display_light(window.0 as isize).is_some())
}

fn monitor(window: HWND) -> HMONITOR {
    // SAFETY: this fails without harm if the window is gone by now.
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    last: usize,
) -> LRESULT {
    let last = last as *mut HMONITOR;
    match message {
        WM_DISPLAYCHANGE => look(),
        // On battery, Windows can switch HDR off.
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE => look(),
        WM_WINDOWPOSCHANGED => {
            let now = monitor(window);
            // SAFETY: `last` lives until the window is destroyed, and only this thread uses it.
            if unsafe { last.replace(now) } != now {
                look();
            }
        }
        WM_NCDESTROY => {
            WATCHED.lock().retain(|watched| watched.window != window.0 as isize);
            set_display_light(window.0 as isize, None);
            // SAFETY: this is the window's last message, so nothing uses `last` after it.
            unsafe {
                let _ = RemoveWindowSubclass(window, Some(procedure), SUBCLASS);
                drop(Box::from_raw(last));
            }
        }
        _ => {}
    }
    // SAFETY: the message is passed on as it came.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

fn look() {
    let watcher = WATCHER.get_or_init(|| {
        let (ready, is_ready) = channel();
        spawn(move || {
            if let Err(error) = watch(&ready) {
                log::error!("nobody watches the displays: {error:#}");
            }
        });
        is_ready.recv().ok()
    });
    if let Some(thread) = *watcher {
        post_look(thread);
    }
}

fn post_look(thread: u32) {
    // SAFETY: the message carries no pointer, and this fails without harm if the thread is gone.
    if let Err(error) = unsafe { PostThreadMessageW(thread, LOOK, WPARAM(0), LPARAM(0)) } {
        log::warn!("the displays aren't looked at: {error}");
    }
}

fn watch(ready: &Sender<u32>) -> Result<()> {
    let mut message = MSG::default();
    // SAFETY: `message` outlives the calls. The first one gives this thread a message queue.
    let thread = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        GetCurrentThreadId()
    };
    ready.send(thread).context("nobody waits for the displays")?;
    let mut notices = Notices::start(move || post_look(thread))
        .inspect_err(|error| log::info!("Windows doesn't tell when a display changes its brightness: {error:#}"))
        .ok();
    // SAFETY: as above.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message != LOOK || !message.hwnd.is_invalid() {
            // SAFETY: as above.
            unsafe { DispatchMessageW(&message) };
            continue;
        }
        // One change often comes with several messages.
        // SAFETY: as above.
        while unsafe { PeekMessageW(&mut message, None, LOOK, LOOK, PM_REMOVE) }.as_bool() {}
        if let Err(error) = update(notices.as_mut()) {
            log::warn!("the displays don't say what they can show: {error:#}");
        }
    }
    Ok(())
}

fn update(notices: Option<&mut Notices>) -> Result<()> {
    let lights = lights()?;
    let mut monitors = Vec::new();
    for watched in &*WATCHED.lock() {
        let monitor = monitor(HWND(watched.window as *mut _));
        monitors.push(monitor);
        let light = lights.iter().find(|(of, _)| *of == monitor).map(|(_, light)| *light);
        if display_light(watched.window) != light {
            log::info!("the window's display: {light:?}");
            set_display_light(watched.window, light);
            let _ = watched.changes.unbounded_send(());
        }
    }
    if let Some(notices) = notices {
        notices.follow(&monitors);
    }
    Ok(())
}
