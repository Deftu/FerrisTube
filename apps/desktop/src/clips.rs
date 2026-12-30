use ferristube_innertube::clip_url;
use gpui::Context;

use crate::browser::open_in_browser;
use crate::navigation::Place;
use crate::root::Root;

impl Root {
    // Opens the video, which repeats the part that the clip is.
    pub fn open_clip(&mut self, id: String, cx: &mut Context<Self>) {
        let youtube = self.backend().youtube.clone();
        let url = clip_url(&id);
        let clip = self.backend().run(async move { youtube.clip(&id).await });
        self.clip_load = Some(cx.spawn(async move |this, cx| {
            let clip = clip.await;
            let _ = this.update(cx, |this, cx| {
                this.clip_load = None;
                match clip {
                    Ok(clip) => {
                        let place =
                            Place::Video { video_id: clip.video_id, start: clip.start, playlist: None, comment: None };
                        this.go(place, cx);
                        this.player().update(cx, |player, cx| {
                            player.repeat_later(clip.start..clip.end, cx);
                        });
                    }
                    Err(error) => {
                        log::warn!("the clip opens in the browser: {error:#}");
                        open_in_browser(&url, cx);
                    }
                }
            });
        }));
    }
}
