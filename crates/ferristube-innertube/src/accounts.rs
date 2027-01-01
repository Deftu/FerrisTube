use std::sync::Arc;

use anyhow::{Result, bail};
use ferristube_account::{GoogleAccount, Identity, Profile, ProfileKey, SessionId};
use serde_json::{Value, json};
use tokio::join;
use tokio::task::spawn_blocking;
use url::Url;

use crate::api::YouTube;
use crate::config::Config;
use crate::json::{array, find, find_all, image, text};

const PHOTO_WIDTH: u64 = 88;

impl YouTube {
    // Asks YouTube who is signed in and which other channels there are, for `Account::summaries`.
    pub async fn load_accounts(&self) -> Result<()> {
        let config = self.config().await?;
        let Some(session) = config.identity.as_ref().map(|identity| identity.session) else { return Ok(()) };
        let account = self.account().clone();
        let known = account.summaries().into_iter().find(|account| account.session == session);
        let google = self.google_accounts(&config, known.map(|account| account.google).unwrap_or_default()).await?;
        spawn_blocking(move || account.describe(session, google, config.profile.clone())).await?
    }

    // Returns whether YouTube accepted the cookies. Whoever was signed in before stays otherwise.
    pub async fn sign_in(&self, cookies: &str) -> Result<bool> {
        let session = self.account().start_sign_in(cookies);
        let signed_in = self.confirm(session).await;
        if !matches!(signed_in, Ok(true)) {
            self.account().cancel_sign_in(session);
        }
        signed_in
    }

    async fn confirm(&self, session: SessionId) -> Result<bool> {
        let config = self.read_config(Some(Identity { session, profile: None })).await?;
        if !config.is_signed_in {
            return Ok(false);
        }
        let google = self.google_accounts(&config, Vec::new()).await.unwrap_or_else(|error| {
            log::warn!("the accounts behind a sign-in didn't load: {error:#}");
            Vec::new()
        });
        let (account, profile) = (self.account().clone(), config.profile.clone());
        spawn_blocking(move || account.finish_sign_in(session, google, profile)).await??;
        self.remember(Arc::new(config)).await;
        Ok(true)
    }

    // Without a readable list, what was `known` before stays.
    async fn google_accounts(&self, config: &Config, known: Vec<GoogleAccount>) -> Result<Vec<GoogleAccount>> {
        // As the Google account itself, so that a channel that no longer works can't hide the others.
        let mut own = config.clone();
        own.profile.page = None;
        let (list, menu) = join!(
            self.web_as(&own, "account/accounts_list", json!({})),
            self.web_as(config, "account/account_menu", json!({})),
        );
        let mut google = list.as_ref().map_or_else(|_| Vec::new(), |list| read_list(list, &config.profile));
        if google.is_empty() {
            google = known;
        }
        if let Ok(menu) = &menu {
            add_active(&mut google, menu, &config.profile);
        }
        match (list, menu) {
            _ if !google.is_empty() => Ok(google),
            (Err(error), _) | (_, Err(error)) => Err(error.context("loading the accounts")),
            _ => bail!("YouTube's list of accounts is empty"),
        }
    }
}

struct Item {
    section: usize,
    email: Option<String>,
    id: Option<String>,
    index: Option<String>,
    is_selected: bool,
    profile: Profile,
}

struct Group {
    section: usize,
    index: Option<String>,
    is_selected: bool,
    google: GoogleAccount,
}

fn read_list(response: &Value, active: &ProfileKey) -> Vec<GoogleAccount> {
    let mut groups: Vec<Group> = Vec::new();
    for item in items(response) {
        let known = groups.iter_mut().find(|group| match (&group.google.id, &item.id) {
            (Some(group), Some(item)) => group == item,
            _ => group.section == item.section,
        });
        match known {
            Some(group) => {
                group.index = group.index.take().or(item.index);
                group.is_selected |= item.is_selected;
                group.google.email = group.google.email.take().or(item.email);
                if group.google.profiles.iter().all(|profile| profile.key.page != item.profile.key.page) {
                    group.google.profiles.push(item.profile);
                }
            }
            None => groups.push(Group {
                section: item.section,
                index: item.index,
                is_selected: item.is_selected,
                google: GoogleAccount { email: item.email, id: item.id, profiles: vec![item.profile] },
            }),
        }
    }
    let is_only = groups.len() == 1;
    // Without its index, another Google account in the same session can't be told apart in a request.
    groups
        .into_iter()
        .filter_map(|mut group| {
            let own = || (is_only || group.is_selected).then(|| active.index.clone());
            let index = group.index.clone().or_else(own)?;
            for profile in &mut group.google.profiles {
                profile.key.index.clone_from(&index);
            }
            Some(group.google)
        })
        .collect()
}

fn items(response: &Value) -> Vec<Item> {
    let mut lists = Vec::new();
    find_all(response, "accountSectionListRenderer", &mut lists);
    let mut items = Vec::new();
    let mut section = 0;
    for list in lists {
        let list_email = email(&list["header"]);
        for part in array(&list["contents"]) {
            let part = &part["accountItemSectionRenderer"];
            let email = email(&part["header"]).or_else(|| list_email.clone());
            let mut found = Vec::new();
            find_all(&part["contents"], "accountItem", &mut found);
            items.extend(found.into_iter().filter_map(|item| Item::read(item, section, email.clone())));
            section += 1;
        }
    }
    items
}

impl Item {
    fn read(item: &Value, section: usize, section_email: Option<String>) -> Option<Self> {
        let is_selected = item["isSelected"] == true;
        let tokens = array(&item["serviceEndpoint"]["selectActiveIdentityEndpoint"]["supportedTokens"]);
        if item["isDisabled"] == true || (tokens.is_empty() && !is_selected) {
            return None;
        }
        // "page||account" for a channel of its own, "account||" for the Google account's.
        let ids = tokens.iter().find_map(|token| token["datasyncIdToken"]["datasyncIdToken"].as_str());
        let (page, id) = match ids.and_then(|ids| ids.split_once("||")) {
            Some((account, "")) => (None, Some(account)),
            Some((page, account)) => (Some(page), Some(account)),
            None => (None, None),
        };
        let page = tokens.iter().find_map(|token| token["pageIdToken"]["pageId"].as_str()).or(page);
        let index = tokens.iter().find_map(|token| sign_in_index(token["accountSigninToken"]["signinUrl"].as_str()?));
        let line = text(&item["accountByline"]).filter(|line| !line.is_empty());
        let handle = text(&item["channelHandle"]).filter(|handle| !handle.is_empty());
        // Some answers have the handle or the address there instead of the subscribers.
        let is_handle = line.as_ref().is_some_and(|line| line.starts_with('@'));
        let is_email = !is_handle && line.as_ref().is_some_and(|line| line.contains('@'));
        let (detail, line) = if is_handle || is_email { (None, line) } else { (line, None) };
        Some(Self {
            section,
            email: section_email.or_else(|| line.clone().filter(|_| is_email)),
            id: id.filter(|id| !id.is_empty()).map(str::to_owned),
            index,
            is_selected,
            profile: Profile {
                key: ProfileKey { index: String::new(), page: page.map(str::to_owned) },
                name: text(&item["accountName"])?,
                handle: handle.or_else(|| line.filter(|_| is_handle)),
                detail,
                photo: image(&item["accountPhoto"], PHOTO_WIDTH),
                channel_id: channel_id(item),
            },
        })
    }
}

fn sign_in_index(url: &str) -> Option<String> {
    let url = Url::parse("https://www.youtube.com/").ok()?.join(url).ok()?;
    let index = url.query_pairs().find(|(name, _)| name == "authuser")?.1;
    index.parse::<u32>().ok().map(|index| index.to_string())
}

fn email(header: &Value) -> Option<String> {
    let google = &header["googleAccountHeaderRenderer"]["email"];
    let title = &header["accountItemSectionHeaderRenderer"]["title"];
    text(google).or_else(|| text(title)).filter(|text| text.contains('@') && !text.starts_with('@'))
}

fn channel_id(value: &Value) -> Option<String> {
    let mut endpoints = Vec::new();
    find_all(value, "browseEndpoint", &mut endpoints);
    let mut ids = endpoints.into_iter().filter_map(|endpoint| endpoint["browseId"].as_str());
    ids.find(|id| id.starts_with("UC")).map(str::to_owned)
}

// The menu knows more about the channel in use, and is all there is if the list can't be read.
fn add_active(google: &mut Vec<GoogleAccount>, menu: &Value, active: &ProfileKey) {
    let Some(header) = find(menu, "activeAccountHeaderRenderer") else { return };
    let mut links = Vec::new();
    find_all(menu, "compactLinkRenderer", &mut links);
    let channel_id = channel_id(header).or_else(|| links.into_iter().find_map(channel_id));
    let handle = text(&header["channelHandle"]).filter(|handle| !handle.is_empty());
    let photo = image(&header["accountPhoto"], PHOTO_WIDTH);
    let known = google.iter_mut().flat_map(|google| &mut google.profiles).find(|profile| profile.key == *active);
    if let Some(profile) = known {
        profile.channel_id = channel_id.or(profile.channel_id.take());
        profile.handle = handle.or(profile.handle.take());
        profile.photo = photo.or(profile.photo.take());
    } else if google.is_empty()
        && let Some(name) = text(&header["accountName"])
    {
        let profile = Profile { key: active.clone(), name, handle, detail: None, photo, channel_id };
        google.push(GoogleAccount { email: text(&header["email"]), id: None, profiles: vec![profile] });
    }
}
