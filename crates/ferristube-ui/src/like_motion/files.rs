use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use ferristube_backend::{Backend, unless_offline};
use ferristube_lottie::{Animation, Area};
use futures::AsyncReadExt;
use gpui::http_client::{AsyncBody, HttpClient};
use gpui::{App, Global, SharedString};
use log::Level;

// Every topic has one for a light page and one for a dark one.
const MOST: usize = 6;
const LARGEST: u64 = 512 << 10;
// It can have failed because of the connection.
const RETRY_AFTER: Duration = Duration::from_secs(60);

// What is drawn of the icon of a liked video, in shares of its size.
const ICON: Area = Area { left: 0.083, top: 0.066, right: 0.958, bottom: 0.875 };
// How large a whole picture may be beside the icon. YouTube's are twice as large.
const SIDES: (f32, f32) = (1.0, 3.0);
const USUAL_SIDE: f32 = 2.0;

// YouTube's animations for a like, which are loaded while the page of a video shows.
#[derive(Default)]
pub struct LikeAnimations(RefCell<Files>);

impl Global for LikeAnimations {}

#[derive(Default)]
struct Files {
    known: HashMap<SharedString, File>,
    uses: u64,
}

struct File {
    state: State,
    last_use: u64,
}

enum State {
    Loading,
    Ready(Arc<Ready>),
    Failed(Instant),
}

pub struct Ready {
    pub animation: Animation,
    // How large its pictures are, and where they begin, in sizes of the icon. At the end, its thumb is where ours is.
    pub side: f32,
    pub left: f32,
    pub top: f32,
}

impl LikeAnimations {
    pub fn start(cx: &mut App) {
        cx.set_global(Self::default());
    }

    // Nothing while it loads.
    pub(super) fn get(address: &SharedString, cx: &App) -> Option<Arc<Ready>> {
        let mut files = cx.try_global::<Self>()?.0.borrow_mut();
        files.uses += 1;
        let uses = files.uses;
        if let Some(file) = files.known.get_mut(address) {
            file.last_use = uses;
            match &file.state {
                State::Ready(ready) => return Some(ready.clone()),
                State::Failed(since) if since.elapsed() > RETRY_AFTER => {}
                State::Loading | State::Failed(_) => return None,
            }
        }
        files.known.insert(address.clone(), File { state: State::Loading, last_use: uses });
        if files.known.len() > MOST {
            let oldest = files.known.iter().min_by_key(|(_, file)| file.last_use).map(|(address, _)| address.clone());
            oldest.and_then(|address| files.known.remove(&address));
        }
        load(address.clone(), cx);
        None
    }
}

fn load(address: SharedString, cx: &App) {
    let (client, backend) = (cx.http_client(), cx.global::<Backend>().clone());
    cx.spawn(async move |cx| {
        let loaded = async {
            let wanted = address.clone();
            let file = backend.run(async move { fetch(&*client, &wanted).await }).await?;
            backend.run_blocking(move || Ready::read(&file)).await
        };
        let state = match loaded.await {
            Ok(ready) => State::Ready(Arc::new(ready)),
            Err(error) => {
                let level = unless_offline(&error, Level::Warn);
                log::log!(level, "a like has the plain animation, as YouTube's can't be used: {error:#}");
                State::Failed(Instant::now())
            }
        };
        cx.update(|cx| {
            // Another one can have taken its place.
            if let Some(file) = cx.global::<LikeAnimations>().0.borrow_mut().known.get_mut(&address) {
                file.state = state;
            }
        });
    })
    .detach();
}

async fn fetch(client: &dyn HttpClient, address: &str) -> Result<Vec<u8>> {
    let mut response = client.get(address, AsyncBody::empty(), true).await?;
    ensure!(response.status().is_success(), "the answer was {}", response.status());
    let mut file = Vec::new();
    response.body_mut().take(LARGEST + 1).read_to_end(&mut file).await?;
    Ok(file)
}

impl Ready {
    // Draws a few pictures, so that one that fails does it now.
    fn read(file: &[u8]) -> Result<Self> {
        const SIDE: u32 = 96;
        let animation = Animation::read(file)?;
        let last = animation.frames() - 1;
        for frame in [0, last / 3, last * 2 / 3] {
            animation.draw(frame, SIDE)?;
        }
        let drawn = animation.draw(last, SIDE)?.drawn_area().context("nothing is left at its end")?;
        let (width, height) = (ICON.right - ICON.left, ICON.bottom - ICON.top);
        let side = (width / (drawn.right - drawn.left) + height / (drawn.bottom - drawn.top)) / 2.0;
        let middle = |from: f32, to: f32| (from + to) / 2.0;
        let (side, across, down) = if (SIDES.0..=SIDES.1).contains(&side) {
            (side, middle(drawn.left, drawn.right), middle(drawn.top, drawn.bottom))
        } else {
            (USUAL_SIDE, 0.5, 0.5)
        };
        Ok(Self {
            animation,
            side,
            left: middle(ICON.left, ICON.right) - across * side,
            top: middle(ICON.top, ICON.bottom) - down * side,
        })
    }
}
