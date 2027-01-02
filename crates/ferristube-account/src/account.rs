// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::sync::Arc;
use std::time::Duration;
use std::{fmt, mem};

use anyhow::{Context, Result, bail, ensure};
use parking_lot::{Mutex, RwLock};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, ORIGIN, SET_COOKIE};
use reqwest::{Client, Error, Request, Response, StatusCode, Url};
use tokio::task::spawn_blocking;

use crate::guest::Guest;
use crate::identity::{Identity, ProfileKey};
use crate::pref::Choices;
use crate::profile::GoogleAccount;
use crate::saved::{SavedAccount, Summary};
use crate::session::{Session, SessionId};
use crate::store::Store;

const ACCOUNTS: &str = "https://accounts.youtube.com";
// What youtube.com sends: a placeholder for "whatever the current token is".
const ROTATE_BODY: &str = r#"[000,"-0000000000000000000"]"#;

// Who uses the app: one of the saved Google sign-ins, or a guest. The default one is never saved.
#[derive(Clone, Default)]
pub struct Account {
    state: Arc<RwLock<State>>,
    // Held while saved sign-ins are changed, so that an older one can't replace a newer one.
    saving: Arc<Mutex<()>>,
    store: Store,
    guest: Arc<Guest>,
}

#[derive(Default)]
struct State {
    accounts: Vec<SavedAccount>,
    current: Option<SessionId>,
    // A sign-in that YouTube hasn't confirmed yet.
    candidate: Option<Session>,
}

impl State {
    fn current(&self) -> Option<&SavedAccount> {
        let current = self.current?;
        self.accounts.iter().find(|account| account.id() == current)
    }

    fn account(&mut self, id: SessionId) -> Option<&mut SavedAccount> {
        self.accounts.iter_mut().find(|account| account.id() == id)
    }

    fn session(&self, id: SessionId) -> Option<&Session> {
        let saved = self.accounts.iter().map(|account| &account.session);
        saved.chain(&self.candidate).find(|session| session.id == id && !session.is_ended())
    }

    fn remove(&mut self, id: SessionId) {
        self.accounts.retain(|account| account.id() != id);
        self.current = self.current.filter(|current| *current != id);
    }
}

#[derive(Debug)]
pub struct Revoked;

impl fmt::Display for Revoked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Google signed this account out")
    }
}

impl std::error::Error for Revoked {}

impl Account {
    pub fn load() -> Self {
        let store = Store::LASTING;
        let (accounts, current) = store.load();
        let state = State { accounts, current, candidate: None };
        Self { state: Arc::new(RwLock::new(state)), saving: Arc::default(), store, guest: Arc::new(Guest::load()) }
    }

    pub fn is_signed_in(&self) -> bool {
        self.state.read().current.is_some()
    }

    // Changes with every sign-in, even with the same account, and with every choice of a channel.
    pub fn identity(&self) -> Option<Identity> {
        self.state.read().current().map(SavedAccount::identity)
    }

    pub fn has_session(&self, id: SessionId) -> bool {
        self.state.read().session(id).is_some()
    }

    pub fn summaries(&self) -> Vec<Summary> {
        let state = self.state.read();
        state.accounts.iter().map(|account| account.summary(state.current)).collect()
    }

    // The session can already send requests, but nobody is signed in with it before `finish_sign_in`.
    pub fn start_sign_in(&self, cookies: &str) -> SessionId {
        let session = Session::new(cookies);
        let id = session.id;
        self.state.write().candidate = Some(session);
        id
    }

    pub fn cancel_sign_in(&self, id: SessionId) {
        self.state.write().candidate.take_if(|session| session.id == id);
    }

    // Blocks. Whoever was signed in before stays if it fails.
    pub fn finish_sign_in(&self, id: SessionId, google: Vec<GoogleAccount>, active: ProfileKey) -> Result<()> {
        let _guard = self.saving.lock();
        let session = self.state.write().candidate.take_if(|session| session.id == id);
        let mut account = SavedAccount::new(session.context("another sign-in was started")?);
        account.describe(google, active);
        self.store.add(&account)?;
        // Another copy of the app may have added some.
        let saved = self.store.accounts();
        let mut state = self.state.write();
        for other in saved {
            if other.id() != id && state.account(other.id()).is_none() {
                state.accounts.push(other);
            }
        }
        state.accounts.push(account);
        state.current = Some(id);
        drop(state);
        self.replace_older(id);
        Ok(())
    }

    // Blocks. `active` is whom YouTube was asked as.
    pub fn describe(&self, id: SessionId, google: Vec<GoogleAccount>, active: ProfileKey) -> Result<()> {
        let _guard = self.saving.lock();
        let is_changed = self
            .state
            .write()
            .account(id)
            .filter(|account| !account.session.is_ended())
            .is_some_and(|account| account.describe(google.clone(), active.clone()));
        if is_changed {
            self.store.change(id, |account| {
                account.describe(google, active);
            })?;
            self.replace_older(id);
        }
        Ok(())
    }

    // Signing in again with the same Google account leaves two sessions, and only the later one counts.
    // `saving` has to be held.
    fn replace_older(&self, id: SessionId) {
        let mut state = self.state.write();
        let current = state.current;
        let Some(google) = state.account(id).map(|account| account.google.clone()) else { return };
        let mut changed = Vec::new();
        for account in &mut state.accounts {
            if account.id() < id && current != Some(account.id()) && account.forget_google(&google) {
                changed.push((account.id(), account.google.is_empty()));
            }
        }
        state.accounts.retain(|account| !changed.contains(&(account.id(), true)));
        drop(state);
        for (old, is_empty) in changed {
            let result = if is_empty {
                self.store.delete(old)
            } else {
                self.store.change(old, |account| {
                    account.forget_google(&google);
                })
            };
            if let Err(error) = result {
                log::warn!("couldn't replace an older sign-in: {error:#}");
            }
        }
    }

    // Fails with `Revoked` if Google has ended the session. Then nobody else is signed in instead.
    pub async fn choose(&self, client: &Client, id: SessionId, profile: Option<ProfileKey>) -> Result<()> {
        let is_current = self.state.read().current == Some(id);
        // A session that wasn't used for a while has old cookies, and may have been ended meanwhile.
        if !is_current {
            match self.renew(client, id).await {
                Ok(None) => {}
                Ok(Some(_)) => bail!(Revoked),
                Err(error) => log::warn!("a session that wasn't used for a while isn't renewed: {error:#}"),
            }
        }
        let account = self.clone();
        spawn_blocking(move || account.switch(id, profile)).await?
    }

    fn switch(&self, id: SessionId, profile: Option<ProfileKey>) -> Result<()> {
        let _guard = self.saving.lock();
        let mut state = self.state.write();
        let account = state.account(id).filter(|account| !account.session.is_ended());
        let account = account.context("the account isn't there anymore")?;
        if let Some(profile) = profile.clone() {
            account.choose(profile);
        }
        state.current = Some(id);
        drop(state);
        let saved = self.store.change(id, |account| {
            if let Some(profile) = profile {
                account.choose(profile);
            }
        });
        if let Err(error) = saved.and_then(|()| self.store.set_current(Some(id))) {
            log::warn!("the chosen account won't be remembered: {error:#}");
        }
        Ok(())
    }

    // Blocks. The other accounts stay saved.
    pub fn sign_out(&self) -> Result<()> {
        let _guard = self.saving.lock();
        let mut state = self.state.write();
        let Some(id) = state.current else { return Ok(()) };
        state.remove(id);
        drop(state);
        self.store.delete(id)
    }

    // Blocks.
    pub fn sign_out_everyone(&self) -> Result<()> {
        let _guard = self.saving.lock();
        let accounts = mem::take(&mut *self.state.write()).accounts;
        let ids: Vec<_> = accounts.iter().map(SavedAccount::id).collect();
        self.store.delete_all(&ids)
    }

    // Google has ended it. Who it was is kept, to offer signing in again. Returns whether it was in use, or
    // nothing if it had ended before.
    fn end(&self, id: SessionId) -> Option<bool> {
        let _guard = self.saving.lock();
        let mut state = self.state.write();
        let account = state.account(id).filter(|account| !account.session.is_ended())?;
        account.session.end();
        let is_known = !account.google.is_empty();
        let was_current = state.current.take_if(|current| *current == id).is_some();
        if !is_known {
            state.remove(id);
        }
        drop(state);
        let saved = if is_known {
            let changed = self.store.change(id, |account| account.session.end());
            changed.and_then(|()| if was_current { self.store.set_current(None) } else { Ok(()) })
        } else {
            self.store.delete(id)
        };
        if let Err(error) = saved {
            log::warn!("the sign-in wasn't deleted here: {error:#}");
        }
        Some(was_current)
    }

    fn save_rotated(&self, id: SessionId) -> Result<()> {
        let _guard = self.saving.lock();
        let session = self.state.write().account(id).map(|account| account.session.clone());
        let Some(session) = session.filter(|session| !session.is_ended()) else { return Ok(()) };
        self.store.change(id, |account| account.session = session)
    }

    // Sends the request as the session `id`, or as the guest without one, and keeps the cookies that
    // come back. A request for a session that has ended is anonymous: it isn't the guest's either.
    // `choices` only go with this request, in YouTube's cookie for them.
    pub async fn send(
        &self,
        client: &Client,
        mut request: Request,
        id: Option<SessionId>,
        choices: &Choices<'_>,
    ) -> Result<Response> {
        let is_signed = self.sign(&mut request, id, choices)?;
        let response = client.execute(request).await.map_err(Error::without_url)?;
        if is_signed {
            self.adopt(id, response.url(), response.headers(), choices);
        }
        Ok(response)
    }

    // Adds nothing for other hosts, so a tracking link can't leak the cookies.
    fn sign(&self, request: &mut Request, id: Option<SessionId>, choices: &Choices) -> Result<bool> {
        if !is_youtube(request.url()) {
            return Ok(false);
        }
        let Some(id) = id else {
            if let Some(cookies) = self.guest.cookie_header(choices) {
                request.headers_mut().insert(COOKIE, secret(&cookies)?);
            }
            return Ok(true);
        };
        let state = self.state.read();
        let Some(session) = state.session(id) else { return Ok(false) };
        let authorization = session.authorization(&request.url().origin().ascii_serialization())?;
        let headers = request.headers_mut();
        headers.insert(COOKIE, secret(&session.cookie_header(choices))?);
        headers.insert(AUTHORIZATION, secret(&authorization)?);
        Ok(true)
    }

    // `url` is where the headers came from: any host can claim to set a cookie for youtube.com.
    fn adopt(&self, id: Option<SessionId>, url: &Url, headers: &HeaderMap, choices: &Choices) {
        let mut lines = headers.get_all(SET_COOKIE).iter().filter_map(|value| value.to_str().ok()).peekable();
        if lines.peek().is_none() || !is_youtube(url) {
            return;
        }
        let Some(id) = id else {
            self.guest.adopt(lines, choices);
            return;
        };
        let mut state = self.state.write();
        if let Some(candidate) = state.candidate.as_mut().filter(|session| session.id == id) {
            candidate.adopt(lines, choices);
            return;
        }
        let is_changed = state
            .account(id)
            .filter(|account| !account.session.is_ended())
            .is_some_and(|account| account.session.adopt(lines, choices));
        drop(state);
        if is_changed {
            let account = self.clone();
            spawn_blocking(move || {
                if let Err(error) = account.save_rotated(id) {
                    log::warn!("couldn't save the renewed sign-in: {error:#}");
                }
            });
        }
    }

    // Fails with `Revoked` after signing out, if Google has ended the session and it's still in use.
    pub async fn refresh(&self, client: &Client) -> Result<()> {
        let Some(id) = self.state.read().current else { return Ok(()) };
        ensure!(self.renew(client, id).await? != Some(true), Revoked);
        Ok(())
    }

    // Returns what `end` does if Google has ended the session.
    async fn renew(&self, client: &Client, id: SessionId) -> Result<Option<bool>> {
        let request = {
            let state = self.state.read();
            let Some(session) = state.session(id) else { return Ok(None) };
            client
                .post(format!("{ACCOUNTS}/RotateCookies"))
                .header(ORIGIN, ACCOUNTS)
                .header(CONTENT_TYPE, "application/json")
                .header(COOKIE, secret(&session.cookie_header(&[]))?)
                .timeout(Duration::from_secs(15))
                .body(ROTATE_BODY)
        };
        let response = request.send().await.context("refreshing the sign-in")?;
        if response.status() == StatusCode::UNAUTHORIZED {
            let account = self.clone();
            return Ok(spawn_blocking(move || account.end(id)).await?);
        }
        let response = response.error_for_status().context("refreshing the sign-in")?;
        self.adopt(Some(id), response.url(), response.headers(), &[]);
        Ok(None)
    }
}

pub fn is_youtube(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|host| host == "youtube.com" || host.ends_with(".youtube.com"))
}

fn secret(value: &str) -> Result<HeaderValue> {
    let mut value = HeaderValue::from_str(value).context("the saved sign-in is damaged")?;
    value.set_sensitive(true);
    Ok(value)
}
