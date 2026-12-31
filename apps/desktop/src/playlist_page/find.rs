use gpui::{Context, ListOffset, Pixels, TextSpot, Window, px};

use super::PlaylistPage;
use crate::autoscroll::Scroller;
use crate::find::{Findable, More, Texts, tell_video};
use crate::streamer::{channel_label, without_handles};

const HEAD: &str = "playlist-head";
const ROW: &str = "playlist-video";

pub(super) const HEAD_SPOT: TextSpot = TextSpot { part: HEAD, row: 0 };

pub(super) fn row_spot(index: usize) -> TextSpot {
    TextSpot { part: ROW, row: index as u64 }
}

impl Findable for PlaylistPage {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        let Some(header) = &self.header else { return };
        texts.add_at(HEAD_SPOT, &header.title);
        if let Some(owner) = &header.owner {
            texts.add_at(HEAD_SPOT, &channel_label(owner, header.owner_id.as_ref(), cx));
        }
        if let Some(description) = &header.description {
            texts.add_at(HEAD_SPOT, &without_handles(description, cx));
        }
        for (index, row) in self.rows.iter().enumerate() {
            tell_video(&row.video, row_spot(index), texts, cx);
        }
    }

    fn scrollers(&self, spot: TextSpot, _: &Context<Self>) -> Vec<Scroller> {
        let panel = (spot.part == HEAD).then(|| Scroller::Page(self.panel.clone()));
        panel.into_iter().chain([Scroller::List(self.list.clone())]).collect()
    }

    fn show(&mut self, spot: TextSpot, _: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        // The header is a row too.
        let item_ix = if spot.part == ROW { spot.row as usize + 1 } else { 0 };
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(0.0) });
        cx.notify();
        None
    }

    fn more(&self, _: &Context<Self>) -> More {
        More::of(self.next.is_some(), self.load.is_some())
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        if self.next.is_some() && self.load.is_none() {
            self.load(cx);
        }
    }
}
