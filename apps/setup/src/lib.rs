mod bar;
mod colors;
mod deed;
mod left;
mod light;
mod page;
mod parts;
mod window;
mod words;

use std::mem::replace;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use ferristube_look::fonts;
use ferristube_look::icons::Assets;
use ferristube_setup_sys::{Desk, End, Engine, desk};
use gpui::{App, Feel, Task};
use gpui_platform::application;

use crate::window::SetupWindow;

const FRAME: Duration = Duration::from_micros(16_667);

// Shows the window until it closes, and tells how the work ended.
pub fn run(engine: Arc<dyn Engine>) -> Result<End> {
    let end = Arc::new(Mutex::new(End::Cancelled));
    let opened = Arc::new(Mutex::new(Ok(())));
    let (kept, failed) = (end.clone(), opened.clone());
    application().with_assets(Assets).run(move |cx| {
        let window = open(engine, desk, kept, cx);
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                *failed.lock().unwrap_or_else(PoisonError::into_inner) = Err(error);
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    replace(&mut *opened.lock().unwrap_or_else(PoisonError::into_inner), Ok(()))?;
    let end = end.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(end.clone())
}

// `desk` is asked again whenever somebody comes back to the window.
pub fn open(engine: Arc<dyn Engine>, desk: fn() -> Desk, end: Arc<Mutex<End>>, cx: &mut App) -> Task<Result<()>> {
    fonts::load(cx);
    // The processor has files to unpack, and without a graphics card it also has to draw.
    cx.set_feel(Feel { frame_interval: Some(FRAME), ..*cx.feel() });
    SetupWindow::open(engine, desk, end, cx)
}
