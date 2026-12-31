use ferristube_tidy::Part;
use gpui::{App, Context, ListOffset, Pixels, TextSpot, Window, px};

use super::saved::Origin;
use super::{WatchPage, details, playlist_panel, queue_panel, related, side_panel};
use crate::autoscroll::Scroller;
use crate::comments_view::COMMENT;
use crate::extensions::hides;
use crate::find::{Findable, More, Texts};

// Is always there as a whole.
pub(super) const CONTEXT: &str = "context";

impl WatchPage {
    // Not for a download, whose comments are a part of their own, and not beside a live chat, which never stands still.
    pub fn can_find(&self, cx: &App) -> bool {
        let chat = self.chat.read(cx);
        let has_chat = chat.is_shown() && !chat.is_hidden() && !hides(Part::LiveChat, cx);
        self.origin == Origin::YouTube && !has_chat
    }

    fn has_comments(&self, cx: &Context<Self>) -> bool {
        self.details.is_some() && !hides(Part::Comments, cx)
    }

    fn has_related(&self, cx: &Context<Self>) -> bool {
        self.details.is_some() && !hides(Part::Related, cx) && !self.is_related_covered(cx)
    }
}

impl Findable for WatchPage {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        if let Some(details) = &self.details {
            details.tell(self.shown_title(details, cx), self.is_title_covered(cx), texts, cx);
        }
        texts.add_drawn(details::SECTIONS);
        texts.add_drawn(CONTEXT);
        if self.side.read(cx).is_open() {
            self.side.read(cx).tell(texts);
        }
        self.queue_panel.read(cx).tell(texts, cx);
        self.playlist.read(cx).tell(texts, cx);
        if self.has_comments(cx) {
            self.comments.update(cx, |comments, cx| comments.tell(texts, cx));
        }
        if self.has_related(cx) {
            self.related.read(cx).tell(texts, cx);
        }
    }

    fn scrollers(&self, spot: TextSpot, cx: &Context<Self>) -> Vec<Scroller> {
        let own = match spot.part {
            side_panel::ROWS => Some(self.side.read(cx).find_scroller()),
            queue_panel::ROWS => Some(self.queue_panel.read(cx).find_scroller()),
            playlist_panel::ROWS => Some(self.playlist.read(cx).find_scroller()),
            _ => None,
        };
        own.into_iter().chain([self.scroller()]).collect()
    }

    fn show(&mut self, spot: TextSpot, _: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        let row = spot.row as usize;
        cx.notify();
        match spot.part {
            COMMENT => return self.comments.update(cx, |comments, cx| comments.show_comment(spot, cx)),
            related::ROWS => return Some(self.related.read(cx).top_of(row)),
            details::CHAPTERS => {
                self.unfold_description(cx);
                self.reveal_chapter(row);
            }
            side_panel::ROWS => self.side.update(cx, |side, cx| side.show_row(row, cx)),
            queue_panel::ROWS => self.queue_panel.update(cx, |queue, cx| queue.show_row(row, cx)),
            playlist_panel::ROWS => self.playlist.update(cx, |playlist, cx| playlist.show_row(row, cx)),
            _ => {}
        }
        None
    }

    fn unfold(&mut self, spot: TextSpot, _: &mut Window, cx: &mut Context<Self>) {
        match spot.part {
            COMMENT => self.comments.update(cx, |comments, cx| comments.unfold_comment(spot, cx)),
            details::DESCRIPTION_TEXT => self.unfold_description(cx),
            details::CHAPTERS => self.reveal_chapter(spot.row as usize),
            _ => {}
        }
        cx.notify();
    }

    fn more(&self, cx: &Context<Self>) -> More {
        let comments = if self.has_comments(cx) { self.comments.read(cx).what_follows() } else { More::Nothing };
        comments.or(if self.has_related(cx) { self.related.read(cx).what_follows() } else { More::Nothing })
    }

    // The comments come first on the page.
    fn load_next(&mut self, cx: &mut Context<Self>) {
        if self.has_comments(cx) && self.comments.read(cx).what_follows() == More::Waiting {
            self.comments.update(cx, |comments, cx| comments.load_next_page(cx));
        } else if self.has_related(cx) {
            self.related.update(cx, |related, cx| related.load_next_page(cx));
        }
    }
}

// To the row of a list, with its start at the upper edge.
pub(super) fn row_at_top(item_ix: usize) -> ListOffset {
    ListOffset { item_ix, offset_in_item: px(0.0) }
}
