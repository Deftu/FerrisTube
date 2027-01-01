use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Error, Result};
use ferristube_backend::downloads::{Offline, is_unreachable, open_files};
use ferristube_backend::{AdBreak, Breaks, Qualities, Screen as Picture, normalization};
use ferristube_downloads::Saved;
use ferristube_innertube::{Captions, Reports};
use ferristube_link::{Download, Title};
use ferristube_player::Options;
use futures::FutureExt;
use futures::future::{BoxFuture, OptionFuture};
use gpui::prelude::*;
use gpui::{App, Context, Img, ObjectFit, img};
use tokio::time::timeout;

use super::{Content, Player, Stage};
use crate::downloads::DownloadList;
use crate::settings::Settings;

const ACCOUNT_PATIENCE: Duration = Duration::from_secs(2);

impl Player {
    // Plays the download because the person chose it, or because there's no connection to ask YouTube.
    pub(super) fn plays_download(&self, cx: &App) -> bool {
        let Some(video) = &self.video else { return false };
        let list = DownloadList::of(cx).read(cx);
        video.is_download || (list.is_offline() && list.known().is_downloaded(&video.id))
    }

    // Returns false if there is another reason than the connection, or no download.
    pub(super) fn load_saved_instead(&mut self, error: &Error, cx: &mut Context<Self>) -> bool {
        let has_one = |id: &str| DownloadList::of(cx).read(cx).known().is_downloaded(id);
        let can = is_unreachable(error) && self.video.as_ref().is_some_and(|video| has_one(&video.id));
        if can {
            self.load_saved(cx);
        }
        can
    }

    pub(super) fn load_saved(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.video.as_ref().map(|video| video.id.clone()) else { return };
        let list = DownloadList::of(cx);
        let saved = id.parse().map(|id| list.read(cx).downloads().saved(id));
        let (account, restarts_music) = (self.ask_account(&id, cx), Self::restarts_music(cx));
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
                    this.left_off.learn(&id, true);
                }
                if let Some(left_at) = left_at {
                    this.left_off.hint(&id, left_at);
                }
                let begun = match saved {
                    Ok(saved) => this.begin_saved(saved, cx).map_err(|error| {
                        log::error!("a download didn't open: {error:#}");
                        "This download can't be played. Remove it and download it again.".into()
                    }),
                    Err(problem) => Err(problem.message.into()),
                };
                if let Err(message) = begun {
                    this.stage = Stage::Failed { message, needs_sign_in: false };
                }
                this.wake(cx);
            });
        }));
    }

    // How far the person watched it elsewhere, if this app doesn't know.
    fn ask_account(&self, id: &str, cx: &App) -> Option<impl Future<Output = Option<f64>> + use<>> {
        let youtube = self.backend.youtube.clone();
        let is_worth_asking = self.start <= 0.0
            && cx.global::<Settings>().resumes
            && !DownloadList::of(cx).read(cx).is_offline()
            && youtube.account().is_signed_in()
            && !self.left_off.knows(id);
        let id = id.to_owned();
        is_worth_asking.then(|| {
            let player = self.backend.run(async move { timeout(ACCOUNT_PATIENCE, youtube.plain_player(&id)).await? });
            async move { player.await.ok()?.left_at }
        })
    }

    fn begin_saved(&mut self, saved: Saved, cx: &mut Context<Self>) -> Result<()> {
        let Offline { player, video, audio } = Offline::new(&saved)?;
        self.place_owner = self.left_off.owner();
        if self.start <= 0.0 && self.goes_on_from_place(&player.video_id, cx) {
            self.start = self.left_off.start(&player.video_id, player.duration, None);
        }
        let options = Options {
            start: self.start,
            playing: !self.is_held_back,
            gain: normalization(saved.loudness_db),
            speed: self.speed,
        };
        let playback = open_files(&saved, &self.backend, &options)?;
        self.ads = AdBreak::default();
        self.breaks = Breaks::default();
        self.kept_at = std::time::Instant::now();
        self.content = Some(Content {
            reports: Reports::new(&player),
            qualities: Qualities::new(video.clone(), vec![video]),
            found: Arc::new(player),
            screen: Arc::new(Picture::new(playback, None)),
            audio,
            live: None,
            saved: Some(Arc::new(saved)),
        });
        self.load_segments(cx);
        self.next_ad(cx);
        Ok(())
    }

    fn saved(&self) -> Option<&Arc<Saved>> {
        self.content.as_ref()?.saved.as_ref()
    }

    pub(super) fn is_saved(&self) -> bool {
        self.saved().is_some()
    }

    // The computer never asks YouTube what it is, so it has to be told.
    pub(super) fn shared_download(&self) -> Option<Download> {
        self.saved()?;
        Some(Download { title: self.video.as_ref().map(|video| Title::new(&video.title)) })
    }

    pub(super) fn saved_captions(&self, id: &str, cx: &App) -> Option<BoxFuture<'static, Result<Captions>>> {
        let cues = DownloadList::of(cx).read(cx).downloads().captions(self.saved()?, id);
        Some(async move { Ok(Captions::new(cues.await?)) }.boxed())
    }

    // The picture of a download with only sound.
    pub(super) fn render_cover(&self) -> Option<Img> {
        let picture: PathBuf = self.saved().filter(|saved| saved.video.is_none())?.thumbnail.clone()?;
        Some(img(picture).absolute().inset_0().size_full().object_fit(ObjectFit::Contain))
    }
}
