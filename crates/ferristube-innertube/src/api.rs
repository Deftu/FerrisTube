// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use anyhow::{Context, Error, Result, bail};
use ferristube_account::{Account, Identity, ProfileKey, SessionId, is_youtube};
use ferristube_challenge::{Challenge, Player as Script, Solver};
use reqwest::header::{ACCEPT_LANGUAGE, HeaderName, HeaderValue, LOCATION, ORIGIN, USER_AGENT};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, Request, RequestBuilder, Response, Url};
use serde_json::{Value, json};
use tokio::join;
use tokio::sync::{Mutex, watch};

use crate::additions::{Added, Additions};
use crate::ads::{Ad, AdEvent};
use crate::config::Config;
use crate::consent::Consents;
use crate::edit::EditFailure;
use crate::format::{AudioFormat, Source, Stream, VideoFormat};
use crate::json::text;
use crate::locale::Locale;
use crate::player::{Player, Refused};
use crate::reports::Report;
use crate::shorts::ShortLink;
use crate::watch::LikeStatus;
use crate::words::Words;

const YOUTUBE: &str = "https://www.youtube.com";
const TIMEOUT: Duration = Duration::from_secs(20);
// The ad industry's code (VAST) for an error without one of its own.
const UNKNOWN_AD_ERROR: &str = "900";
// How often a report may leave youtube.com.
const MAX_EXITS: usize = 5;
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                       Chrome/140.0.0.0 Safari/537.36";

// Google documents this header for networks that turn Restricted Mode on for everyone.
const RESTRICT: HeaderName = HeaderName::from_static("youtube-restrict");
const STRICT: HeaderValue = HeaderValue::from_static("Strict");

// The website's own player only gets segmented streams that need a token from Google's
// anti-abuse script. The TV app gets plain ones, with the same ads.
const TV_VERSION: &str = "5.20260707";
const TV_CLIENT: &str = "7";
const WEB_CLIENT: &str = "1";

struct Tv {
    user_agent: &'static str,
    device: &'static [(&'static str, &'static str)],
}

// The second is asked when the first has nothing to play.
const SIGNED_IN_TVS: &[Tv] = &[GENERIC_TV, SAMSUNG_TV];
// YouTube asks a guest on the generic one to prove they're not a bot.
const GUEST_TVS: &[Tv] = &[SAMSUNG_TV];

const GENERIC_TV: Tv = Tv { user_agent: "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/Version", device: &[] };
const SAMSUNG_TV: Tv = Tv {
    user_agent: "Mozilla/5.0 (SMART-TV; Linux; Tizen 2.4.0) AppleWebKit/538.1 (KHTML, like Gecko) \
                 Version/2.4.0 TV Safari/538.1",
    device: &[("deviceMake", "Samsung"), ("deviceModel", "UKS9800"), ("osName", "Tizen"), ("osVersion", "2.4.0")],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubscribeAction {
    Subscribe,
    Unsubscribe,
}

pub struct YouTube {
    client: Client,
    account: Account,
    solver: Solver,
    config: Mutex<Option<Known>>,
    // The same for requests that the account isn't told about.
    guest_config: Mutex<Option<Known>>,
    locale: RwLock<Arc<Locale>>,
    // Whether the log should still say which language comes for the chosen one.
    wants_answer: AtomicBool,
    pub(crate) words: watch::Sender<Words>,
    pub(crate) consents: Consents,
    pub(crate) additions: Additions,
}

struct Known {
    page: Arc<Config>,
    locale: Arc<Locale>,
    // The page's settings with the person's choices in them.
    used: Arc<Config>,
}

impl YouTube {
    // What the client for `new` has to be built from. A redirect keeps the request's own headers, which
    // say who is signed in, so it stops where it would leave youtube.com.
    pub fn client_builder() -> ClientBuilder {
        let follow = Policy::custom(|attempt| {
            let is_exit = attempt.previous().last().is_some_and(is_youtube) && !is_youtube(attempt.url());
            if is_exit { attempt.stop() } else { Policy::default().redirect(attempt) }
        });
        Client::builder().redirect(follow).referer(false)
    }

    pub fn new(client: Client, account: Account, cache: &Path) -> Self {
        Self {
            client,
            account,
            solver: Solver::new(cache),
            config: Mutex::default(),
            guest_config: Mutex::default(),
            locale: RwLock::default(),
            wants_answer: AtomicBool::default(),
            words: watch::Sender::default(),
            consents: Consents::default(),
            additions: Additions::default(),
        }
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    // Preparing a new player script takes seconds, so do it before a video needs it. Every page waits for the
    // configuration, which can load while there is no window yet.
    pub async fn prepare(&self) -> Result<()> {
        let (player, config) = join!(self.solver.player(&self.client), self.config());
        player?;
        config?;
        Ok(())
    }

    pub(crate) async fn config(&self) -> Result<Arc<Config>> {
        self.config_in(&self.config, self.account.identity()).await
    }

    pub(crate) async fn guest_config(&self) -> Result<Arc<Config>> {
        let slot = if self.account.is_signed_in() { &self.guest_config } else { &self.config };
        self.config_in(slot, None).await
    }

    async fn config_in(&self, slot: &Mutex<Option<Known>>, identity: Option<Identity>) -> Result<Arc<Config>> {
        let mut known = slot.lock().await;
        let page = match known.as_ref().filter(|known| known.page.identity == identity) {
            Some(known) if Arc::ptr_eq(&known.locale, &self.locale()) => return Ok(known.used.clone()),
            Some(known) => known.page.clone(),
            None => Arc::new(self.read_config(identity).await?),
        };
        Ok(known.insert(Known::new(page, self.locale())).used.clone())
    }

    pub(crate) async fn remember(&self, config: Arc<Config>) {
        *self.config.lock().await = Some(Known::new(config, self.locale()));
    }

    // For every request from now on.
    pub fn set_locale(&self, locale: Locale) {
        self.wants_answer.store(locale.language.is_some(), Ordering::Relaxed);
        *self.locale.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(locale);
    }

    pub(crate) fn locale(&self) -> Arc<Locale> {
        self.locale.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) async fn read_config(&self, identity: Option<Identity>) -> Result<Config> {
        let session = identity.as_ref().map(|identity| identity.session);
        let page = self.client.get(format!("{YOUTUBE}/")).header(ACCEPT_LANGUAGE, "en").build()?;
        let page = self.execute(page, BROWSER, session).await.context("opening YouTube")?.text().await?;
        Config::read(&page, identity)
    }

    // Signed out if the session has ended since `config` was read.
    pub(crate) async fn send(&self, request: RequestBuilder, user_agent: &str, config: &Config) -> Result<Response> {
        let mut request = request.build()?;
        let session = config.identity.as_ref().map(|identity| identity.session);
        if is_youtube(request.url()) {
            let headers = request.headers_mut();
            headers.insert("X-Goog-Visitor-Id", HeaderValue::from_str(&config.visitor_data)?);
            if session.is_some_and(|session| self.account.has_session(session)) {
                headers.insert("X-Goog-AuthUser", HeaderValue::from_str(&config.profile.index)?);
                if let Some(page) = &config.profile.page {
                    headers.insert("X-Goog-PageId", HeaderValue::from_str(page)?);
                }
            }
        }
        self.execute(request, user_agent, session).await
    }

    async fn execute(&self, mut request: Request, user_agent: &str, session: Option<SessionId>) -> Result<Response> {
        request.headers_mut().insert(USER_AGENT, HeaderValue::from_str(user_agent)?);
        let locale = self.locale();
        if is_youtube(request.url()) && locale.is_restricted {
            request.headers_mut().insert(RESTRICT, STRICT);
        }
        *request.timeout_mut() = Some(TIMEOUT);
        // The cookie would say something else than the request, which has the same choices.
        let chosen = [("hl", locale.language.as_deref()), ("gl", locale.region.as_deref())];
        let chosen = chosen.into_iter().filter(|_| request.url().path().starts_with("/youtubei/"));
        let chosen: Vec<_> = chosen.filter_map(|(key, value)| Some((key, value?))).collect();
        let response = self.account.send(&self.client, request, session, &chosen).await?;
        response.error_for_status().map_err(|error| error.without_url().into())
    }

    fn post(&self, endpoint: &str, client: &str, version: &str, body: &Value) -> RequestBuilder {
        self.client
            .post(format!("{YOUTUBE}/youtubei/v1/{endpoint}?prettyPrint=false"))
            .header(ORIGIN, YOUTUBE)
            .header("X-Origin", YOUTUBE)
            .header("X-YouTube-Client-Name", client)
            .header("X-YouTube-Client-Version", version)
            .json(body)
    }

    pub(crate) async fn web(&self, endpoint: &str, body: Value) -> Result<Value> {
        let config = self.config().await?;
        let locale = self.locale();
        let response = self.web_as(&config, endpoint, body).await?;
        // A late answer can still be in the language before.
        if Arc::ptr_eq(&locale, &self.locale()) {
            self.words.send_if_modified(|words| words.learn(&config.language, &response));
            self.compare_language(&config.language, &response);
        }
        Ok(response)
    }

    fn compare_language(&self, asked: &str, response: &Value) {
        let Some(answer) = answered_in(response) else { return };
        if self.wants_answer.swap(false, Ordering::Relaxed) {
            log::info!("YouTube was asked for the language {asked} and answered in {answer}");
        }
    }

    pub(crate) async fn web_as(&self, config: &Config, endpoint: &str, mut body: Value) -> Result<Value> {
        let client = json!({
            "clientName": "WEB",
            "clientVersion": config.client_version,
            "hl": config.language,
            "gl": config.region,
            "visitorData": config.visitor_data,
        });
        body["context"] = self.context(client, config);
        let request = self.post(endpoint, WEB_CLIENT, &config.client_version, &body);
        Ok(self.send(request, BROWSER, config).await?.json().await?)
    }

    fn context(&self, client: Value, config: &Config) -> Value {
        let mut context = json!({"client": client});
        if let Some(page) = config.profile.page.as_ref().filter(|_| config.identity.is_some()) {
            context["user"]["onBehalfOfUser"] = json!(page);
        }
        if self.locale().is_restricted {
            context["user"]["enableSafetyMode"] = json!(true);
        }
        context
    }

    pub async fn player(&self, video_id: &str) -> Result<Player> {
        self.player_with(video_id, None).await
    }

    // Without what extensions add, for whatever isn't watched right away.
    pub async fn plain_player(&self, video_id: &str) -> Result<Player> {
        self.plain_player_with(video_id, None).await
    }

    pub async fn short_player(&self, link: &ShortLink) -> Result<Player> {
        let answer = self.player_with(&link.video_id, link.player_params.as_deref()).await;
        let is_refused = |error: &Error| {
            error.downcast_ref::<Refused>().is_some_and(|it| !it.needs_sign_in() && it.warning.is_none())
        };
        match answer {
            // The website's parameters may not suit the TV app, which the streams come from.
            Err(error) if link.player_params.is_some() && is_refused(&error) => self.player(&link.video_id).await,
            answer => answer,
        }
    }

    // For a video that plays in a list. A refusal is final: no other TV is asked.
    pub async fn preview_player(&self, video_id: &str) -> Result<Player> {
        if let Some(player) = self.player_with_additions(video_id, None).await? {
            return Ok(player.finished()?);
        }
        let (config, script) = tokio::try_join!(self.config(), self.solver.player(&self.client))?;
        let tv = tvs(&config).first().context("no TV to ask for the video")?;
        let response = self.ask_tv(tv, video_id, None, None, &config, &script).await?;
        Ok(Player::read(&response, tv.user_agent, config, script)?.finished()?)
    }

    async fn player_with(&self, video_id: &str, params: Option<&str>) -> Result<Player> {
        match self.player_with_additions(video_id, params).await? {
            Some(player) => Ok(player),
            None => self.plain_player_with(video_id, params).await,
        }
    }

    // Nothing if there are none, or if YouTube might only refuse the video because of them.
    async fn player_with_additions(&self, video_id: &str, params: Option<&str>) -> Result<Option<Player>> {
        self.additions.known().await;
        let (config, script) = tokio::try_join!(self.config(), self.solver.player(&self.client))?;
        let who = config.identity.as_ref();
        let Some((added, tv)) = self.additions.of(video_id, who).zip(tvs(&config).first()) else { return Ok(None) };
        match self.ask_for(tv, video_id, params, Some(&added), &config, &script).await {
            Ok(Ok(player)) => Ok(Some(Player { has_additions: true, ..player })),
            Ok(Err(reason)) if reason.is_offline() => Err(reason.into()),
            Ok(Err(_)) => {
                log::info!("YouTube refused a video with what extensions add, so it's asked again without");
                self.additions.leave_out(video_id, who);
                Ok(None)
            }
            Err(error) if self.additions.on_error(&added, &error, who) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn plain_player_with(&self, video_id: &str, params: Option<&str>) -> Result<Player> {
        let (config, script) = tokio::try_join!(self.config(), self.solver.player(&self.client))?;
        let mut refused: Option<Refused> = None;
        for tv in tvs(&config) {
            match self.ask_for(tv, video_id, params, None, &config, &script).await? {
                Ok(player) => return Ok(player),
                Err(reason) => refused = refused.or(Some(reason)),
            }
        }
        match refused {
            Some(refused) => Err(refused.into()),
            None => bail!("This video is unavailable"),
        }
    }

    // After the inner error, asking in another way may help. The outer one is final.
    async fn ask_for(
        &self,
        tv: &Tv,
        video_id: &str,
        params: Option<&str>,
        added: Option<&Added>,
        config: &Arc<Config>,
        script: &Script,
    ) -> Result<Result<Player, Refused>> {
        let response = self.ask_tv(tv, video_id, params, added, config, script).await?;
        match Player::read(&response, tv.user_agent, config.clone(), script.clone()) {
            // Asking again right away makes a bot check worse, and its text depends on the language.
            Err(reason) if reason.needs_sign_in() => Err(reason.into()),
            // It would show the warning again.
            Err(mut reason) if reason.warning.is_some() => {
                reason.warning.take_if(|_| self.has_agreed_to_warning(video_id));
                Err(reason.into())
            }
            answer => Ok(answer),
        }
    }

    async fn ask_tv(
        &self,
        tv: &Tv,
        video_id: &str,
        params: Option<&str>,
        added: Option<&Added>,
        config: &Config,
        script: &Script,
    ) -> Result<Value> {
        let mut body = json!({
            "videoId": video_id,
            "playbackContext": {"contentPlaybackContext": {
                "html5Preference": "HTML5_PREF_WANTS",
                "signatureTimestamp": script.signature_timestamp,
            }},
        });
        if self.has_agreed_to_warning(video_id) {
            body["contentCheckOk"] = json!(true);
            body["racyCheckOk"] = json!(true);
        }
        if let Some(params) = params {
            body["params"] = json!(params);
        }
        if let Some((added, body)) = added.zip(body.as_object_mut()) {
            added.add_to(body);
        }
        self.tv(tv.user_agent, "player", body, config).await.context("asking YouTube for the video")
    }

    // `user_agent` says which of the TVs asks.
    pub(crate) async fn tv(&self, user_agent: &str, endpoint: &str, mut body: Value, config: &Config) -> Result<Value> {
        let mut client = json!({
            "clientName": "TVHTML5",
            "clientVersion": TV_VERSION,
            "userAgent": user_agent,
            "hl": config.language,
            "gl": config.region,
            "visitorData": config.visitor_data,
        });
        let device = SIGNED_IN_TVS.iter().find(|tv| tv.user_agent == user_agent).map_or(&[][..], |tv| tv.device);
        for (name, value) in device {
            client[*name] = json!(value);
        }
        body["context"] = self.context(client, config);
        let request = self.post(endpoint, TV_CLIENT, TV_VERSION, &body);
        Ok(self.send(request, user_agent, config).await?.json().await?)
    }

    pub async fn streams(&self, player: &Player, video: &VideoFormat, audio: &AudioFormat) -> Result<(Stream, Stream)> {
        tokio::try_join!(self.stream(player, &video.source), self.stream(player, &audio.source))
    }

    pub async fn video_stream(&self, player: &Player, format: &VideoFormat) -> Result<Stream> {
        self.stream(player, &format.source).await
    }

    pub async fn audio_stream(&self, player: &Player, format: &AudioFormat) -> Result<Stream> {
        self.stream(player, &format.source).await
    }

    async fn stream(&self, player: &Player, source: &Source) -> Result<Stream> {
        let mut url = Url::parse(&source.url).context("YouTube sent a damaged stream address")?;
        let n = url.query_pairs().find(|(name, _)| name == "n").map(|(_, value)| value.into_owned());
        let challenges: Vec<_> = n
            .iter()
            .cloned()
            .map(Challenge::N)
            .chain(source.signature.iter().map(|signature| Challenge::Signature(signature.challenge.clone())))
            .collect();
        if !challenges.is_empty() {
            let mut answers = self.solver.solve(&self.client, &player.script, challenges).await?.into_iter();
            if n.is_some() {
                let answer = answers.next().context("the solver gave no answer")?;
                let pairs: Vec<_> = url.query_pairs().into_owned().collect();
                let pairs = pairs.iter().map(|(name, value)| (name, if name == "n" { &answer } else { value }));
                url.set_query(Some(&url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()));
            }
            if let Some(signature) = &source.signature {
                let answer = answers.next().context("the solver gave no answer")?;
                url.query_pairs_mut().append_pair(&signature.parameter, &answer);
            }
        }
        Ok(Stream { url: url.into(), user_agent: player.user_agent, available_at: player.available_at })
    }

    pub async fn rate(&self, who: &Identity, video_id: &str, status: LikeStatus) -> Result<(), EditFailure> {
        let endpoint = match status {
            LikeStatus::Liked => "like/like",
            LikeStatus::Disliked => "like/dislike",
            LikeStatus::None => "like/removelike",
        };
        self.edit(who, endpoint, json!({"target": {"videoId": video_id}})).await?;
        Ok(())
    }

    pub async fn report(&self, report: Report) -> Result<()> {
        self.ping(report.url, report.user_agent, &report.config).await
    }

    pub async fn report_ad(&self, ad: &Ad, event: AdEvent) {
        for url in ad.urls(event) {
            let Ok(url) = Url::parse(&url.replace("[ERRORCODE]", UNKNOWN_AD_ERROR)) else { continue };
            if let Err(error) = self.ping(url, ad.user_agent, &ad.config).await {
                log::debug!("{event:?} ad report: {error:#}");
            }
        }
    }

    async fn ping(&self, url: Url, user_agent: &str, config: &Config) -> Result<()> {
        // It isn't anyone else's report either.
        let is_signed_out =
            config.identity.as_ref().is_some_and(|identity| !self.account.has_session(identity.session));
        if is_signed_out && is_youtube(&url) {
            return Ok(());
        }
        let mut next = Some(url);
        for _ in 0..MAX_EXITS {
            let Some(url) = next else { break };
            let request = self.client.get(url);
            let response = self.send(request, user_agent, config).await.context("reporting playback")?;
            next = exit(&response);
        }
        Ok(())
    }

    pub async fn keep_signed_in(&self) -> Result<()> {
        self.account.refresh(&self.client).await
    }

    pub async fn switch_account(&self, session: SessionId, profile: Option<ProfileKey>) -> Result<()> {
        self.account.choose(&self.client, session, profile).await
    }
}

impl Known {
    fn new(page: Arc<Config>, locale: Arc<Locale>) -> Self {
        let used = match (&locale.language, &locale.region) {
            (None, None) => page.clone(),
            (language, region) => Arc::new(Config {
                language: language.as_ref().unwrap_or(&page.language).clone(),
                region: region.as_ref().unwrap_or(&page.region).clone(),
                ..Config::clone(&page)
            }),
        };
        Self { page, locale, used }
    }
}

// Only pages say it. The code could be a copy of the one in the request, so an English text counts more.
fn answered_in(response: &Value) -> Option<&str> {
    let search = &response["topbar"]["desktopTopbarRenderer"]["searchbox"]["fusionSearchboxRenderer"];
    let code = search["config"]["webSearchboxConfig"]["requestLanguage"].as_str()?;
    let is_code = code.len() <= 12 && code.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-');
    let is_english = text(&search["placeholderText"]).is_some_and(|text| text == "Search");
    is_code.then_some(if is_english && !code.starts_with("en") { "en" } else { code })
}

fn tvs(config: &Config) -> &'static [Tv] {
    if config.identity.is_some() { SIGNED_IN_TVS } else { GUEST_TVS }
}

// Where a redirect that leaves youtube.com goes.
fn exit(response: &Response) -> Option<Url> {
    let location = response.headers().get(LOCATION).filter(|_| response.status().is_redirection())?;
    response.url().join(location.to_str().ok()?).ok()
}
