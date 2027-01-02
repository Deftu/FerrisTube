use std::time::Duration;

use anyhow::Result;
use ferristube_backend::as_seen;
use ferristube_enhancer::{Light, Still, file_name};
use ferristube_gpui_sys::PictureSource;
use ferristube_phone_sys::save_picture;
use ferristube_player::{Matrix, Transfer};
use ferristube_text as text;
use gpui::{Context, Task};

use super::{Player, PlayerEvent, Stage};

// A paused video isn't drawn again by itself, and only then does the graphics card give its picture.
const DRAW_AGAIN: Duration = Duration::from_millis(60);
// Nobody looks at the small one that comes along.
const SMALL: u32 = 2;

impl Player {
    // The picture as the video has it, without anything that lies over it. Of one that goes all around the person, only
    // what shows.
    pub(super) fn take_screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(content) = self.content.as_ref().filter(|_| matches!(self.stage, Stage::Video)) else { return };
        if self.shot.is_some() {
            return;
        }
        let Some(shown) = self.spot.map(|spot| spot.picture.size) else { return };
        let shown = [f32::from(shown.width), f32::from(shown.height)];
        #[expect(clippy::cast_possible_truncation, reason = "a screen isn't that large")]
        let rows = self.bar_pixels as f32 * shown[1] / shown[0].max(1.0);
        let picture = content.screen.picture(0);
        let name = file_name(&content.found.title, content.screen.playback.position());
        let work = cx.background_executor().spawn(async move {
            let picture = picture.ok_or_else(|| anyhow::anyhow!("the video has no picture"))?;
            let still = Still {
                width: picture.texture.width,
                height: picture.texture.height,
                samples: picture.texture.read_back()?,
                is_ten_bit: picture.texture.is_ten_bit,
                luma: match picture.colors.matrix {
                    Matrix::Bt601 => (0.299, 0.114),
                    Matrix::Bt709 => (0.2126, 0.0722),
                    Matrix::Bt2020 => (0.2627, 0.0593),
                },
                is_full_range: picture.colors.is_full_range,
                light: match picture.colors.transfer {
                    Transfer::Sdr => Light::Sdr,
                    Transfer::Pq { peak } => Light::Pq { peak },
                    Transfer::Hlg => Light::Hlg,
                },
            };
            let still = match &picture.sphere {
                Some(seen) => as_seen(&still, seen, shown, rows)?,
                None => still,
            };
            save_picture(&format!("{name}.png"), &still.develop(SMALL)?.png)
        });
        let drawing: Task<()> = cx.spawn(async move |this, cx| {
            while this.update(cx, |_, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(DRAW_AGAIN).await;
            }
        });
        self.shot = Some(cx.spawn(async move |this, cx| {
            let saved: Result<()> = work.await;
            drop(drawing);
            let _ = this.update(cx, |this, cx| {
                this.shot = None;
                let text = match saved {
                    Ok(()) => text::player::SCREENSHOT_SAVED,
                    Err(error) => {
                        log::error!("the screenshot failed: {error:#}");
                        text::player::SCREENSHOT_FAILED
                    }
                };
                cx.emit(PlayerEvent::Say(text.get().into()));
            });
        }));
    }
}
