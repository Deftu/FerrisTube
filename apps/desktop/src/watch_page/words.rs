use gpui::{App, SharedString};

use super::WatchPage;
use crate::media_controls::{Cover, Words};
use crate::streamer::{TITLE_HIDDEN, channel_label, is_title_covered, shown_title};

impl WatchPage {
    // What others may read of the video that plays, like on the page. `title` is what there is until the page has
    // loaded. Nobody knows by then whether the video is private.
    pub fn words(&self, video_id: &str, title: &SharedString, cx: &App) -> Words {
        let details = self.details.as_ref().filter(|_| self.video_id == video_id);
        let is_covered = match details {
            Some(_) => self.is_title_covered(cx),
            None => is_title_covered(false, cx),
        };
        if is_covered {
            return Words { title: TITLE_HIDDEN.into(), channel: None, cover: None };
        }
        let owner = self.owner.as_ref().filter(|(name, _)| details.is_some() && !name.is_empty());
        Words {
            title: details.map_or_else(|| shown_title(title, false, cx), |details| self.shown_title(details, cx)),
            channel: owner.map(|(name, id)| channel_label(name, Some(id), cx)),
            cover: Cover::of(self.player.read(cx).offline().is_some(), cx),
        }
    }
}
