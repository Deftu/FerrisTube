pub use ferristube_backend::{LeftOff, owner_key};
use gpui::App;

use crate::settings::Folders;

pub fn left_off(cx: &mut App) -> LeftOff {
    let settings = cx.global::<Folders>().settings.clone();
    LeftOff::beside(&settings, cx)
}
