mod news;
mod pictures;

use std::collections::VecDeque;
use std::fs::{create_dir_all, write};
use std::path::PathBuf;

use anyhow::Error;
use ferristube_account::Identity;
use ferristube_innertube::{Notification, Notifications};
use ferristube_notifications_sys::{Center, Failure, New, Notification as SystemNotification, Pace, Sender};
use futures::channel::mpsc::UnboundedReceiver;
use futures::future::join;
use gpui::App;

use self::news::SavedNews;
use self::pictures::Pictures;
use crate::app_icon::AppIcon;
use crate::backend::Backend;
use crate::settings::{Folders, Settings};

pub const IS_SUPPORTED: bool = Center::IS_SUPPORTED;
// Not a YouTube ID. Leads to the bell.
pub const MORE: &str = "more";
// Windows keeps no more of one app.
const MOST: usize = 20;
// Windows refuses more than 5 kB, and shows much less.
const LONGEST_TEXT: usize = 300;
const LONGEST_HEADLINE: usize = 80;

// What the bell shows, as notifications of the system.
pub struct DesktopNotifications {
    backend: Backend,
    is_on: bool,
    icon: AppIcon,
    cache: PathBuf,
    center: Option<Center>,
    news: SavedNews,
    pace: Pace,
    shown: VecDeque<Notification>,
}

pub struct Prepared {
    sent: Option<Notification>,
    notification: SystemNotification,
}

impl DesktopNotifications {
    pub fn new(cx: &App) -> Self {
        let folders = cx.global::<Folders>();
        Self {
            backend: cx.global::<Backend>().clone(),
            is_on: false,
            icon: AppIcon::default(),
            cache: folders.cache.clone(),
            center: None,
            news: SavedNews::new(folders.settings.with_file_name("notifications.json")),
            pace: Pace::default(),
            shown: VecDeque::new(),
        }
    }

    pub fn load(&self) -> impl Future<Output = SavedNews> + use<> {
        let mut news = self.news.clone();
        let loaded = self.backend.run_blocking(move || {
            news.load();
            Ok(news)
        });
        let unread = self.news.clone();
        async move { loaded.await.unwrap_or(unread) }
    }

    // Everything there was before the switch was turned on is old. A start of the app goes on where it was.
    pub fn start(&mut self, news: SavedNews, cx: &App) -> Option<UnboundedReceiver<String>> {
        self.news = news;
        self.follow_settings(true, cx)
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    pub fn pace(&self) -> &Pace {
        &self.pace
    }

    // Hands out the clicks when there is something to listen to for the first time.
    pub fn follow_settings(&mut self, is_start: bool, cx: &App) -> Option<UnboundedReceiver<String>> {
        let settings = cx.global::<Settings>();
        let (was_on, old_icon) = (self.is_on, self.icon);
        (self.is_on, self.icon) = (settings.desktop_notifications && IS_SUPPORTED, settings.app_icon);
        if self.is_on == was_on && (self.icon == old_icon || !self.is_on) {
            return None;
        }
        if !self.is_on {
            self.shown.clear();
            if let Some(center) = &self.center {
                center.unregister();
            }
            let pictures = self.pictures();
            self.backend.finish(async move { pictures.remove().await });
            return None;
        }
        if !was_on {
            self.pace = Pace::default();
            if !is_start {
                self.news.change(&self.backend, |news| news.start_over());
            }
        }
        let clicks = self.center.is_none().then(|| {
            let (center, clicks) = Center::start();
            self.center = Some(center);
            clicks
        });
        self.register();
        clicks
    }

    fn pictures(&self) -> Pictures {
        Pictures::new(self.cache.join("notifications"))
    }

    fn register(&self) {
        // Windows remembers the picture by its name.
        let icon = self.cache.join(format!("app-icon-{}.png", self.icon.id()));
        if let Some(center) = &self.center {
            center.register(Sender { name: "FerrisTube".into(), icon: icon.clone() });
        }
        let (folder, picture) = (self.cache.clone(), self.icon.picture());
        self.backend.finish(self.backend.run_blocking(move || {
            create_dir_all(folder)?;
            Ok(write(icon, picture)?)
        }));
    }

    // For when someone else is signed in, or nobody.
    pub fn change_account(&mut self) {
        self.clear();
        self.pace = Pace::default();
        let sessions = self.backend.youtube.account().summaries();
        let sessions: Vec<_> = sessions.into_iter().map(|summary| format!("{}/", summary.session)).collect();
        self.news.change(&self.backend, |news| {
            news.retain(|who| sessions.iter().any(|session| who.starts_with(session)));
        });
    }

    pub fn clear(&mut self) {
        if !self.shown.is_empty()
            && let Some(center) = &self.center
        {
            center.clear();
        }
        self.shown.clear();
    }

    // Nothing would answer a click once the app has closed.
    pub fn close(&mut self) {
        self.shown.clear();
        if let Some(center) = self.center.take() {
            center.clear();
            self.backend.finish(self.backend.run_blocking(move || {
                center.close();
                Ok(())
            }));
        }
    }

    // What the bell shows if this is YouTube's count.
    pub fn badge(&self, who: &Identity, count: u32) -> u32 {
        self.news.get().badge(&key(who), count)
    }

    // Whether the list has something new to show.
    pub fn count(&mut self, who: &Identity, count: u32, can_show: bool) -> bool {
        self.is_on && {
            self.pace.succeed();
            self.news.change(&self.backend, |news| news.count(&key(who), count, can_show))
        }
    }

    pub fn fail(&mut self, error: &Error) {
        // Instead of an answer, YouTube can send a page that asks whether this is a person.
        let is_bot_check = error.chain().any(|cause| {
            let status = cause.downcast_ref::<reqwest::Error>().and_then(reqwest::Error::status);
            let is_page = |error: &serde_json::Error| error.is_syntax() || error.is_eof();
            status.is_some_and(|status| matches!(status.as_u16(), 403 | 429))
                || cause.downcast_ref::<serde_json::Error>().is_some_and(is_page)
        });
        self.pace.fail(if is_bot_check { Failure::BotCheck } else { Failure::Usual });
    }

    // `count` is what led to the list.
    pub fn look(&mut self, who: &Identity, count: u32, list: &Notifications) -> New {
        self.news.look(&self.backend, &key(who), count, list)
    }

    // The person looks at the list in the bell.
    pub fn open(&mut self, who: &Identity, list: &Notifications) {
        self.pace.succeed();
        self.clear();
        self.news.open(&self.backend, &key(who), list);
    }

    pub fn prepare(&self, new: New, list: Notifications, cx: &App) -> impl Future<Output = Vec<Prepared>> + use<> {
        let client = cx.http_client();
        let pictures = self.pictures();
        let backend = self.backend.clone();
        let sent = list.sections.into_iter().flat_map(|section| section.items).enumerate();
        let sent: Vec<_> = sent.filter(|(index, _)| new.items.contains(index)).map(|(_, sent)| sent).collect();
        async move {
            let loaded = backend.run(async move {
                let mut prepared = Vec::new();
                for sent in sent {
                    let load = |address| pictures.load(client.as_ref(), address);
                    let (avatar, picture) = join(load(sent.avatar.as_deref()), load(sent.picture.as_deref())).await;
                    let (title, text) = headline(&sent.text);
                    let id = sent.id.clone();
                    let notification =
                        SystemNotification { id, title, text, avatar, picture, is_silent: !prepared.is_empty() };
                    prepared.push(Prepared { sent: Some(sent), notification });
                }
                if new.more > 0 {
                    let title = match (new.more, prepared.is_empty()) {
                        (1, true) => "1 new notification".into(),
                        (1, false) => "1 more notification".into(),
                        (more, true) => format!("{more} new notifications"),
                        (more, false) => format!("{more} more notifications"),
                    };
                    let is_silent = !prepared.is_empty();
                    let notification = SystemNotification { id: MORE.into(), title, is_silent, ..Default::default() };
                    prepared.push(Prepared { sent: None, notification });
                }
                Ok(prepared)
            });
            loaded.await.unwrap_or_default()
        }
    }

    pub fn show(&mut self, prepared: Vec<Prepared>) {
        let Some(center) = self.center.as_ref().filter(|_| self.is_on) else { return };
        for Prepared { sent, notification } in prepared {
            center.show(notification);
            self.shown.extend(sent);
        }
        let old = self.shown.len().saturating_sub(MOST);
        self.shown.drain(..old);
    }

    // The one that was clicked.
    pub fn take(&mut self, id: &str) -> Option<Notification> {
        let index = self.shown.iter().position(|sent| sent.id == id)?;
        self.shown.remove(index)
    }
}

fn key(who: &Identity) -> String {
    let profile = who.profile.as_ref();
    let index = profile.map_or("", |profile| &profile.index);
    let page = profile.and_then(|profile| profile.page.as_deref()).unwrap_or_default();
    format!("{}/{index}/{page}", who.session)
}

// Windows cuts the first line off much sooner than the second. YouTube puts what happened before a colon.
fn headline(text: &str) -> (String, Option<String>) {
    let text: String = text.chars().filter(|letter| !letter.is_control()).take(LONGEST_TEXT).collect();
    match text.split_once(": ") {
        Some((start, rest)) if start.chars().count() <= LONGEST_HEADLINE && !rest.trim().is_empty() => {
            (format!("{start}:"), Some(rest.to_owned()))
        }
        _ => (text, None),
    }
}
