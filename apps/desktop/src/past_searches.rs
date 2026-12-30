use ferristube_backend::PastSearches;
use gpui::App;

use crate::settings::Folders;

pub fn past_searches(cx: &mut App) -> PastSearches {
    let settings = cx.global::<Folders>().settings.clone();
    PastSearches::beside(&settings, cx)
}
