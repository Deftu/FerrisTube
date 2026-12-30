use std::cell::RefCell;

use crate::ferristube::extension::playing;

thread_local! {
    static LAST: RefCell<Option<String>> = const { RefCell::new(None) };
}

// Whether another video plays than the last time that this was asked.
pub fn is_new() -> bool {
    let video = playing::now().map(|now| now.video.id);
    let last = LAST.replace(video.clone());
    video.is_some() && video != last
}
