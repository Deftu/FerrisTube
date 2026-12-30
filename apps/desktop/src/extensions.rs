use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use ferristube_ambient::{Ambient, AmbientLight, INFO as AMBIENT};
use ferristube_context::{Choices as ContextChoices, INFO as CONTEXT, VideoContext};
use ferristube_dearrow::DeArrow;
use ferristube_discord::{Choices as DiscordChoices, DiscordStatus, INFO as DISCORD};
use ferristube_downloads::SavedSegment;
use ferristube_extension::{Added, Branding, Entry, Extension, Info, Kind, Options, Rating, Segment, VideoExtras};
use ferristube_gpui_sys::SYSTEM;
use ferristube_overlay::{Choices as OverlayChoices, INFO as OVERLAY, Overlay as ObsOverlay};
use ferristube_return_dislike::ReturnDislike;
use ferristube_sponsorblock::SponsorBlock;
use ferristube_streamer::{Choices as StreamerChoices, INFO as STREAMER, Streamer as StreamerMode};
use ferristube_tidy::{CHANNELS, INFO as TIDY, Part, Tidy, TidyUp};
use futures::future::join_all;
use gpui::{App, AppContext, Context, Global, Subscription, Task};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::timeout;

use crate::backend::{Backend, is_leaving};
use crate::brandings::{Branded, Brandings};
use crate::overlay::Overlay;
use crate::secrets::Secrets;
use crate::settings::{Folders, Settings};
use crate::streamer::Streamer;
use crate::user_extensions::UserExtensions;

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

// Runs the built-in extensions. Observe it as a global to hear when the user changes one.
pub struct Extensions {
    all: Vec<Arc<dyn Extension>>,
    active: Arc<Active>,
    context: Arc<VideoContext>,
    brandings: Brandings,
    ratings: UnboundedSender<Rated>,
}

struct Rated {
    active: Arc<Active>,
    video_id: String,
    rating: Rating,
}

impl Global for Extensions {}

// What is switched on. Never edited, only replaced.
pub struct Active {
    video: Vec<Running>,
    branding: Vec<Running>,
    ambient: Option<Ambient>,
    context: Option<ContextChoices>,
    tidy: Tidy,
    discord: Option<DiscordChoices>,
    streamer: Option<StreamerChoices>,
    overlay: Option<OverlayChoices>,
}

struct Running {
    extension: Arc<dyn Extension>,
    options: Options,
}

impl Extensions {
    // `direct` never follows a redirect.
    pub fn start(client: &Client, direct: &Client, cx: &mut App) {
        let votes = cx.global::<Folders>().settings.with_file_name("return-dislike-id");
        let context = Arc::new(VideoContext::new(client.clone(), direct.clone()));
        let mut all: Vec<Arc<dyn Extension>> = vec![
            Arc::new(SponsorBlock::new(client.clone())),
            Arc::new(ReturnDislike::new(client.clone(), votes)),
            Arc::new(DeArrow::new(client.clone())),
            Arc::new(AmbientLight),
            context.clone(),
            Arc::new(TidyUp),
            Arc::new(DiscordStatus),
            Arc::new(StreamerMode),
            Arc::new(ObsOverlay),
        ];
        all.retain(|extension| SYSTEM.has_glow || extension.info().id != AMBIENT.id);
        for info in all.iter().map(|extension| extension.info()) {
            for option in info.options.iter().filter(|option| matches!(option.kind, Kind::Secret { .. })) {
                Secrets::load(info.id, option.id, cx);
            }
        }
        let active = Arc::new(Active::read(&all, &cx.global::<Settings>().extensions));
        let brandings = Brandings::new(cx);
        // One after the other, so that the last click counts.
        let (ratings, mut rated) = unbounded_channel::<Rated>();
        cx.global::<Backend>().runtime.spawn(async move {
            while let Some(Rated { active, video_id, rating }) = rated.recv().await {
                active.rate(&video_id, rating).await;
            }
        });
        cx.set_global(Self { all, active, context, brandings, ratings });
        Streamer::start(cx);
        Overlay::start(cx);
        UserExtensions::start(cx);
    }

    pub fn infos(&self) -> impl Iterator<Item = &'static Info> {
        self.all.iter().map(|extension| extension.info())
    }

    // Applies at once, but only `Settings::save` keeps it.
    pub fn change(info: &Info, edit: impl FnOnce(&mut Choices), cx: &mut App) {
        edit(cx.global_mut::<Settings>().extensions.entry(info.id.to_owned()).or_default());
        let mut active = Active::read(&cx.global::<Self>().all, &cx.global::<Settings>().extensions);
        let this = cx.global_mut::<Self>();
        // The lists look at whether it's still the same one, and only go through their cards again if not.
        if this.active.tidy.hiding == active.tidy.hiding {
            active.tidy.hiding.clone_from(&this.active.tidy.hiding);
        }
        let is_new_branding = this.active.branding != active.branding;
        this.active = Arc::new(active);
        if is_new_branding {
            this.brandings.clear();
            let changes = this.brandings.changes().clone();
            changes.update(cx, |_, cx| cx.notify());
        }
    }

    // Nothing while it's switched off.
    pub fn ambient(&self) -> Option<Ambient> {
        self.active.ambient
    }

    // Hides nothing while it's switched off.
    pub fn tidy(&self) -> &Tidy {
        &self.active.tidy
    }

    // Nothing while it's switched off.
    pub fn discord(&self) -> Option<&DiscordChoices> {
        self.active.discord.as_ref()
    }

    // Nothing while it's switched off. `Streamer` knows whether it's on right now.
    pub fn streamer(&self) -> Option<&StreamerChoices> {
        self.active.streamer.as_ref()
    }

    // Nothing while it's switched off.
    pub fn overlay(&self) -> Option<&OverlayChoices> {
        self.active.overlay.as_ref()
    }

    pub fn is_available(&self, info: &Info, option: &str, options: &Options) -> bool {
        self.find(info).is_none_or(|extension| extension.is_available(option, options))
    }

    pub fn search_words(&self, info: &Info, option: &str) -> &'static str {
        self.find(info).map_or("", |extension| extension.search_words(option))
    }

    fn find(&self, info: &Info) -> Option<&dyn Extension> {
        self.all.iter().find(|extension| extension.info().id == info.id).map(|extension| &**extension)
    }

    pub fn can_hide_channels(cx: &App) -> bool {
        is_on(&TIDY, &cx.global::<Settings>().extensions)
    }

    pub fn hide_channel(id: &str, name: &str, cx: &mut App) -> Added {
        let entry = Entry { text: id.to_owned(), name: Some(name.to_owned()) };
        let mut added = Added::Yes;
        Self::change(&TIDY, |choices| added = choices.options.add(&TIDY, CHANNELS, entry), cx);
        cx.global::<Settings>().save(cx);
        added
    }

    // Nothing while it's switched off.
    pub fn context(&self) -> Option<(Arc<VideoContext>, ContextChoices)> {
        self.active.context.map(|choices| (self.context.clone(), choices))
    }

    // Everything the extensions know about a video that is about to play. Ask again once its length in
    // seconds is known: marks made for another cut of the video are left out then.
    pub fn video(&self, video_id: &str, length: Option<f64>, cx: &App) -> Task<VideoExtras> {
        if self.active.video.is_empty() {
            return Task::ready(VideoExtras::default());
        }
        let (active, video_id) = (self.active.clone(), video_id.to_owned());
        let extras = cx.global::<Backend>().run(async move { Ok(active.video(&video_id, length).await) });
        cx.background_spawn(async move {
            extras.await.unwrap_or_else(|error| {
                log::warn!("the extensions stopped: {error:#}");
                VideoExtras::default()
            })
        })
    }

    pub fn active(&self) -> Arc<Active> {
        self.active.clone()
    }

    // What was saved with a download, as far as it's still wanted.
    pub fn saved_segments(&self, saved: &[SavedSegment]) -> Vec<Segment> {
        let restore = |saved: &SavedSegment| {
            let mut running = self.active.video.iter();
            running.find_map(|running| {
                let range = saved.start..saved.end;
                running.extension.saved_segment(&saved.id, &saved.name, range, &running.options)
            })
        };
        saved.iter().filter_map(restore).collect()
    }

    pub fn has_better_titles(&self) -> bool {
        !self.active.branding.is_empty()
    }

    pub fn has_dislikes(&self) -> bool {
        self.active.video.iter().any(|running| running.extension.has_dislikes())
    }

    pub fn rated(&self, video_id: &str, rating: Rating) {
        let rated = Rated { active: self.active.clone(), video_id: video_id.to_owned(), rating };
        let _ = self.ratings.send(rated);
    }

    // Cheap enough to call while drawing. What isn't known yet is asked for, and `redraw_with_brandings`
    // draws the view again when it arrives.
    pub fn branding(&self, video_id: &str, title: &str, cx: &App) -> Option<Rc<Branded>> {
        if self.active.branding.is_empty() {
            return None;
        }
        self.brandings.get(video_id, title, &self.active, cx)
    }

    pub fn redraw_with_brandings<T: 'static>(cx: &mut Context<T>) -> Subscription {
        let changes = cx.global::<Self>().brandings.changes().clone();
        cx.observe(&changes, |_, _, cx| cx.notify())
    }
}

impl Active {
    fn read(all: &[Arc<dyn Extension>], saved: &SavedExtensions) -> Self {
        let mut active = Self {
            video: Vec::new(),
            branding: Vec::new(),
            ambient: None,
            context: None,
            tidy: Tidy::default(),
            discord: None,
            streamer: None,
            overlay: None,
        };
        for extension in all {
            let info = extension.info();
            if !is_on(info, saved) {
                continue;
            }
            let options = saved.get(info.id).map(|choices| choices.options.clone()).unwrap_or_default();
            if info.id == AMBIENT.id {
                active.ambient = Some(Ambient::read(&options));
            }
            if info.id == CONTEXT.id {
                active.context = Some(ContextChoices::read(&options));
            }
            if info.id == TIDY.id {
                active.tidy = Tidy::read(&options);
            }
            if info.id == DISCORD.id {
                active.discord = Some(DiscordChoices::read(&options));
            }
            if info.id == STREAMER.id {
                active.streamer = Some(StreamerChoices::read(&options));
            }
            if info.id == OVERLAY.id {
                active.overlay = Some(OverlayChoices::read(&options));
            }
            if extension.has_video() {
                active.video.push(Running { extension: extension.clone(), options: options.clone() });
            }
            if extension.has_branding() {
                active.branding.push(Running { extension: extension.clone(), options });
            }
        }
        active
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

    async fn rate(&self, video_id: &str, rating: Rating) {
        join_all(self.video.iter().map(|running| async move {
            let sent = timeout(RATING_PATIENCE, running.extension.rate(video_id, rating, &running.options)).await;
            let _ = sent.context("no answer in time").flatten().inspect_err(|error| running.warn(error));
        }))
        .await;
    }

    pub fn title(&self, original: &str) -> Option<String> {
        self.branding.iter().find_map(|running| running.extension.title(original, &running.options))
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

pub fn hides(part: Part, cx: &App) -> bool {
    cx.global::<Extensions>().tidy().hides(part)
}

pub fn is_on(info: &Info, saved: &SavedExtensions) -> bool {
    saved.get(info.id).and_then(|choices| choices.is_on).unwrap_or(info.is_on_by_default)
}
