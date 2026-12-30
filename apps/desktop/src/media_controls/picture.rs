use std::fs::File;
use std::io::Read;
use std::time::Duration;

use anyhow::{Context, Result};
use ferristube_media_sys::Picture;
use ferristube_tidy::{Frame, Part};
use futures::future::{BoxFuture, FutureExt};
use gpui::App;
use tokio::time::timeout;

use crate::backend::Backend;
use crate::extensions::{Extensions, hides};
use crate::overlay::{LARGEST_PICTURE, load_picture};
use crate::player::Offline;

const PATIENCE: Duration = Duration::from_secs(10);

// Which picture stands for a video.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    Thumbnail,
    // One out of the video, for people who don't want to see thumbnails.
    Frame(Frame),
    // The one that was saved with a download. YouTube isn't asked for anything.
    Saved,
}

impl Cover {
    pub fn of(is_saved: bool, cx: &App) -> Option<Self> {
        if hides(Part::Thumbnails, cx) {
            return None;
        }
        let frame = cx.global::<Extensions>().tidy().frame;
        Some(if is_saved { Self::Saved } else { frame.map_or(Self::Thumbnail, Self::Frame) })
    }

    // Nothing if it doesn't load, or if not every system could show it.
    pub fn load(
        self,
        video_id: &str,
        offline: Option<&Offline>,
        cx: &App,
    ) -> impl Future<Output = Option<Picture>> + use<> {
        let backend = cx.global::<Backend>();
        let address = match self {
            Self::Thumbnail => format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg"),
            Self::Frame(frame) => frame.address(video_id),
            Self::Saved => String::new(),
        };
        let file = offline.and_then(|offline| offline.video.as_ref()?.thumbnail.clone());
        let load: BoxFuture<'static, Result<Vec<u8>>> = if self == Self::Saved {
            let read = move || {
                let mut picture = Vec::new();
                let file = File::open(file.context("the download has none")?)?;
                file.take(LARGEST_PICTURE).read_to_end(&mut picture)?;
                Ok(picture)
            };
            backend.run_blocking(read).boxed()
        } else {
            let client = cx.http_client();
            backend.run(async move { timeout(PATIENCE, load_picture(&*client, &address)).await? }).boxed()
        };
        async move {
            let loaded = load.await.inspect_err(|error| log::info!("the media controls have no picture: {error:#}"));
            Picture::new(loaded.ok()?)
        }
    }
}
