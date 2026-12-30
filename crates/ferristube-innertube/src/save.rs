use anyhow::{Context, Result};
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::json::{find_all, text};
use crate::playlist_edit::read_status;

// One of the person's own playlists, for saving a video to it.
#[derive(Clone, Debug)]
pub struct SaveOption {
    pub playlist: String,
    pub title: String,
    pub is_saved: bool,
}

impl YouTube {
    pub async fn save_options(&self, video_id: &str) -> Result<Vec<SaveOption>> {
        let body = json!({"videoIds": [video_id], "excludeWatchLater": false});
        let response = self.web("playlist/get_add_to_playlist", body).await.context("loading your playlists")?;
        let mut options = Vec::new();
        find_all(&response["contents"], "playlistAddToOptionRenderer", &mut options);
        Ok(options.into_iter().filter_map(SaveOption::read).collect())
    }

    pub async fn set_saved(
        &self,
        who: &Identity,
        playlist: &str,
        video_id: &str,
        is_saved: bool,
    ) -> Result<(), EditFailure> {
        let action = if is_saved {
            json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": video_id})
        } else {
            json!({"action": "ACTION_REMOVE_VIDEO_BY_VIDEO_ID", "removedVideoId": video_id})
        };
        let body = json!({"playlistId": playlist, "actions": [action]});
        let response = self.edit(who, "browse/edit_playlist", body).await?;
        read_status(&response)
    }
}

impl SaveOption {
    fn read(option: &Value) -> Option<Self> {
        Some(Self {
            playlist: text(&option["playlistId"])?,
            title: text(&option["title"])?,
            is_saved: option["containsSelectedVideos"] == "ALL",
        })
    }
}
