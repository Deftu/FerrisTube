use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use directories::UserDirs;
use ferristube_backend::Screen;
use ferristube_enhancer::{Light, Still, file_name, save_screenshot};
use ferristube_gpui_sys::{Picture, PictureSource, Seen};
use ferristube_player::{Matrix, Transfer};
use gpui::{App, ClipboardItem, Context, Image, ImageFormat, Task};
use parking_lot::Mutex;

use super::screenshot_card::{PICTURE, Shot};
use super::view::PlayerView;
use crate::saved_playback::Keep;
use crate::settings::Settings;
use crate::streamer::{is_title_covered, without_handles};

const FOLDER: &str = "FerrisTube";
// Of what shows of a video that goes all around the person.
const LONGEST_VIEW: f32 = 3840.0;

// The graphics adapter that the window draws with. Nothing until it has drawn.
pub type ShownOn = Arc<Mutex<Option<i64>>>;

// Remembers where the screen was last drawn.
pub struct Watched {
    pub screen: Arc<Screen>,
    pub shown_on: ShownOn,
}

impl PictureSource for Watched {
    fn picture(&self, adapter: i64) -> Option<Picture> {
        *self.shown_on.lock() = Some(adapter);
        self.screen.picture(adapter)
    }
}

impl PlayerView {
    // The picture as the video has it, without anything that lies over it. It goes where the last one went.
    pub fn take_screenshot(&mut self, cx: &mut Context<Self>) {
        let shown_on = *self.shown_on.lock();
        let screen = self.screen().filter(|_| !self.is_ad()).zip(shown_on);
        let picture = screen.and_then(|(screen, adapter)| Some((screen.picture(adapter)?, screen.playback.position())));
        let (Some((picture, position)), Some(content)) = (picture, &self.content) else {
            self.show_note("There's no picture to save right now.".into(), None, cx);
            return;
        };
        // The file's name shows in the folder, and in what lists recent files.
        let title = &content.player.title;
        let is_public = self.facts.is_public == Some(true);
        let title = if is_title_covered(is_public, cx) { "Video".into() } else { without_handles(&title.into(), cx) };
        let name = file_name(&title, position);
        let shown = [f32::from(self.area.width), f32::from(self.area.height)];
        let rows = self.rows as f32;
        let work = cx.background_executor().spawn(async move {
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
            // Twice as large as it's shown, for displays that are scaled up.
            let developed = still.develop(2 * PICTURE.0 as u32)?;
            let image = |png| Arc::new(Image::from_bytes(ImageFormat::Png, png));
            Ok(Shot::new(name, image(developed.png), image(developed.small)))
        });
        self.shots.work = Some(cx.spawn(async move |this, cx| {
            let shot: Result<Shot> = work.await;
            let _ = this.update(cx, |this, cx| match shot {
                Ok(shot) => {
                    let keep = cx.global::<Settings>().playback.screenshots.keep;
                    this.keep_shot(shot, keep, cx);
                }
                Err(error) => {
                    log::error!("the screenshot failed: {error:#}");
                    this.show_note("The screenshot didn't work. Try again.".into(), None, cx);
                }
            });
        }));
    }

    pub(super) fn keep_shot(&mut self, mut shot: Shot, keep: Keep, cx: &mut Context<Self>) {
        if keep == Keep::Clipboard {
            cx.write_to_clipboard(ClipboardItem::new_image(&shot.picture));
            shot.is_copied = true;
            shot.last = keep;
            self.show_shot(shot, cx);
            return;
        }
        let save = Self::save_shot(&shot, cx);
        self.shots.work = Some(cx.spawn(async move |this, cx| {
            let saved = save.await;
            let _ = this.update(cx, |this, cx| match saved {
                Ok(path) => {
                    shot.saved = Some(path);
                    shot.last = keep;
                    this.show_shot(shot, cx);
                }
                Err(error) => {
                    log::error!("the screenshot wasn't saved: {error:#}");
                    let text = "The screenshot couldn't be saved. Check its folder in the settings.";
                    this.show_note(text.into(), None, cx);
                }
            });
        }));
    }

    fn save_shot(shot: &Shot, cx: &Context<Self>) -> Task<Result<PathBuf>> {
        let (picture, name, folder) = (shot.picture.clone(), shot.name.clone(), screenshots(cx));
        cx.background_executor().spawn(async move {
            let folder = folder.context("this computer has no folder for pictures")?;
            save_screenshot(picture.bytes(), &folder, &name)
        })
    }
}

// What the person sees, as large as on screen, or as sharp as the video is there if that's more. `rows` is how many
// pixels tall it is on screen.
fn as_seen(still: &Still, seen: &Seen, shown: [f32; 2], rows: f32) -> Result<Still> {
    let shown = shown.map(|side| side * rows / shown[1].max(1.0));
    let longer = shown[0].max(shown[1]).max(2.0);
    let around = seen.sphere.eye[2] * still.width as f32;
    let scale = (seen.view.reach() * around / PI).clamp(longer, LONGEST_VIEW.max(longer)) / longer;
    let [width, height] = shown.map(|side| ((side * scale / 2.0).round() as u32).max(1) * 2);
    let places = seen.sphere.trace(seen.view, [width as usize, height as usize]);
    still.rearranged(width, height, &places)
}

// Where screenshots go.
pub fn screenshots(cx: &App) -> Option<PathBuf> {
    let chosen = cx.global::<Settings>().playback.screenshots.folder.clone();
    chosen.or_else(|| Some(UserDirs::new()?.picture_dir()?.join(FOLDER)))
}
