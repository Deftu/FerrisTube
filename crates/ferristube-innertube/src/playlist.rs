use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::cards::{Card, FoundVideo, collect};
use crate::feed::Chip;
use crate::json::{array, find, find_all, image, number, text};
use crate::menu::menu_items;
use crate::playlist_rights::{PlaylistRights, RowEdits};
use crate::watch::Step;

#[derive(Clone, Debug, Default)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    // Reads like "by Name".
    pub owner: Option<String>,
    pub owner_id: Option<String>,
    pub owner_avatar: Option<String>,
    // Reads like "Playlist • 49 videos • 89,305,355 views".
    pub details: Option<String>,
    pub description: Option<String>,
    pub thumbnail: Option<String>,
    // The one that YouTube took from the thumbnail, as 0xRRGGBB.
    pub color: Option<u32>,
    // Starts it with shuffle on.
    pub shuffle: Option<Step>,
    pub rights: PlaylistRights,
    pub videos: Vec<PlaylistVideo>,
    pub next: Option<String>,
    // All, only videos or only Shorts. The token is for `YouTube::more_playlist`.
    pub filters: Vec<Chip>,
    pub hidden: Option<HiddenVideos>,
}

// "Unavailable videos are hidden"
#[derive(Clone, Debug)]
pub struct HiddenVideos {
    pub text: String,
    // For `YouTube::playlist`, which then has them too.
    pub params: String,
}

#[derive(Clone, Debug)]
pub struct PlaylistVideo {
    pub video: FoundVideo,
    pub edits: RowEdits,
}

// The list beside a video that plays as part of a playlist. Long playlists only have the videos around it.
#[derive(Clone, Debug, Default)]
pub struct PlaylistPanel {
    pub id: String,
    pub title: String,
    pub owner: Option<String>,
    pub owner_id: Option<String>,
    // Mixes have no end, so they have no total.
    pub total: Option<u32>,
    // The place of the first video of `videos` in the whole playlist, from 0.
    pub first: u32,
    pub videos: Vec<FoundVideo>,
    pub can_loop: bool,
    pub can_shuffle: bool,
    // Whether it is in the person's library. Nothing if it can't be put there, as with one of their own.
    pub is_saved: Option<bool>,
}

// It's made up while it plays, unlike the ones that YouTube Music's editors make, and has no page of its own.
pub fn is_mix(id: &str) -> bool {
    id.starts_with("RD") && !id.starts_with("RDCLAK5uy_")
}

impl YouTube {
    // `params` comes from `OrderChange::View`.
    pub async fn playlist(&self, id: &str, params: Option<&str>) -> Result<Playlist> {
        let mut body = json!({"browseId": format!("VL{id}")});
        if let Some(params) = params {
            body["params"] = json!(params);
        }
        let response = self.web("browse", body).await.context("loading a playlist")?;
        let rows = first_rows(&response)?;
        let rights = PlaylistRights::read(id, &response);
        let (filters, hidden) = (read_filters(&response), HiddenVideos::read(id, &response));
        let mut playlist = Playlist { id: id.to_owned(), rights, filters, hidden, ..Playlist::read_header(&response) };
        // The header can hold only the start of it.
        let shown = playlist.description.as_ref().map_or(0, String::len);
        if playlist.rights.description.len() > shown {
            playlist.description = Some(playlist.rights.description.clone());
        }
        playlist.add(rows);
        Ok(playlist)
    }

    // `token` comes from `Playlist::next`. Only fills in `videos` and `next`.
    pub async fn more_playlist(&self, id: &str, token: &str) -> Result<Playlist> {
        let response =
            self.web("browse", json!({"continuation": token})).await.context("loading more of a playlist")?;
        let mut playlist = Playlist { id: id.to_owned(), ..Playlist::default() };
        added_rows(&response).into_iter().for_each(|rows| playlist.add(rows));
        Ok(playlist)
    }
}

impl Playlist {
    fn read_header(response: &Value) -> Self {
        let page = find(&response["header"], "pageHeaderViewModel").unwrap_or(&Value::Null);
        let old = &response["header"]["playlistHeaderRenderer"];
        let sidebar = &response["sidebar"];
        let side = find(sidebar, "playlistSidebarPrimaryInfoRenderer").unwrap_or(&Value::Null);
        let side_owner = find(sidebar, "videoOwnerRenderer").unwrap_or(&Value::Null);
        let owner = find(&page["metadata"], "avatarStackViewModel").unwrap_or(&Value::Null);

        let mut starts = Vec::new();
        find_all(&page["actions"], "watchEndpoint", &mut starts);
        let shuffle = starts.into_iter().find_map(|start| {
            Some(Step {
                is_looped: false,
                is_shuffled: true,
                video_id: text(&start["videoId"])?,
                playlist: Some(text(&start["playlistId"])?),
                params: Some(text(&start["params"])?),
            })
        });

        let mut parts = Vec::new();
        for row in array(&page["metadata"]["contentMetadataViewModel"]["metadataRows"]) {
            parts.extend(array(&row["metadataParts"]).iter().filter_map(|part| text(&part["text"])));
        }
        if parts.is_empty() {
            let stats = [&old["numVideosText"], &old["viewCountText"]].into_iter().chain(array(&side["stats"]));
            let limit = if old.is_null() { usize::MAX } else { 2 };
            parts.extend(stats.filter_map(text).take(limit));
        }
        Self {
            title: find(&page["title"], "text")
                .and_then(text)
                .or_else(|| text(&old["title"]))
                .or_else(|| text(&side["title"]))
                .unwrap_or_default(),
            owner: text(&owner["text"])
                .or_else(|| text(&old["ownerText"]))
                .or_else(|| text(&side_owner["title"]))
                .filter(|name| !name.is_empty()),
            owner_id: [&owner["text"], &old["ownerText"], side_owner]
                .into_iter()
                .find_map(|owner| find(owner, "browseId"))
                .and_then(text)
                .filter(|id| id.starts_with("UC")),
            owner_avatar: find(&owner["avatars"], "image")
                .and_then(|avatar| image(avatar, 48))
                .or_else(|| image(&side_owner["thumbnail"], 48)),
            details: (!parts.is_empty()).then(|| parts.join(" • ")),
            description: text(&side["description"])
                .or_else(|| find(&page["description"], "description").and_then(text))
                .or_else(|| text(&old["descriptionText"]))
                .filter(|description| !description.trim().is_empty()),
            thumbnail: find(&page["heroImage"], "image")
                .and_then(|picture| image(picture, 720))
                .or_else(|| find(&old["playlistHeaderBanner"], "thumbnail").and_then(|picture| image(picture, 720)))
                .or_else(|| find(&side["thumbnailRenderer"], "thumbnail").and_then(|picture| image(picture, 720))),
            color: find(&response["header"], "darkThemeBackgroundColor")
                .and_then(Value::as_u64)
                .and_then(|color| u32::try_from(color & 0x00ff_ffff).ok()),
            shuffle,
            ..Self::default()
        }
    }

    fn add(&mut self, rows: &[Value]) {
        for row in rows {
            match next_page(row) {
                Some(token) => self.next = token,
                None => {
                    let edits = RowEdits::read(&self.id, row);
                    let videos = videos(row).into_iter();
                    self.videos.extend(videos.map(|video| PlaylistVideo { video, edits: edits.clone() }));
                }
            }
        }
    }
}

// YouTube answered, but not with a playlist. It doesn't tell whether there is none or whether it's someone's private one.
#[derive(Debug)]
pub struct NoPlaylist {
    reason: String,
}

impl Display for NoPlaylist {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.write_str(&self.reason)
    }
}

impl Error for NoPlaylist {}

fn read_filters(response: &Value) -> Vec<Chip> {
    let bars = ["chipBarViewModel", "feedFilterChipBarRenderer", "chipCloudRenderer"];
    let bar = bars.into_iter().find_map(|name| find(&response["contents"], name));
    let chips = bar.map(Chip::read_all).unwrap_or_default();
    // One without a token is the list as it came.
    let is_usable = chips.len() > 1 && chips.iter().all(|chip| chip.token.is_some() || chip.is_selected);
    if is_usable { chips } else { Vec::new() }
}

impl HiddenVideos {
    fn read(id: &str, response: &Value) -> Option<Self> {
        // What the website sends when its menu doesn't say it.
        const SHOW: &str = "wgYCCAA%3D";
        let note = find(&response["alerts"], "alertWithButtonRenderer").filter(|note| note["type"] == "INFO")?;
        let own = format!("VL{id}");
        let menus = [&response["header"], &response["sidebar"]].into_iter().flat_map(menu_items);
        let params = menus.into_iter().find_map(|item| {
            let page = find(item.command, "browseEndpoint").filter(|page| page["browseId"] == own.as_str())?;
            text(&page["params"])
        });
        Some(Self { text: text(&note["text"])?, params: params.unwrap_or_else(|| SHOW.to_owned()) })
    }
}

pub fn first_rows(response: &Value) -> Result<&[Value]> {
    let tabs = &response["contents"]["twoColumnBrowseResultsRenderer"]["tabs"];
    if tabs.is_null() {
        match find(&response["alerts"], "alertRenderer").and_then(|alert| text(&alert["text"])) {
            Some(reason) => return Err(NoPlaylist { reason }.into()),
            None => bail!("YouTube sent no playlist"),
        }
    }
    // What follows the first section are suggestions.
    let section = find(tabs, "sectionListRenderer").map_or(&Value::Null, |list| &list["contents"][0]);
    let list = find(section, "playlistVideoListRenderer").or_else(|| find(section, "itemSectionRenderer"));
    Ok(array(list.map_or(&Value::Null, |list| &list["contents"])))
}

pub fn added_rows(response: &Value) -> Vec<&[Value]> {
    let mut added = Vec::new();
    find_all(&response["onResponseReceivedActions"], "continuationItems", &mut added);
    added.into_iter().map(array).collect()
}

// Whether the row stands for the next page, and its token.
pub fn next_page(row: &Value) -> Option<Option<String>> {
    let end = find(row, "continuationItemViewModel").or_else(|| find(row, "continuationItemRenderer"))?;
    Some(find(end, "token").and_then(text))
}

pub fn videos(row: &Value) -> Vec<FoundVideo> {
    if row["playlistVideoRenderer"].is_object() {
        return video(&row["playlistVideoRenderer"]).into_iter().collect();
    }
    let mut cards = Vec::new();
    collect(row, &mut cards);
    let videos = cards.into_iter().filter_map(|card| match card {
        Card::Video(video) => Some(FoundVideo { is_unavailable: is_name_of_missing(&video.title), ..video }),
        _ => None,
    });
    videos.collect()
}

// What a video is called whose own name nobody may know any more.
pub fn is_name_of_missing(title: &str) -> bool {
    matches!(title, "[Private video]" | "[Deleted video]" | "[Unavailable video]")
}

// A premiere that hasn't started can't be played either, but whoever tidies up a list mustn't lose it.
fn is_upcoming(row: &Value) -> bool {
    let status = find(&row["thumbnailOverlays"], "thumbnailOverlayTimeStatusRenderer");
    !row["upcomingEventData"].is_null() || status.is_some_and(|status| status["style"] == "UPCOMING")
}

fn is_in_library(id: &str, menu: &Value) -> Option<bool> {
    let mut entries = Vec::new();
    find_all(menu, "toggleMenuServiceItemRenderer", &mut entries);
    let saves = |entry: &&Value| {
        find(&entry["defaultServiceEndpoint"], "likeEndpoint").is_some_and(|like| like["target"]["playlistId"] == id)
    };
    entries.into_iter().find(saves).map(|entry| entry["isToggled"] == true)
}

impl PlaylistPanel {
    // Only here a text alone says that a video is gone. Lists that somebody tidies up need more than that.
    fn video(row: &Value) -> Option<FoundVideo> {
        let found = video(row)?;
        let is_unavailable = found.is_unavailable || (!row["unplayableText"].is_null() && !is_upcoming(row));
        Some(FoundVideo { is_unavailable, ..found })
    }

    pub(crate) fn read(panel: &Value) -> Option<Self> {
        let rows: Vec<_> = array(&panel["contents"])
            .iter()
            .map(|item| &item["playlistPanelVideoRenderer"])
            .filter(|row| row.is_object())
            .collect();
        let first = rows.first().and_then(|row| row["navigationEndpoint"]["watchEndpoint"]["index"].as_u64());
        let buttons = &panel["playlistButtons"]["menuRenderer"]["topLevelButtons"];
        let is_endless = panel["isInfinite"].as_bool().unwrap_or(false);
        let id = text(&panel["playlistId"])?;
        Some(Self {
            is_saved: is_in_library(&id, &panel["menu"]),
            id,
            title: text(&panel["title"]).or_else(|| text(&panel["titleText"])).unwrap_or_default(),
            owner: if is_endless { text(&panel["longBylineText"]) } else { text(&panel["shortBylineText"]) },
            owner_id: find(&panel["shortBylineText"], "browseId").and_then(text),
            total: number(&panel["totalVideos"]).filter(|_| !is_endless).map(|total| total as u32),
            first: first.and_then(|first| u32::try_from(first).ok()).unwrap_or(0),
            videos: rows.into_iter().filter_map(Self::video).collect(),
            can_loop: !is_endless && find(buttons, "playlistLoopButtonRenderer").is_some(),
            can_shuffle: !is_endless && find(buttons, "toggleButtonRenderer").is_some(),
        })
    }
}

pub fn video(row: &Value) -> Option<FoundVideo> {
    let title = text(&row["title"])?;
    let cannot_play = row["isPlayable"] == false && !is_upcoming(row);
    Some(FoundVideo {
        video_id: text(&row["videoId"])?,
        is_unavailable: cannot_play || is_name_of_missing(&title),
        title,
        channel: text(&row["shortBylineText"]),
        channel_id: find(&row["shortBylineText"], "browseId").and_then(text),
        details: text(&row["videoInfo"]),
        // The views, a dot and the date. Only English words say what a single part is.
        views_length: match array(&row["videoInfo"]["runs"]) {
            [views, _, ..] => views["text"].as_str(),
            [only] => only["text"].as_str().filter(|part| part.contains(" view")),
            [] => None,
        }
        .map_or(0, str::len),
        length: text(&row["lengthText"]),
        thumbnail: image(&row["thumbnail"], 336),
        progress: find(&row["thumbnailOverlays"], "percentDurationWatched")
            .and_then(number)
            .map(|percent| (percent / 100.0).clamp(0.0, 1.0) as f32),
        ..FoundVideo::default()
    })
}
