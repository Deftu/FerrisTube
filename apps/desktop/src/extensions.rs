use std::rc::Rc;
use std::sync::Arc;

use ferristube_ambient::{Ambient, AmbientLight, INFO as AMBIENT};
use ferristube_backend::tools::Tools;
pub use ferristube_backend::tools::{Choices, SavedExtensions, is_on};
use ferristube_backend::{Branded, Brandings};
use ferristube_context::{Choices as ContextChoices, INFO as CONTEXT, VideoContext};
use ferristube_dearrow::DeArrow;
use ferristube_discord::{Choices as DiscordChoices, DiscordStatus, INFO as DISCORD};
use ferristube_downloads::SavedSegment;
use ferristube_extension::{Added, Entry, Extension, Info, Kind, Options, Rating, Segment, VideoExtras};
use ferristube_gpui_sys::SYSTEM;
use ferristube_overlay::{Choices as OverlayChoices, INFO as OVERLAY, Overlay as ObsOverlay};
use ferristube_return_dislike::ReturnDislike;
use ferristube_sponsorblock::SponsorBlock;
use ferristube_streamer::{Choices as StreamerChoices, INFO as STREAMER, Streamer as StreamerMode};
use ferristube_tidy::{CHANNELS, INFO as TIDY, Part, Tidy, TidyUp};
use gpui::{App, AppContext, Context, Global, Subscription, Task};
use reqwest::Client;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::backend::Backend;
use crate::overlay::Overlay;
use crate::secrets::Secrets;
use crate::settings::{Folders, Settings};
use crate::streamer::Streamer;
use crate::user_extensions::UserExtensions;

// Runs the built-in extensions. Observe it as a global to hear when the user changes one.
pub struct Extensions {
    all: Vec<Arc<dyn Extension>>,
    active: Arc<Active>,
    context: Arc<VideoContext>,
    brandings: Brandings,
    ratings: UnboundedSender<Rated>,
}

struct Rated {
    tools: Arc<Tools>,
    video_id: String,
    rating: Rating,
}

impl Global for Extensions {}

// What is switched on. Never edited, only replaced.
pub struct Active {
    pub tools: Arc<Tools>,
    ambient: Option<Ambient>,
    context: Option<ContextChoices>,
    tidy: Tidy,
    discord: Option<DiscordChoices>,
    streamer: Option<StreamerChoices>,
    overlay: Option<OverlayChoices>,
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
            while let Some(Rated { tools, video_id, rating }) = rated.recv().await {
                tools.rate(&video_id, rating).await;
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
        let is_new_branding = this.active.tools.branding != active.tools.branding;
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
        if self.active.tools.video.is_empty() {
            return Task::ready(VideoExtras::default());
        }
        let (tools, video_id) = (self.active.tools.clone(), video_id.to_owned());
        let extras = cx.global::<Backend>().run(async move { Ok(tools.video(&video_id, length).await) });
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
            let mut running = self.active.tools.video.iter();
            running.find_map(|running| {
                let range = saved.start..saved.end;
                running.extension.saved_segment(&saved.id, &saved.name, range, &running.options)
            })
        };
        saved.iter().filter_map(restore).collect()
    }

    pub fn has_better_titles(&self) -> bool {
        !self.active.tools.branding.is_empty()
    }

    pub fn has_dislikes(&self) -> bool {
        self.active.tools.video.iter().any(|running| running.extension.has_dislikes())
    }

    pub fn rated(&self, video_id: &str, rating: Rating) {
        let rated = Rated { tools: self.active.tools.clone(), video_id: video_id.to_owned(), rating };
        let _ = self.ratings.send(rated);
    }

    // Cheap enough to call while drawing. What isn't known yet is asked for, and `redraw_with_brandings`
    // draws the view again when it arrives.
    pub fn branding(&self, video_id: &str, title: &str, cx: &App) -> Option<Rc<Branded>> {
        if self.active.tools.branding.is_empty() {
            return None;
        }
        self.brandings.get(video_id, title, &self.active.tools, cx)
    }

    pub fn redraw_with_brandings<T: 'static>(cx: &mut Context<T>) -> Subscription {
        let changes = cx.global::<Self>().brandings.changes().clone();
        cx.observe(&changes, |_, _, cx| cx.notify())
    }
}

impl Active {
    fn read(all: &[Arc<dyn Extension>], saved: &SavedExtensions) -> Self {
        let mut active = Self {
            tools: Arc::new(Tools::read(all, saved)),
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
        }
        active
    }
}

pub fn hides(part: Part, cx: &App) -> bool {
    cx.global::<Extensions>().tidy().hides(part)
}
