use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use ferristube_ambient::{Ambient, AmbientLight, INFO as AMBIENT};
use ferristube_backend::tools::{Choices, SavedExtensions, Tools as Running, is_on};
use ferristube_backend::{Backend, Branded, Brandings};
use ferristube_dearrow::DeArrow;
use ferristube_extension::{Dislikes, Extension, Info, Options, Rating, Segment};
use ferristube_return_dislike::ReturnDislike;
use ferristube_sponsorblock::SponsorBlock;
use ferristube_tidy::{INFO as TIDY, Part, Tidy, TidyUp};
use gpui::{App, Context, Global, Subscription, Task};
use reqwest::Client;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::Phone;
use crate::settings::Settings;

const VOTES: &str = "return-dislike-id";
static UNCHANGED: LazyLock<Options> = LazyLock::new(Options::default);

// SponsorBlock, DeArrow, dislikes and tidying up. Observe it as a global to hear when the person changes one.
pub struct Tools {
    all: Vec<Arc<dyn Extension>>,
    running: Arc<Running>,
    tidy: Tidy,
    // Nothing while it's switched off.
    pub ambient: Option<Ambient>,
    brandings: Brandings,
    ratings: UnboundedSender<(Arc<Running>, String, Rating)>,
}

impl Global for Tools {}

impl Tools {
    pub fn start(client: &Client, cx: &mut App) {
        let votes = cx.global::<Phone>().folders.files.join(VOTES);
        let all: Vec<Arc<dyn Extension>> = vec![
            Arc::new(SponsorBlock::new(client.clone())),
            Arc::new(ReturnDislike::new(client.clone(), votes)),
            Arc::new(DeArrow::new(client.clone())),
            Arc::new(TidyUp),
            Arc::new(AmbientLight),
        ];
        // One after the other, so that the last tap counts.
        let (ratings, mut rated) = unbounded_channel::<(Arc<Running>, String, Rating)>();
        cx.global::<Backend>().runtime.spawn(async move {
            while let Some((running, video_id, rating)) = rated.recv().await {
                running.rate(&video_id, rating).await;
            }
        });
        let saved = &cx.global::<Settings>().extensions;
        let (running, tidy, ambient) = (Arc::new(Running::read(&all, saved)), read_tidy(saved), read_ambient(saved));
        let brandings = Brandings::new(cx);
        cx.set_global(Self { all, running, tidy, ambient, brandings, ratings });
    }

    pub fn change(info: &Info, edit: impl FnOnce(&mut Choices), cx: &mut App) {
        Settings::change(|settings| edit(settings.extensions.entry(info.id.to_owned()).or_default()), cx);
        let saved = &cx.global::<Settings>().extensions;
        let mut tidy = read_tidy(saved);
        let running = Running::read(&cx.global::<Self>().all, saved);
        let ambient = read_ambient(saved);
        let this = cx.global_mut::<Self>();
        // The lists look at whether it's still the same one, and only go through their videos again if not.
        if this.tidy.hiding == tidy.hiding {
            tidy.hiding.clone_from(&this.tidy.hiding);
        }
        this.tidy = tidy;
        this.ambient = ambient;
        let is_new_branding = this.running.branding != running.branding;
        this.running = Arc::new(running);
        if is_new_branding {
            this.brandings.clear();
            let changes = this.brandings.changes().clone();
            changes.update(cx, |_, cx| cx.notify());
        }
    }

    pub fn tidy(&self) -> &Tidy {
        &self.tidy
    }

    pub fn running(&self) -> &Arc<Running> {
        &self.running
    }

    // Whether videos have the titles that other viewers wrote.
    pub fn has_better_titles(&self) -> bool {
        !self.running.branding.is_empty()
    }

    pub fn is_on(info: &Info, cx: &App) -> bool {
        is_on(info, &cx.global::<Settings>().extensions)
    }

    pub fn options<'a>(info: &Info, cx: &'a App) -> &'a Options {
        let choices = cx.global::<Settings>().extensions.get(info.id);
        choices.map_or(&UNCHANGED, |choices| &choices.options)
    }

    // Whether the other options leave this one anything to do.
    pub fn is_available(&self, info: &Info, option: &str, options: &Options) -> bool {
        let extension = self.all.iter().find(|extension| extension.info().id == info.id);
        extension.is_none_or(|extension| extension.is_available(option, options))
    }

    // Asks only who marks parts of a video. Its length in seconds leaves out marks for another cut of it.
    pub fn segments(&self, video_id: &str, length: Option<f64>, cx: &App) -> Option<Task<Vec<Segment>>> {
        let marker = self.running.video.iter().find(|running| !running.extension.has_dislikes())?;
        let (extension, options, video_id) = (marker.extension.clone(), marker.options.clone(), video_id.to_owned());
        let extras = cx.global::<Backend>().run(async move { extension.video(&video_id, length, &options).await });
        Some(cx.background_executor().spawn(async move {
            let extras = extras.await.inspect_err(|error| log::warn!("no marks for the video: {error:#}"));
            extras.unwrap_or_default().segments
        }))
    }

    pub fn has_dislikes(&self) -> bool {
        self.running.video.iter().any(|running| running.extension.has_dislikes())
    }

    // Asks only who counts them, as a list of dislikes has no use for anything else.
    pub fn dislikes(&self, video_id: &str, cx: &App) -> Option<Task<Option<Dislikes>>> {
        let service = self.running.video.iter().find(|running| running.extension.has_dislikes())?;
        let (extension, options, video_id) = (service.extension.clone(), service.options.clone(), video_id.to_owned());
        let votes = cx.global::<Backend>().run(async move { extension.video(&video_id, None, &options).await });
        Some(cx.background_executor().spawn(async move {
            let votes = votes.await.inspect_err(|error| log::warn!("no number of dislikes: {error:#}"));
            votes.ok()?.dislikes
        }))
    }

    pub fn rated(&self, video_id: &str, rating: Rating) {
        let _ = self.ratings.send((self.running.clone(), video_id.to_owned(), rating));
    }

    // Cheap enough to call while drawing. What isn't known yet is asked for, and `redraw_with_brandings` draws the view
    // again when it arrives.
    pub fn branding(&self, video_id: &str, title: &str, cx: &App) -> Option<Rc<Branded>> {
        if self.running.branding.is_empty() || video_id.is_empty() {
            return None;
        }
        self.brandings.get(video_id, title, &self.running, cx)
    }

    pub fn redraw_with_brandings<T: 'static>(cx: &mut Context<T>) -> Subscription {
        let changes = cx.global::<Self>().brandings.changes().clone();
        cx.observe(&changes, |_, _, cx| cx.notify())
    }
}

fn read_tidy(saved: &SavedExtensions) -> Tidy {
    let choices = saved.get(TIDY.id).filter(|choices| choices.is_on == Some(true));
    choices.map(|choices| Tidy::read(&choices.options)).unwrap_or_default()
}

fn read_ambient(saved: &SavedExtensions) -> Option<Ambient> {
    let choices = saved.get(AMBIENT.id).filter(|choices| choices.is_on == Some(true));
    choices.map(|choices| Ambient::read(&choices.options))
}

pub fn hides(part: Part, cx: &App) -> bool {
    cx.global::<Tools>().tidy.hides(part)
}
