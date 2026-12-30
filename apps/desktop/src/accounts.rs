use std::time::Duration;

use anyhow::Result;
use ferristube_account::{Profile, ProfileKey, Revoked, SessionId, SignIn, Summary, open_window};
use gpui::{Context, EventEmitter, ImageSource, SharedString, Task};

use crate::backend::Backend;
use crate::settings::Folders;
use crate::streamer::Streamer;

// youtube.com renews its session cookies about this often.
const REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);

// Who is signed in, and who else could be.
pub struct Accounts {
    backend: Backend,
    pub groups: Vec<Group>,
    sign_in: Option<Task<()>>,
    switch: Option<Switch>,
    load: Option<Task<()>>,
    _refresh: Task<()>,
}

// One Google account.
pub struct Group {
    pub session: SessionId,
    pub email: Option<SharedString>,
    // Google has ended the session, so this only works after signing in again.
    pub is_ended: bool,
    pub entries: Vec<Entry>,
}

// A channel to use YouTube as.
pub struct Entry {
    pub key: Option<ProfileKey>,
    pub name: SharedString,
    pub handle: Option<SharedString>,
    pub detail: Option<SharedString>,
    pub photo: Option<ImageSource>,
    pub channel_id: Option<SharedString>,
    pub is_current: bool,
}

struct Switch {
    session: SessionId,
    key: Option<ProfileKey>,
    _task: Task<()>,
}

pub enum AccountEvent {
    Notice(SharedString),
    // Someone else is signed in now, or nobody.
    Changed { was_signed_out: bool },
}

impl EventEmitter<AccountEvent> for Accounts {}

impl Accounts {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            groups: Vec::new(),
            sign_in: None,
            switch: None,
            load: None,
            _refresh: Self::keep_signed_in(cx),
        };
        this.arrange(cx);
        this.load(cx);
        this
    }

    pub fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    pub fn is_signing_in(&self) -> bool {
        self.sign_in.is_some()
    }

    pub fn is_switching_to(&self, session: SessionId, key: Option<&ProfileKey>) -> bool {
        self.switch.as_ref().is_some_and(|switch| switch.session == session && switch.key.as_ref() == key)
    }

    pub fn current(&self) -> Option<&Entry> {
        self.groups.iter().flat_map(|group| &group.entries).find(|entry| entry.is_current)
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let summaries = self.backend.youtube.account().summaries();
        self.groups = summaries.into_iter().flat_map(Group::read).collect();
        Streamer::learn(&self.groups, cx);
        cx.notify();
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        if !self.is_signed_in() {
            self.load = None;
            return;
        }
        let youtube = self.backend.youtube.clone();
        let loaded = self.backend.run(async move { youtube.load_accounts().await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            let _ = this.update(cx, |this, cx| match loaded {
                Ok(()) => this.arrange(cx),
                Err(error) => log::warn!("the accounts didn't load: {error:#}"),
            });
        }));
    }

    fn change(&mut self, was_signed_out: bool, cx: &mut Context<Self>) {
        self.arrange(cx);
        cx.emit(AccountEvent::Changed { was_signed_out });
    }

    fn keep_signed_in(cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(refresh) = this.update(cx, |this, _| {
                    let youtube = this.backend.youtube.clone();
                    this.backend.run(async move { youtube.keep_signed_in().await })
                }) else {
                    return;
                };
                if let Err(error) = refresh.await {
                    log::warn!("{error:#}");
                    if error.is::<Revoked>() {
                        let _ = this.update(cx, |this, cx| {
                            let text = "Google signed you out. Sign in again to use your account.";
                            cx.emit(AccountEvent::Notice(text.into()));
                            this.load = None;
                            this.change(false, cx);
                        });
                    }
                }
                cx.background_executor().timer(REFRESH_INTERVAL).await;
            }
        })
    }

    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        if self.sign_in.is_some() {
            return;
        }
        let profile = cx.global::<Folders>().sign_in.clone();
        let window = self.backend.run(open_window(profile));
        let backend = self.backend.clone();
        self.sign_in = Some(cx.spawn(async move |this, cx| {
            let result = async {
                match window.await? {
                    SignIn::Cancelled => Ok(None),
                    SignIn::Cookies(cookies) => {
                        let youtube = backend.youtube.clone();
                        let was_signed_out = !youtube.account().is_signed_in();
                        let is_accepted = backend.run(async move { youtube.sign_in(&cookies).await }).await?;
                        Ok(Some((is_accepted, was_signed_out)))
                    }
                }
            };
            let result: Result<Option<(bool, bool)>> = result.await;
            let _ = this.update(cx, |this, cx| {
                this.sign_in = None;
                let notice = match result {
                    Ok(None) => return cx.notify(),
                    Ok(Some((true, was_signed_out))) => {
                        this.load = None;
                        this.change(was_signed_out, cx);
                        "You're signed in."
                    }
                    Ok(Some((false, _))) => "YouTube didn't accept the sign-in. Try again.",
                    Err(error) => {
                        log::error!("the sign-in failed: {error:#}");
                        "The sign-in didn't work. Try again."
                    }
                };
                cx.emit(AccountEvent::Notice(notice.into()));
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn switch(&mut self, session: SessionId, key: Option<ProfileKey>, cx: &mut Context<Self>) {
        if self.switch.is_some() {
            return;
        }
        let was_signed_out = !self.is_signed_in();
        let youtube = self.backend.youtube.clone();
        let chosen = key.clone();
        let switched = self.backend.run(async move { youtube.switch_account(session, chosen).await });
        let task = cx.spawn(async move |this, cx| {
            let result = switched.await;
            let _ = this.update(cx, |this, cx| {
                this.switch = None;
                let Err(error) = result else {
                    this.change(was_signed_out, cx);
                    this.load(cx);
                    return;
                };
                this.arrange(cx);
                let notice = if error.is::<Revoked>() {
                    "Google signed this account out. Sign in again to use it."
                } else {
                    log::error!("the account wasn't switched: {error:#}");
                    "The account wasn't switched. Try again."
                };
                cx.emit(AccountEvent::Notice(notice.into()));
            });
        });
        self.switch = Some(Switch { session, key, _task: task });
        cx.notify();
    }

    pub fn sign_out(&mut self, is_everyone: bool, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let signed_out = self.backend.run_blocking(move || {
            let account = youtube.account();
            if is_everyone { account.sign_out_everyone() } else { account.sign_out() }
        });
        cx.spawn(async move |this, cx| {
            let result = signed_out.await;
            let _ = this.update(cx, |this, cx| {
                let notice = if let Err(error) = result {
                    log::error!("{error:#}");
                    "Your sign-in couldn't be deleted from this computer."
                } else {
                    "You're signed out."
                };
                this.load = None;
                this.change(false, cx);
                cx.emit(AccountEvent::Notice(notice.into()));
            });
        })
        .detach();
    }
}

impl Group {
    fn read(summary: Summary) -> Vec<Self> {
        let Summary { session, google, active, is_current, is_ended } = summary;
        if google.is_empty() {
            let entry = Entry {
                key: None,
                name: "YouTube account".into(),
                handle: None,
                detail: None,
                photo: None,
                channel_id: None,
                is_current,
            };
            return vec![Self { session, email: None, is_ended, entries: vec![entry] }];
        }
        let groups = google.into_iter().map(|google| {
            let entries = google.profiles.into_iter().map(|profile| {
                let is_active = active.as_ref() == Some(&profile.key);
                Entry::new(profile, is_current && is_active)
            });
            // An ended one leads to the sign-in window, whichever channel is clicked.
            let entries = entries.take(if is_ended { 1 } else { usize::MAX }).collect();
            Self { session, email: google.email.map(Into::into), is_ended, entries }
        });
        groups.collect()
    }
}

impl Entry {
    // Whoever is signed in, as far as it's known.
    pub fn current(backend: &Backend) -> Option<Self> {
        let summaries = backend.youtube.account().summaries().into_iter();
        summaries.flat_map(Group::read).flat_map(|group| group.entries).find(|entry| entry.is_current)
    }

    fn new(profile: Profile, is_current: bool) -> Self {
        Self {
            key: Some(profile.key),
            name: profile.name.into(),
            handle: profile.handle.map(Into::into),
            detail: profile.detail.map(Into::into),
            photo: profile.photo.map(Into::into),
            channel_id: profile.channel_id.map(Into::into),
            is_current,
        }
    }
}
