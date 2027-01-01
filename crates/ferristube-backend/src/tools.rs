use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use ferristube_downloads::SavedSegment;
use ferristube_extension::{Branding, Extension, Info, Options, Rating, Segment, VideoExtras};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use crate::backend::is_leaving;

const PATIENCE: Duration = Duration::from_secs(10);
const RATING_PATIENCE: Duration = Duration::from_secs(60);

// What the settings file holds for one extension.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    // Nothing until the user has chosen, so that the extension's own default applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_on: Option<bool>,
    pub options: Options,
}

pub type SavedExtensions = BTreeMap<String, Choices>;

// The built-in extensions that are switched on and know something about videos. Never edited, only replaced.
#[derive(Default, PartialEq)]
pub struct Tools {
    pub video: Vec<Running>,
    pub branding: Vec<Running>,
}

pub struct Running {
    pub extension: Arc<dyn Extension>,
    pub options: Options,
}

impl Tools {
    pub fn read(all: &[Arc<dyn Extension>], saved: &SavedExtensions) -> Self {
        let mut tools = Self::default();
        for extension in all.iter().filter(|extension| is_on(extension.info(), saved)) {
            let options = saved.get(extension.info().id).map(|choices| choices.options.clone()).unwrap_or_default();
            if extension.has_video() {
                tools.video.push(Running { extension: extension.clone(), options: options.clone() });
            }
            if extension.has_branding() {
                tools.branding.push(Running { extension: extension.clone(), options });
            }
        }
        let on = all.iter().map(|extension| extension.info()).filter(|info| is_on(info, saved)).map(|info| info.name);
        log::info!("built-in extensions that are on: {}", on.collect::<Vec<_>>().join(", "));
        tools
    }

    pub async fn video(&self, video_id: &str, length: Option<f64>) -> VideoExtras {
        let answers = join_all(self.video.iter().map(|running| async move {
            let answer = timeout(PATIENCE, running.extension.video(video_id, length, &running.options)).await;
            answer.context("no answer in time").flatten().inspect_err(|error| running.warn(error)).unwrap_or_default()
        }));
        let mut merged = VideoExtras::default();
        for extras in answers.await {
            merged.segments.extend(extras.segments);
            merged.dislikes = merged.dislikes.or(extras.dislikes);
        }
        merged.segments.sort_by(|a, b| a.range.start.total_cmp(&b.range.start));
        merged
    }

    pub async fn rate(&self, video_id: &str, rating: Rating) {
        join_all(self.video.iter().map(|running| async move {
            let sent = timeout(RATING_PATIENCE, running.extension.rate(video_id, rating, &running.options)).await;
            let _ = sent.context("no answer in time").flatten().inspect_err(|error| running.warn(error));
        }))
        .await;
    }

    pub fn title(&self, original: &str) -> Option<String> {
        self.branding.iter().find_map(|running| running.extension.title(original, &running.options))
    }

    // What was saved with a download, as far as it's still wanted.
    pub fn saved_segments(&self, saved: &[SavedSegment]) -> Vec<Segment> {
        let restore = |saved: &SavedSegment| {
            self.video.iter().find_map(|running| {
                let range = saved.start..saved.end;
                running.extension.saved_segment(&saved.id, &saved.name, range, &running.options)
            })
        };
        saved.iter().filter_map(restore).collect()
    }

    // Fails only if an extension failed and no other one had an answer, so that it's worth asking again.
    pub async fn branding(&self, video_id: &str) -> Result<Option<Branding>> {
        let answers = join_all(self.branding.iter().map(|running| async move {
            let answer = timeout(PATIENCE, running.extension.branding(video_id, &running.options)).await;
            answer.context("no answer in time").flatten().inspect_err(|error| {
                // A whole list can fail at once.
                log::debug!("{}: {error:#}", running.extension.info().name);
            })
        }));
        let mut merged = Branding::default();
        let mut failure = None;
        for answer in answers.await {
            match answer {
                Ok(Some(branding)) => {
                    merged.title = merged.title.or(branding.title);
                    merged.thumbnail = merged.thumbnail.or(branding.thumbnail);
                    merged.frame = merged.frame.or(branding.frame);
                }
                Ok(None) => {}
                Err(error) => failure = Some(error),
            }
        }
        match failure {
            _ if merged != Branding::default() => Ok(Some(merged)),
            Some(error) => Err(error),
            None => Ok(None),
        }
    }
}

impl Running {
    fn warn(&self, error: &anyhow::Error) {
        if !is_leaving() {
            log::warn!("{}: {error:#}", self.extension.info().name);
        }
    }
}

impl PartialEq for Running {
    fn eq(&self, other: &Self) -> bool {
        self.extension.info().id == other.extension.info().id && self.options == other.options
    }
}

pub fn is_on(info: &Info, saved: &SavedExtensions) -> bool {
    saved.get(info.id).and_then(|choices| choices.is_on).unwrap_or(info.is_on_by_default)
}
