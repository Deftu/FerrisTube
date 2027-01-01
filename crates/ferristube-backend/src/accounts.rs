use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use ferristube_account::{Profile, ProfileKey, Remote, Revoked, SessionId, SignIn, Summary, Way, sign_in};
use ferristube_links_sys::{Program, Programs, Registry};
use gpui::{App, Context, EventEmitter, ImageSource, SharedString, Task};

use crate::backend::Backend;

// youtube.com renews its session cookies about this often.
const REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);
// A phone that wakes up often has no network yet.
const WAKE_TRIES: u32 = 4;
const TRY_AGAIN: Duration = Duration::from_secs(15);

// What the apps do differently.
pub struct Setup {
    // Where the page to sign in on keeps its files meanwhile.
    pub profile: PathBuf,
    // What the app calls the device that it runs on.
    pub device: &'static str,
    // Hears of all accounts before anything shows them.
    pub on_arrange: fn(&[Group], &mut App),
}

// Who is signed in, and who else could be.
pub struct Accounts {
    backend: Backend,
    setup: Setup,
    pub groups: Vec<Group>,
    // The browsers that can be used to sign in, once somebody has asked.
    pub programs: Option<Programs>,
    // Short steps before and after somebody signs in, which can't be cancelled.
    step: Option<Task<()>>,
    sign_in: Option<Attempt>,
    trouble: Option<Trouble>,
    // The last sign-in went on in a browser for that reason.
    pub lacks_window: bool,
    switch: Option<Switch>,
    load: Option<Task<()>>,
    // When the cookies were renewed last. By the clock on the wall, because the others stop while a phone sleeps.
    renewed: Option<SystemTime>,
    is_renewing: bool,
    tries: u32,
    refresh: Task<()>,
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

struct Attempt {
    // Nothing for FerrisTube's own window.
    browser: Option<Program>,
    remote: Remote,
    _task: Task<()>,
}

// Why nobody is signed in, after trying it with a browser.
#[derive(Clone)]
pub enum Trouble {
    NoBrowser,
    ClosedEarly(Program),
    Failed(Program),
}

struct Switch {
    session: SessionId,
    key: Option<ProfileKey>,
    _task: Task<()>,
}

pub enum AccountEvent {
    Notice(SharedString),
    // There is more to say about signing in than a notice can.
    SignIn,
    // Someone else is signed in now, or nobody.
    Changed { was_signed_out: bool },
}

impl EventEmitter<AccountEvent> for Accounts {}

impl Accounts {
    pub fn new(setup: Setup, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            setup,
            groups: Vec::new(),
            programs: None,
            step: None,
            sign_in: None,
            trouble: None,
            lacks_window: false,
            switch: None,
            load: None,
            renewed: None,
            is_renewing: false,
            tries: 0,
            refresh: Self::keep_signed_in(cx),
        };
        this.arrange(cx);
        this.load(cx);
        this
    }

    pub fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    pub fn is_signing_in(&self) -> bool {
        self.sign_in.is_some() || self.step.is_some()
    }

    pub fn is_window_open(&self) -> bool {
        self.sign_in.as_ref().is_some_and(|attempt| attempt.browser.is_none())
    }

    // The one that waits for the person to sign in.
    pub fn open_browser(&self) -> Option<&Program> {
        self.sign_in.as_ref()?.browser.as_ref()
    }

    pub fn trouble(&self) -> Option<&Trouble> {
        self.trouble.as_ref()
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
        (self.setup.on_arrange)(&self.groups, cx);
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
                    this.is_renewing = true;
                    let youtube = this.backend.youtube.clone();
                    this.backend.run(async move { youtube.keep_signed_in().await })
                }) else {
                    return;
                };
                let refreshed = refresh.await;
                let wait = this.update(cx, |this, cx| {
                    this.is_renewing = false;
                    let tries = this.tries;
                    this.tries = 0;
                    match refreshed {
                        Ok(()) => this.renewed = Some(SystemTime::now()),
                        Err(error) => {
                            log::warn!("the sign-in wasn't renewed: {error:#}");
                            if error.is::<Revoked>() {
                                let text = "Google signed you out. Sign in again to use your account.";
                                cx.emit(AccountEvent::Notice(text.into()));
                                this.load = None;
                                this.change(false, cx);
                            } else if tries > 0 {
                                this.tries = tries - 1;
                                return TRY_AGAIN;
                            }
                        }
                    }
                    REFRESH_INTERVAL
                });
                let Ok(wait) = wait else { return };
                cx.background_executor().timer(wait).await;
            }
        })
    }

    // For a phone that slept, or an app that the system had stopped: the timer stood still, and the cookies got old.
    pub fn wake(&mut self, cx: &Context<Self>) {
        let is_fresh =
            self.renewed.and_then(|renewed| renewed.elapsed().ok()).is_some_and(|age| age < REFRESH_INTERVAL);
        if !self.is_signed_in() || is_fresh {
            return;
        }
        self.tries = WAKE_TRIES;
        if !self.is_renewing {
            self.refresh = Self::keep_signed_in(cx);
        }
    }

    // In FerrisTube's own window.
    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.find_programs(cx, |this, cx| {
            let browser = this.usable().first().map(|program| program.name.clone());
            this.start(Way::Window { browser }, cx);
        });
    }

    // In the person's own browser: this one, or else their default.
    pub fn sign_in_with(&mut self, program: Option<Program>, cx: &mut Context<Self>) {
        if self.step.is_some() {
            return;
        }
        self.cancel(cx);
        self.find_programs(cx, |this, cx| {
            if let Some(program) = program.or_else(|| this.usable().first().cloned()) {
                this.start(Way::Browser(program), cx);
            } else {
                this.fail(Trouble::NoBrowser, cx);
            }
        });
    }

    pub fn usable(&self) -> &[Program] {
        self.programs.as_ref().map_or(&[], |programs| &programs.usable)
    }

    // Whoever is signed in to the browser now is meant, even if FerrisTube hasn't noticed.
    pub fn finish(&self) {
        if let Some(attempt) = &self.sign_in {
            attempt.remote.finish();
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.trouble = None;
        self.lacks_window = false;
        if let Some(attempt) = self.sign_in.take() {
            attempt.remote.cancel();
        }
        cx.notify();
    }

    // One can be installed at any time, so each sign-in looks again.
    fn find_programs(&mut self, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        if self.is_signing_in() {
            return;
        }
        let found = self.backend.run_blocking(|| Ok(Registry::SYSTEM.programs()));
        self.step = Some(cx.spawn(async move |this, cx| {
            let found = found.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.step = None;
                this.programs = Some(found);
                then(this, cx);
            });
        }));
    }

    fn fail(&mut self, trouble: Trouble, cx: &mut Context<Self>) {
        self.trouble = Some(trouble);
        cx.emit(AccountEvent::SignIn);
        cx.notify();
    }

    fn start(&mut self, way: Way, cx: &mut Context<Self>) {
        log::info!("a sign-in begins, in {}", if matches!(way, Way::Browser(_)) { "a browser" } else { "a window" });
        self.trouble = None;
        let profile = self.setup.profile.clone();
        let remote = Remote::default();
        let browser = if let Way::Browser(program) = &way { Some(program.clone()) } else { None };
        let answer = self.backend.run(sign_in(way, profile, remote.clone()));
        let task = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| this.on_answer(answer, cx));
        });
        self.sign_in = Some(Attempt { browser, remote, _task: task });
        cx.emit(AccountEvent::SignIn);
        cx.notify();
    }

    fn on_answer(&mut self, answer: Result<SignIn>, cx: &mut Context<Self>) {
        let Some(Attempt { browser, .. }) = self.sign_in.take() else { return };
        let cookies = match answer {
            Ok(SignIn::Cookies(cookies)) => cookies,
            Ok(SignIn::Cancelled) => {
                log::info!("the sign-in was cancelled");
                return self.cancel(cx);
            }
            Ok(SignIn::UseBrowser) => return self.sign_in_with(None, cx),
            Ok(SignIn::NoWindow) => {
                self.sign_in_with(None, cx);
                self.lacks_window = true;
                return;
            }
            Ok(SignIn::ClosedEarly) => {
                return match browser {
                    Some(browser) => self.fail(Trouble::ClosedEarly(browser), cx),
                    None => cx.notify(),
                };
            }
            Err(error) => {
                log::error!("the sign-in failed: {error:#}");
                return match browser {
                    Some(browser) => self.fail(Trouble::Failed(browser), cx),
                    None => self.tell("The sign-in didn't work. Try again.", cx),
                };
            }
        };
        self.accept(cookies, |_, _| {}, cx);
    }

    // Signs in with a session that was made for this device. `then` hears whether YouTube takes it.
    pub fn accept(&mut self, cookies: String, then: impl FnOnce(bool, &mut App) + 'static, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let was_signed_out = !youtube.account().is_signed_in();
        let accepted = self.backend.run(async move { youtube.sign_in(&cookies).await });
        self.step = Some(cx.spawn(async move |this, cx| {
            let accepted = accepted.await;
            let _ = this.update(cx, |this, cx| {
                this.step = None;
                let is_accepted = matches!(accepted, Ok(true));
                let notice = match accepted {
                    Ok(true) => {
                        log::info!("signed in");
                        this.load = None;
                        this.change(was_signed_out, cx);
                        "You're signed in."
                    }
                    Ok(false) => {
                        log::warn!("YouTube didn't accept the sign-in");
                        "YouTube didn't accept the sign-in. Try again."
                    }
                    Err(error) => {
                        log::error!("the sign-in failed: {error:#}");
                        "The sign-in didn't work. Try again."
                    }
                };
                this.tell(notice, cx);
                then(is_accepted, cx);
            });
        }));
        cx.notify();
    }

    fn tell(&self, notice: &'static str, cx: &mut Context<Self>) {
        cx.emit(AccountEvent::Notice(notice.into()));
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
                    log::info!("another account is in use");
                    this.change(was_signed_out, cx);
                    this.load(cx);
                    return;
                };
                this.arrange(cx);
                let notice = if error.is::<Revoked>() {
                    log::info!("Google has signed this account out");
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
        let device = self.setup.device;
        let signed_out = self.backend.run_blocking(move || {
            let account = youtube.account();
            if is_everyone { account.sign_out_everyone() } else { account.sign_out() }
        });
        cx.spawn(async move |this, cx| {
            let result = signed_out.await;
            let _ = this.update(cx, |this, cx| {
                let notice = if let Err(error) = result {
                    log::error!("the sign-in wasn't deleted here: {error:#}");
                    format!("Your sign-in couldn't be deleted from this {device}.").into()
                } else {
                    log::info!("signed out");
                    SharedString::from("You're signed out.")
                };
                this.load = None;
                this.change(false, cx);
                cx.emit(AccountEvent::Notice(notice));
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
            // An ended one leads to signing in again, whichever channel is clicked.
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
