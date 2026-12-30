use anyhow::anyhow;
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::json::{find, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Privacy {
    Public,
    Unlisted,
    #[default]
    Private,
}

// Only holds what is different.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetailsChange {
    pub title: Option<String>,
    pub description: Option<String>,
    pub privacy: Option<Privacy>,
}

// A change to a playlist, as YouTube's own menus send it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistEdit {
    playlist: String,
    actions: Value,
    params: Option<String>,
}

impl Privacy {
    const fn name(self) -> &'static str {
        match self {
            Self::Public => "PUBLIC",
            Self::Unlisted => "UNLISTED",
            Self::Private => "PRIVATE",
        }
    }

    pub(crate) fn read(name: &str) -> Option<Self> {
        [Self::Public, Self::Unlisted, Self::Private].into_iter().find(|privacy| privacy.name() == name)
    }
}

impl PlaylistEdit {
    pub(crate) fn read(command: &Value) -> Option<Self> {
        let edit = find(command, "playlistEditEndpoint")?;
        Some(Self {
            playlist: text(&edit["playlistId"])?,
            actions: edit["actions"].as_array().filter(|actions| !actions.is_empty())?.clone().into(),
            params: text(&edit["params"]),
        })
    }

    fn new(playlist: &str, action: Value) -> Self {
        Self { playlist: playlist.to_owned(), actions: json!([action]), params: None }
    }

    pub fn add(playlist: &str, video_id: &str) -> Self {
        Self::new(playlist, json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": video_id}))
    }

    pub fn remove(playlist: &str, set_id: &str) -> Self {
        Self::new(playlist, json!({"action": "ACTION_REMOVE_VIDEO", "setVideoId": set_id}))
    }

    pub fn move_before(playlist: &str, set_id: &str, next: &str) -> Self {
        let action = "ACTION_MOVE_VIDEO_BEFORE";
        Self::new(playlist, json!({"action": action, "setVideoId": set_id, "movedSetVideoIdSuccessor": next}))
    }

    pub fn move_after(playlist: &str, set_id: &str, previous: &str) -> Self {
        let action = "ACTION_MOVE_VIDEO_AFTER";
        Self::new(playlist, json!({"action": action, "setVideoId": set_id, "movedSetVideoIdPredecessor": previous}))
    }

    pub(crate) fn order(playlist: &str, order: u32) -> Self {
        Self::new(playlist, json!({"action": "ACTION_SET_PLAYLIST_VIDEO_ORDER", "playlistVideoOrder": order}))
    }

    pub(crate) fn playlist(&self) -> &str {
        &self.playlist
    }

    pub(crate) fn action(&self) -> &str {
        self.actions[0]["action"].as_str().unwrap_or_default()
    }

    // The video that it moves another one before.
    pub fn next(&self) -> Option<&str> {
        self.actions[0]["movedSetVideoIdSuccessor"].as_str()
    }

    // The video that it moves another one behind.
    pub fn previous(&self) -> Option<&str> {
        self.actions[0]["movedSetVideoIdPredecessor"].as_str()
    }
}

impl YouTube {
    // Returns its ID.
    pub async fn create_playlist(
        &self,
        who: &Identity,
        title: &str,
        privacy: Privacy,
        video_ids: &[String],
    ) -> Result<String, EditFailure> {
        let body = json!({"title": title, "privacyStatus": privacy.name(), "videoIds": video_ids});
        let response = self.edit(who, "playlist/create", body).await?;
        // Without the ID it can't be told whether there is a new playlist.
        text(&response["playlistId"])
            .ok_or_else(|| EditFailure::Unclear(anyhow!("YouTube didn't say whether it created the playlist")))
    }

    pub async fn change_details(
        &self,
        who: &Identity,
        playlist: &str,
        change: &DetailsChange,
    ) -> Result<(), EditFailure> {
        let title =
            change.title.as_ref().map(|title| json!({"action": "ACTION_SET_PLAYLIST_NAME", "playlistName": title}));
        let description = change.description.as_ref().map(
            |description| json!({"action": "ACTION_SET_PLAYLIST_DESCRIPTION", "playlistDescription": description}),
        );
        let privacy = change
            .privacy
            .map(|privacy| json!({"action": "ACTION_SET_PLAYLIST_PRIVACY", "playlistPrivacy": privacy.name()}));
        let actions: Vec<_> = [title, description, privacy].into_iter().flatten().collect();
        self.edit_playlist(who, &PlaylistEdit { playlist: playlist.to_owned(), actions: actions.into(), params: None })
            .await
    }

    pub async fn edit_playlist(&self, who: &Identity, edit: &PlaylistEdit) -> Result<(), EditFailure> {
        let mut body = json!({"playlistId": edit.playlist, "actions": edit.actions});
        if let Some(params) = &edit.params {
            body["params"] = json!(params);
        }
        let response = self.edit(who, "browse/edit_playlist", body).await?;
        read_status(&response)
    }

    // Someone else's playlist, in the library of `who`.
    pub async fn save_playlist(&self, who: &Identity, playlist: &str, is_saved: bool) -> Result<(), EditFailure> {
        let endpoint = if is_saved { "like/like" } else { "like/removelike" };
        self.edit(who, endpoint, json!({"target": {"playlistId": playlist}})).await?;
        Ok(())
    }

    pub async fn delete_playlist(&self, who: &Identity, playlist: &str) -> Result<(), EditFailure> {
        let response = self.edit(who, "playlist/delete", json!({"playlistId": playlist})).await?;
        match response["status"].as_str() {
            None | Some("STATUS_SUCCEEDED") => Ok(()),
            Some(status) => Err(EditFailure::Refused(anyhow!("YouTube didn't delete the playlist: {status}"))),
        }
    }
}

pub fn read_status(response: &Value) -> Result<(), EditFailure> {
    match response["status"].as_str() {
        Some("STATUS_SUCCEEDED") => Ok(()),
        Some(status) => Err(EditFailure::Refused(anyhow!("YouTube didn't change the playlist: {status}"))),
        None => Err(EditFailure::Unclear(anyhow!("YouTube didn't say whether it changed the playlist"))),
    }
}
