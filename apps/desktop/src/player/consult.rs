use std::collections::HashSet;
use std::mem::take;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::devices::Prepared;
use ferristube_innertube::Ad;
use ferristube_wasm::{Decision, Upcoming, Verdict, Video};
use gpui::{App, AsyncApp, Context, Task, WeakEntity};

use super::view::{PlayerEvent, PlayerView};
use crate::navigation::Place;
use crate::user_extensions::{Deciders, UserExtensions};

// Only the page says whether a video is public, and it loads at the same time.
const PAGE_PATIENCE: Duration = Duration::from_millis(500);
// Nobody waits for a video that comes by itself.
const LONG_PAGE_PATIENCE: Duration = Duration::from_secs(2);
// For what comes after a video that doesn't play, which often only its page says.
const NEXT_PATIENCE: Duration = Duration::from_secs(5);
const START_PATIENCE: Duration = Duration::from_secs(2);
const CHECK: Duration = Duration::from_millis(20);
// Extensions could send the player around in circles.
const MOST_DETOURS: usize = 10;

// What comes next, as far as extensions have a say in it.
#[derive(Default)]
pub struct Coming {
    // The id of a video that opens by itself, and not because the person picked it.
    expected: Option<String>,
    // The person asked for the next video, whichever it is. Then anything can follow, also without autoplay.
    is_called: bool,
    // How many didn't play since the last one that did.
    detours: usize,
    // Waits to hear whether anything follows it.
    held: Option<Held>,
    // The ids of the ads that start without sound.
    quiet: HashSet<String>,
    breaks: Option<Task<()>>,
}

struct Held {
    prepared: Prepared,
    decision: Decision,
    start: f64,
}

impl Coming {
    // Of the video that was open. What opens next is still the same.
    pub fn forget_video(&mut self) {
        (self.held, self.breaks) = (None, None);
        self.quiet.clear();
    }

    pub fn on_start(&mut self) {
        self.detours = 0;
    }

    pub fn is_quiet(&self, ad: &Ad) -> bool {
        ad.video_id.as_ref().is_some_and(|id| self.quiet.contains(id))
    }

    // Whether the video that opens now does so by itself.
    pub fn take_expected(&mut self, video_id: &str) -> bool {
        self.expected.take().is_some_and(|expected| expected == video_id)
    }
}

impl PlayerView {
    // This video comes next without being picked, by itself or because the person asked for the next one.
    pub fn expect(&mut self, place: &Place, is_called: bool) {
        self.coming.is_called = is_called;
        self.coming.expected = match place {
            Place::Video { video_id, .. } => Some(video_id.clone()),
            _ => None,
        };
    }

    pub fn is_next_called(&self) -> bool {
        self.coming.is_called
    }

    // Starts the video, or goes on without it. What the person has picked always plays.
    pub(super) fn follow(
        &mut self,
        (prepared, decision): (Prepared, Decision),
        start: f64,
        is_expected: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let can_leave = is_expected && self.coming.detours < MOST_DETOURS;
        match &decision.verdict {
            Verdict::Skip if can_leave => {
                self.coming.detours += 1;
                self.coming.held = Some(Held { prepared, decision, start });
                cx.emit(PlayerEvent::PassedOver);
                Ok(())
            }
            Verdict::Replace(id) if can_leave && Some(id) != self.video_id.as_ref() => {
                self.coming.detours += 1;
                cx.emit(PlayerEvent::Instead(id.clone()));
                Ok(())
            }
            _ => self.start(prepared, &decision, start, cx).map(|()| cx.emit(PlayerEvent::Loaded)),
        }
    }

    // Nothing follows the video that was passed over.
    pub fn play_held(&mut self, cx: &mut Context<Self>) {
        let Some(Held { prepared, decision, start }) = self.coming.held.take() else { return };
        let started = self.follow((prepared, decision), start, false, cx);
        self.on_followed(started, start, cx);
    }

    // One after the other, because an extension only has room for a few questions at once.
    pub(super) fn consult_about_breaks(&mut self, cx: &mut Context<Self>) {
        if self.breaks.is_empty() || UserExtensions::get(cx).deciders() == Deciders::Nobody {
            return;
        }
        self.breaks.hold();
        self.coming.breaks = Some(cx.spawn(async move |this, cx| {
            let next = |this: &mut Self| this.breaks.unsettled().map(|(index, ads, more)| (index, ads.to_vec(), more));
            while let Ok(Some((index, ads, has_more))) = this.update(cx, |this, _| next(this)) {
                let ads = permitted(&this, ads, cx).await;
                let has_more = has_more && ask(&this, advert(None), cx).await.verdict != Verdict::Skip;
                let settled = this.update(cx, |this, cx| {
                    this.breaks.settle(index, ads, has_more);
                    cx.notify();
                });
                if settled.is_err() {
                    break;
                }
            }
        }));
    }
}

// Before anything of a video plays. Without an extension that has a say, it costs one look.
pub async fn consult(
    this: &WeakEntity<PlayerView>,
    mut prepared: Prepared,
    is_expected: bool,
    cx: &mut AsyncApp,
) -> (Prepared, Decision) {
    if !can_ask(this, if is_expected { LONG_PAGE_PATIENCE } else { PAGE_PATIENCE }, cx).await {
        return (prepared, Decision::default());
    }
    let ads = take(&mut prepared.loaded.player.ads);
    prepared.loaded.player.ads = permitted(this, ads, cx).await;
    let player = &prepared.loaded.player;
    let channel = this.read_with(cx, |this, _| this.facts.channel.clone()).ok().flatten().unwrap_or_default();
    let is_live = player.is_live();
    let video = Video {
        id: player.video_id.clone(),
        title: player.title.clone(),
        channel_id: channel.0.into(),
        channel_name: channel.1.into(),
        length: Some(player.duration).filter(|&length| length > 0.0 && !is_live),
        is_live,
        is_short: false,
        is_advert: false,
    };
    let decision = ask(this, video, cx).await;
    if is_expected && decision.verdict != Verdict::Play {
        wait_for_page(this, cx).await;
    }
    (prepared, decision)
}

// The ones that may play.
pub async fn permitted(this: &WeakEntity<PlayerView>, ads: Vec<Ad>, cx: &mut AsyncApp) -> Vec<Ad> {
    let deciders = this.read_with(cx, |_, cx| UserExtensions::get(cx).deciders());
    if deciders.is_ok_and(|deciders| deciders == Deciders::Nobody) {
        return ads;
    }
    let mut kept = Vec::with_capacity(ads.len());
    for ad in ads {
        let Decision { verdict, is_muted, .. } = ask(this, advert(Some(&ad)), cx).await;
        if verdict == Verdict::Skip {
            continue;
        }
        if let Some(id) = ad.video_id.clone().filter(|_| is_muted) {
            let _ = this.update(cx, |this, _| this.coming.quiet.insert(id));
        }
        kept.push(ad);
    }
    kept
}

// Waits for extensions that are still starting, and for the page.
async fn can_ask(this: &WeakEntity<PlayerView>, page_patience: Duration, cx: &mut AsyncApp) -> bool {
    let started = Instant::now();
    loop {
        let now = this.read_with(cx, |this, cx| (UserExtensions::get(cx).deciders(), this.facts.is_public.is_some()));
        let is_due = match now {
            Err(_) | Ok((Deciders::Nobody, _)) => return false,
            Ok((Deciders::Starting, _)) => started.elapsed() >= START_PATIENCE,
            Ok((Deciders::Ready, knows_page)) => knows_page || started.elapsed() >= page_patience,
        };
        if is_due {
            return true;
        }
        cx.background_executor().timer(CHECK).await;
    }
}

async fn wait_for_page(this: &WeakEntity<PlayerView>, cx: &mut AsyncApp) {
    let started = Instant::now();
    let is_missing = |this: &PlayerView, _: &App| this.facts.is_public.is_none();
    while started.elapsed() < NEXT_PATIENCE && this.read_with(cx, is_missing).unwrap_or(false) {
        cx.background_executor().timer(CHECK).await;
    }
}

// Everything that comes next goes through here.
async fn ask(this: &WeakEntity<PlayerView>, video: Video, cx: &mut AsyncApp) -> Decision {
    let answer = this.read_with(cx, |this, cx| {
        let advert_for = this.video_id.clone().filter(|_| video.is_advert);
        let upcoming = Upcoming { video, advert_for };
        UserExtensions::get(cx).before_play(&upcoming, this.facts.is_public == Some(true), cx)
    });
    match answer {
        Ok(answer) => answer.await,
        Err(_) => Decision::default(),
    }
}

// Without one, YouTube hasn't said yet which it will be.
fn advert(ad: Option<&Ad>) -> Video {
    Video {
        id: ad.and_then(|ad| ad.video_id.clone()).unwrap_or_default(),
        title: ad.and_then(|ad| ad.title.clone()).unwrap_or_default(),
        channel_id: String::new(),
        channel_name: String::new(),
        length: ad.and_then(|ad| ad.duration),
        is_live: false,
        is_short: false,
        is_advert: true,
    }
}
