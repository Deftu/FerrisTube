use std::rc::Rc;

use ferristube_backend::Backend;
use ferristube_innertube::{Clip, clip_url};
use ferristube_text as text;
use gpui::Context;

use super::Shell;
use crate::video::Video;

impl Shell {
    // Opens the video, which repeats the part that the clip is.
    pub(super) fn open_clip(&mut self, id: String, cx: &mut Context<Self>) {
        self.say(text::phone::CLIP_OPENING.get(), cx);
        let backend = cx.global::<Backend>().clone();
        let (youtube, address) = (backend.youtube.clone(), clip_url(&id));
        let clip = backend.run(async move { youtube.clip(&id).await });
        self.clip_load = Some(cx.spawn(async move |this, cx| {
            let clip = clip.await;
            let _ = this.update(cx, |this, cx| match clip {
                Ok(Clip { video_id, start, end }) => {
                    // It's the one that runs right now, and another video ends it.
                    if let Some(load) = this.clip_load.take() {
                        load.detach();
                    }
                    this.play(Rc::new(Video::with_id(video_id)), start, cx);
                    this.player.update(cx, |player, cx| player.repeat_later(start..end, cx));
                }
                Err(error) => {
                    log::warn!("the clip opens in the browser: {error:#}");
                    this.open_outside(&address, cx);
                }
            });
        }));
    }
}
