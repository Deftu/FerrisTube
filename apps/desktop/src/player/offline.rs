use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use ferristube_backend::downloads::{Offline as Opened, is_unreachable, open_files};
use ferristube_backend::{Qualities, Screen, normalization};
use ferristube_downloads::Saved;
use ferristube_innertube::{Captions, Reports};
use ferristube_link::{Download, Title};
use ferristube_player::Options;
use ferristube_text::player::DOWNLOAD_BROKEN;
use futures::future::OptionFuture;
use gpui::prelude::*;
use gpui::{App, Context, Img, ObjectFit, SharedString, img};
use tokio::time::timeout;

use super::view::{Content, PlayerView, Stage, restarts_music};
use crate::downloads::DownloadList;
use crate::settings::Settings;
use crate::streamer::{Streamer, is_title_covered};

const ACCOUNT_PATIENCE: Duration = Duration::from_secs(2);

// A video that plays from the downloads folder.
pub struct Offline {
    // Once it has been found there.
    pub video: Option<Arc<Saved>>,
    // YouTube was asked first, and couldn't be reached.
    pub is_instead: bool,
    // For the paired devices, which don't look it up.
    title: Option<Title>,
}

impl PlayerView {
    // YouTube is only asked where the account left it, and only if this app doesn't know. It's never a view.
    pub fn open_saved(&mut self, video_id: String, start: f64, cx: &mut Context<Self>) {
        self.close();
        self.load_saved(video_id, start, false, cx);
    }

    // Returns false if there is another reason than the connection, or no download.
    pub(super) fn open_saved_instead(&mut self, error: &anyhow::Error, start: f64, cx: &mut Context<Self>) -> bool {
        let Some(video_id) = self.video_id.clone().filter(|_| is_unreachable(error)) else { return false };
        if !DownloadList::of(cx).read(cx).is_downloaded(&video_id) {
            return false;
        }
        let is_held_back = self.is_held_back;
        self.close();
        self.is_held_back = is_held_back;
        self.load_saved(video_id, start, true, cx);
        true
    }

    fn load_saved(&mut self, video_id: String, start: f64, is_instead: bool, cx: &mut Context<Self>) {
        let list = DownloadList::of(cx);
        let id = video_id.parse();
        let account = if is_instead { None } else { self.ask_account(&video_id, start, cx) };
        let (asked, restarts_music) = (video_id.clone(), restarts_music(cx));
        self.offline = Some(Offline { video: None, is_instead, title: None });
        self.prepare(video_id, start, cx);
        let saved = id.map(|id| list.read(cx).downloads().saved(id));
        self.load = Some(cx.spawn(async move |this, cx| {
            let saved = match saved {
                Ok(saved) => saved.await,
                Err(problem) => Err(problem),
            };
            let is_music = saved.as_ref().is_ok_and(|saved| saved.info.is_music());
            // Nobody waits for a place that doesn't count.
            let account = account.filter(|_| !(is_music && restarts_music));
            let left_at = OptionFuture::from(account).await.flatten();
            let _ = this.update(cx, |this, cx| {
                if is_music {
                    this.left_off.learn(&asked, true);
                }
                if let Some(left_at) = left_at {
                    this.left_off.hint(&asked, left_at);
                }
                let started = match saved {
                    Ok(saved) => this.start_saved(saved, start, cx).map_err(|error| {
                        log::error!("a download didn't open: {error:#}");
                        DOWNLOAD_BROKEN.get().into()
                    }),
                    Err(problem) => Err(problem.text().into()),
                };
                if let Err(message) = started {
                    this.stage = Stage::Failed { message, needs_sign_in: false };
                }
                this.wake(cx);
            });
        }));
        self.wake(cx);
    }

    // How far the person watched it elsewhere, if this app doesn't know. Nothing without a connection.
    fn ask_account(&self, video_id: &str, start: f64, cx: &App) -> Option<impl Future<Output = Option<f64>> + use<>> {
        let youtube = self.backend.youtube.clone();
        let is_worth_asking = start <= 0.0
            && cx.global::<Settings>().resumes
            && youtube.account().is_signed_in()
            && !self.left_off.knows(video_id);
        let video_id = video_id.to_owned();
        is_worth_asking.then(|| {
            let player =
                self.backend.run(async move { timeout(ACCOUNT_PATIENCE, youtube.plain_player(&video_id)).await? });
            async move {
                player.await.inspect_err(|error| log::debug!("no place from the account: {error:#}")).ok()?.left_at
            }
        })
    }

    fn start_saved(&mut self, saved: Saved, start: f64, cx: &mut Context<Self>) -> Result<()> {
        let Opened { player, video: format, audio } = Opened::new(&saved)?;
        let start = self.place_to_start(&player, start, cx);
        let options = Options {
            start,
            playing: !self.is_held_back,
            gain: Self::volume(cx) * normalization(saved.loudness_db),
            speed: self.speed,
        };
        let playback = open_files(&saved, &self.backend, &options)?;
        self.content = Some(Content {
            reports: Reports::new(&player),
            player: Arc::new(player),
            screen: Arc::new(Screen::new(playback, None)),
            qualities: Qualities::new(format.clone(), vec![format]),
            audio,
            live: None,
        });
        if let Some(offline) = &mut self.offline {
            offline.title = Some(Title::new(&saved.title)).filter(|title| !title.as_str().is_empty());
            offline.video = Some(Arc::new(saved));
        }
        self.load_segments(cx);
        self.next_ad(cx);
        Ok(())
    }

    pub fn offline(&self) -> Option<&Offline> {
        self.offline.as_ref()
    }

    // What the paired devices hear of a download that plays. Nobody knows whether its video is public.
    pub(super) fn shared_download(&self, cx: &App) -> Option<Download> {
        let title = self.offline.as_ref()?.title.as_ref();
        let me = cx.global::<Streamer>().hidden();
        let is_told = |title: &&Title| !is_title_covered(false, cx) && !me.is_some_and(|me| me.is_in(title.as_str()));
        Some(Download { title: title.filter(is_told).cloned() })
    }

    // Not a live stream, a premiere, or anything else that YouTube doesn't let play.
    pub fn can_download(&self) -> bool {
        !matches!(self.stage, Stage::Failed { .. } | Stage::Upcoming(_))
    }

    pub(super) fn saved_captions(
        &self,
        id: &str,
        cx: &Context<Self>,
    ) -> Option<impl Future<Output = Result<Captions>> + Send + use<>> {
        let saved = self.offline.as_ref()?.video.as_ref()?;
        let cues = DownloadList::of(cx).read(cx).downloads().captions(saved, id);
        Some(async move { Ok(Captions::new(cues.await?)) })
    }

    pub(super) fn broken_message(&self) -> SharedString {
        match &self.offline {
            Some(_) => "This download stopped playing. Try again, or download it again.".into(),
            None => "The video stopped loading. Check your connection and try again.".into(),
        }
    }

    // The picture of a download with only sound.
    pub(super) fn render_cover(&self) -> Option<Img> {
        let saved = self.offline.as_ref()?.video.as_ref()?;
        let picture = saved.thumbnail.clone().filter(|_| saved.video.is_none())?;
        Some(img(picture).absolute().inset_0().size_full().object_fit(ObjectFit::Contain))
    }
}
