mod cover;
mod me;

use std::rc::Rc;

use ferristube_innertube::RichText;
use ferristube_processes_sys::{IS_SUPPORTED, watch};
use ferristube_streamer::{BROADCASTERS, Choices, Cover, Covers, Mode};
use futures::StreamExt;
use gpui::{App, Global, SharedString, Task};

pub use self::cover::{cover_panel, small_cover};
pub use self::me::{Me, YOU};
use crate::accounts::Group;
use crate::extensions::Extensions;
use crate::settings::Settings;

// In place of the title of a private or unlisted video.
pub const TITLE_HIDDEN: &str = "Title hidden";

// Streamer mode. Observe it as a global to hear when it turns on or off, or when the person's accounts change.
pub struct Streamer {
    now: Now,
    // Goes up with every change, for what is derived from it.
    revision: u64,
    watch: Option<Task<()>>,
}

#[derive(Clone, Default, PartialEq)]
struct Now {
    // Nothing while the extension is switched off.
    choices: Option<Choices>,
    mode: Mode,
    is_on: bool,
    covers: Covers,
    me: Rc<Me>,
}

impl Global for Streamer {}

impl Streamer {
    // Covers everything from the first frame on if it may have to.
    pub fn start(cx: &mut App) {
        let mode = Mode::new(cx.global::<Settings>().streamer_mode);
        cx.set_global(Self { now: Now { mode, ..Now::default() }, revision: 0, watch: None });
        Self::follow(cx);
        cx.observe_global::<Extensions>(Self::follow).detach();
    }

    fn follow(cx: &mut App) {
        let choices = cx.global::<Extensions>().streamer().copied().map(|choices| Choices {
            starts_with_broadcasts: choices.starts_with_broadcasts && IS_SUPPORTED,
            ..choices
        });
        let this = cx.global::<Self>();
        if this.now.choices == choices {
            return;
        }
        let needs_watch = choices.is_some_and(|choices| choices.starts_with_broadcasts);
        if needs_watch != this.watch.is_some() {
            let watch = needs_watch.then(|| Self::watch(cx));
            cx.global_mut::<Self>().watch = watch;
        }
        Self::change(cx, |now| {
            now.choices = choices;
            if !needs_watch {
                now.mode.forget_broadcasts();
            }
        });
    }

    fn watch(cx: &App) -> Task<()> {
        let mut broadcasts = watch(BROADCASTERS);
        cx.spawn(async move |cx| {
            while let Some(is_broadcasting) = broadcasts.next().await {
                cx.update(|cx| Self::change(cx, |now| now.mode.hear(is_broadcasting)));
            }
        })
    }

    fn change(cx: &mut App, change: impl FnOnce(&mut Now)) {
        let mut now = cx.global::<Self>().now.clone();
        change(&mut now);
        now.is_on = now.choices.is_some_and(|choices| now.mode.is_on(choices));
        now.covers = now.choices.filter(|_| now.is_on).map(|choices| choices.covers).unwrap_or_default();
        // `global_mut` tells everyone that something is new.
        if now != cx.global::<Self>().now {
            let this = cx.global_mut::<Self>();
            this.now = now;
            this.revision += 1;
            cx.refresh_windows();
        }
    }

    // From the button or the key for it. It turns the extension on if it has to.
    pub fn toggle(cx: &mut App) {
        let is_on = !cx.global::<Self>().is_on();
        Self::set(is_on, cx);
    }

    pub fn set(is_on: bool, cx: &mut App) {
        if is_on && !cx.global::<Self>().is_available() {
            Extensions::change(&ferristube_streamer::INFO, |choices| choices.is_on = Some(true), cx);
            Self::follow(cx);
        }
        cx.global_mut::<Settings>().streamer_mode = is_on;
        cx.global::<Settings>().save(cx);
        Self::change(cx, |now| now.mode.set(is_on));
    }

    pub fn learn(groups: &[Group], cx: &mut App) {
        let me = Me::read(groups);
        Self::change(cx, |now| now.me = Rc::new(me));
    }

    pub fn is_available(&self) -> bool {
        self.now.choices.is_some()
    }

    pub fn is_on(&self) -> bool {
        self.now.is_on
    }

    // Because OBS runs, and not because the person asked for it.
    pub fn is_on_by_itself(&self) -> bool {
        let Now { choices, mode, is_on, .. } = &self.now;
        *is_on && !mode.is_on_by_hand && choices.is_some_and(|choices| mode.is_on_by_itself(choices))
    }

    // Whether it's known if OBS runs.
    pub fn is_settled(&self) -> bool {
        self.watch.is_none() || self.now.mode.has_looked()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn covers(&self, cover: Cover) -> bool {
        self.now.covers.has(cover)
    }

    // Who has to stay unknown. Nothing if nobody has to.
    pub fn hidden(&self) -> Option<&Rc<Me>> {
        self.covers(Cover::Account).then_some(&self.now.me)
    }

    // Also while the account doesn't have to stay unknown.
    pub fn me(&self) -> &Me {
        &self.now.me
    }
}

pub fn covers(cover: Cover, cx: &App) -> bool {
    cx.global::<Streamer>().covers(cover)
}

// Whether this is a channel of the person that nobody may recognise.
pub fn is_hidden_channel(id: Option<&SharedString>, cx: &App) -> bool {
    let hidden = cx.global::<Streamer>().hidden();
    hidden.is_some_and(|me| id.is_some_and(|id| me.has_channel(id)))
}

// A channel's name as it may be seen.
pub fn channel_label(name: &SharedString, id: Option<&SharedString>, cx: &App) -> SharedString {
    let Some(me) = cx.global::<Streamer>().hidden() else { return name.clone() };
    let is_own = id.map_or_else(|| me.has_name(name), |id| me.has_channel(id));
    if is_own { YOU.into() } else { name.clone() }
}

// Whoever shows the title or picture of a video says whether it's known that everyone can see it. If nobody knows, it
// counts as private.
pub fn is_title_covered(is_public: bool, cx: &App) -> bool {
    !is_public && covers(Cover::Titles, cx)
}

// A video's title as it may be seen.
pub fn shown_title(title: &SharedString, is_public: bool, cx: &App) -> SharedString {
    if is_title_covered(is_public, cx) { TITLE_HIDDEN.into() } else { without_handles(title, cx) }
}

// Words by others, which can name the person.
pub fn without_handles(text: &SharedString, cx: &App) -> SharedString {
    let hidden = cx.global::<Streamer>().hidden().and_then(|me| me.leave_out(text));
    hidden.map_or_else(|| text.clone(), Into::into)
}

// Nothing if there is nothing to hide in it.
pub fn without_me(text: &RichText, me: &Me) -> Option<RichText> {
    me.leave_out_of(text)
}
