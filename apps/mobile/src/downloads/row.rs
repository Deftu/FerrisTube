use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::LeftOff;
use ferristube_backend::downloads::fraction;
use ferristube_downloads::{Damaged, Item, VideoId};
use ferristube_text as text;
use ferristube_ui::downloads::{Kind, RowText, length};
use gpui::SharedString;

use crate::video::Video;

// What a line of the list shows. Made again only when its download changes.
pub struct Row {
    pub id: VideoId,
    // Nothing for one that is damaged.
    pub text: Option<RowText>,
    pub video: Rc<Video>,
}

impl Row {
    pub fn new(item: Arc<Item>, place: usize, is_better: bool, left_off: &LeftOff) -> Self {
        let text = RowText::new(item, place, is_better);
        let item = &text.item;
        let progress = if text.kind == Kind::Finished {
            let position = left_off.start(item.id.as_str(), item.duration, None);
            #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
            (item.duration > 0.0).then(|| (position / item.duration) as f32)
        } else {
            fraction(item)
        };
        let video = Video {
            id: text.key.clone(),
            title: text.title.clone(),
            channel: Some(item.channel.clone().into()).filter(|channel: &SharedString| !channel.is_empty()),
            line: item.channel.clone().into(),
            thumbnail: item.thumbnail.clone().map(Into::into),
            badge: (item.duration > 0.0).then(|| length(item.duration)),
            is_download: text.kind == Kind::Finished,
            progress,
            ..Video::default()
        };
        Self { id: item.id, video: Rc::new(video), text: Some(text) }
    }

    pub fn damaged(damaged: &Damaged) -> Self {
        let video =
            Video { title: text::phone_downloads::DAMAGED.get().into(), ..Video::with_id(damaged.id.to_string()) };
        Self { id: damaged.id, text: None, video: Rc::new(video) }
    }

    // Whether it still says what is so.
    pub fn is_same(&self, item: &Arc<Item>, place: usize) -> bool {
        self.text.as_ref().is_some_and(|text| Arc::ptr_eq(&text.item, item) && text.place == place)
    }
}
