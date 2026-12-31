use std::collections::HashSet;
use std::mem::take;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::devices::Prepared;
use ferristube_innertube::Ad;
use ferristube_wasm::{Decision, Upcoming, Verdict, Video as Asked};
use gpui::{App, AsyncApp, Context, Task, WeakEntity};

use super::Player;
use crate::settings::Settings;
use crate::user_extensions::{Deciders, UserExtensions};
use crate::video::Video;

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
    // The video that loads next opens by itself, and not because the person picked it.
    is_expected: bool,
    // The person asked for the next video, whichever it is. Then anything can follow, also without autoplay.
    is_called: bool,
    // How many didn't play since the last one that did.
    detours: usize,
    // Where the playlist goes on after a video that took the place of one of its own.
    pub resume: Option<Rc<Video>>,
    // The video that opens next is such a one.
    stands_in: bool,
    // The ids of the ads that start without sound.
    quiet: HashSet<String>,
    breaks: Option<Task<()>>,
}

impl Coming {
    pub fn expect(&mut self, is_called: bool) {
        (self.is_expected, self.is_called) = (true, is_called);
    }

    // Instead of one that doesn't play, for whatever reason.
    pub fn expect_another(&mut self) {
        self.is_expected = true;
    }

    // Whether the video that loads now comes by itself.
    pub fn take_expected(&mut self) -> bool {
        take(&mut self.is_expected)
    }

    // Of the video that was open. What opens next is still the same.
    pub fn forget_video(&mut self) {
        self.breaks = None;
        self.quiet.clear();
    }

    // For every video that is about to load.
    pub fn on_open(&mut self) {
        if !take(&mut self.stands_in) {
            self.resume = None;
        }
    }

    pub fn on_start(&mut self) {
        self.detours = 0;
    }

    pub fn is_quiet(&self, ad: &Ad) -> bool {
        ad.video_id.as_ref().is_some_and(|id| self.quiet.contains(id))
    }
}

impl Player {
    // Starts the video, or goes on without it. What the person has picked always plays.
    pub(super) fn follow(
        &mut self,
        (prepared, decision): (Prepared, Decision),
        is_expected: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let can_leave = is_expected && self.coming.detours < MOST_DETOURS;
        let next = match &decision.verdict {
            // As if the video hadn't been there. If nothing follows it, it plays.
            Verdict::Skip if can_leave => self.next_instead(cx),
            Verdict::Replace(id) if can_leave && prepared.loaded.player.video_id != *id => {
                // What would have followed the other video follows this one.
                let course = self.watch.read(cx).course().and_then(|course| course.next.clone());
                self.coming.resume = course.or(self.coming.resume.take());
                self.coming.stands_in = true;
                Some(Rc::new(Video::with_id(id.clone())))
            }
            _ => None,
        };
        let Some(next) = next else { return self.begin(prepared, &decision, cx) };
        self.coming.detours += 1;
        self.go_on_with_another(next, cx);
        Ok(())
    }

    // Somebody can have paused it meanwhile.
    pub(super) fn go_on_with_another(&mut self, next: Rc<Video>, cx: &mut Context<Self>) {
        let is_held_back = self.is_held_back;
        self.coming.expect_another();
        self.show_video(next, 0.0, cx);
        self.is_held_back = is_held_back;
    }

    fn next_instead(&self, cx: &App) -> Option<Rc<Video>> {
        let open = self.video.as_ref().map(|video| &video.id);
        let (next, _) = self.next_video(cx)?;
        let is_part = self.has_next_part(cx);
        // Autoplay stops where nobody sees the app.
        let may_follow = self.coming.is_called || is_part || self.is_visible && cx.global::<Settings>().autoplay;
        (may_follow && Some(&next.id) != open).then_some(next)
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
                    this.mark_bar();
                    // The end of the video can be waiting for this.
                    this.wake(cx);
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
    this: &WeakEntity<Player>,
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
    let channel = this.read_with(cx, |this, _| Some(this.facts.as_ref()?.channel.clone())).ok().flatten().flatten();
    let channel = channel.unwrap_or_default();
    let is_live = player.is_live();
    let video = Asked {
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
pub async fn permitted(this: &WeakEntity<Player>, ads: Vec<Ad>, cx: &mut AsyncApp) -> Vec<Ad> {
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
async fn can_ask(this: &WeakEntity<Player>, page_patience: Duration, cx: &mut AsyncApp) -> bool {
    let started = Instant::now();
    loop {
        let now = this.read_with(cx, |this, cx| (UserExtensions::get(cx).deciders(), this.facts.is_some()));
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

async fn wait_for_page(this: &WeakEntity<Player>, cx: &mut AsyncApp) {
    let started = Instant::now();
    let is_missing = |this: &Player, cx: &App| this.watch.read(cx).is_loading();
    while started.elapsed() < NEXT_PATIENCE && this.read_with(cx, is_missing).unwrap_or(false) {
        cx.background_executor().timer(CHECK).await;
    }
}

// Everything that comes next goes through here.
async fn ask(this: &WeakEntity<Player>, video: Asked, cx: &mut AsyncApp) -> Decision {
    let answer = this.read_with(cx, |this, cx| {
        let advert_for = this.video.as_ref().filter(|_| video.is_advert).map(|video| video.id.to_string());
        let upcoming = Upcoming { video, advert_for };
        let is_public = this.facts.as_ref().is_some_and(|facts| facts.is_public);
        UserExtensions::get(cx).before_play(&upcoming, is_public, cx)
    });
    match answer {
        Ok(answer) => answer.await,
        Err(_) => Decision::default(),
    }
}

// Without one, YouTube hasn't said yet which it will be.
fn advert(ad: Option<&Ad>) -> Asked {
    Asked {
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
