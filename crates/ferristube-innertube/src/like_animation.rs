use serde_json::Value;

use crate::json::{array, text};

// How a like looks on the page of a video about certain subjects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LikeAnimation {
    // YouTube's own name for the subject, the same in every language. Reads like "music" or "learning".
    pub theme: String,
    // The addresses of its Lottie files, for a light and a dark page.
    pub light: Option<String>,
    pub dark: Option<String>,
}

impl LikeAnimation {
    pub(crate) fn read(response: &Value) -> Option<Self> {
        let updates = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]);
        updates.iter().find_map(|update| {
            let animation = &update["payload"]["likeButtonAnimationEntity"];
            let (light, dark) = (text(&animation["animationLightUrl"]), text(&animation["animationDarkUrl"]));
            let theme = light.as_deref().or(dark.as_deref()).and_then(theme)?.to_owned();
            Some(Self { theme, light, dark })
        })
    }
}

// Out of an address that ends like "/animated_like_music_dark_v5.json".
fn theme(address: &str) -> Option<&str> {
    let (_, name) = address.rsplit_once("/animated_like_")?;
    let end = name.rfind("_light").or_else(|| name.rfind("_dark"))?;
    Some(&name[..end]).filter(|theme| !theme.is_empty())
}
