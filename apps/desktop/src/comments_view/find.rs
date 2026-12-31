use gpui::{Context, Pixels, TextSpot};

use super::CommentsView;
use super::list::ThreadList;
use super::thread::{Item, Row};
use crate::find::{More, Texts};
use crate::streamer::Streamer;

pub const COMMENT: &str = "comment";

pub(super) fn comment_spot(key: u64) -> TextSpot {
    TextSpot { part: COMMENT, row: key }
}

impl CommentsView {
    pub fn tell(&self, texts: &mut Texts, cx: &mut Context<Self>) {
        self.threads.update(cx, |threads, cx| threads.tell(texts, cx));
    }

    // Where in the window the comment begins, with its thread open.
    pub fn show_comment(&self, spot: TextSpot, cx: &mut Context<Self>) -> Option<Pixels> {
        self.threads.update(cx, |threads, cx| threads.show(spot.row, cx))
    }

    pub fn unfold_comment(&self, spot: TextSpot, cx: &mut Context<Self>) {
        self.threads.update(cx, |threads, cx| threads.unfold(spot.row, cx));
    }

    pub fn what_follows(&self) -> More {
        More::of(self.pages.has_more(), self.load.is_some())
    }

    pub fn load_next_page(&mut self, cx: &mut Context<Self>) {
        self.load_more(cx);
    }
}

impl ThreadList {
    fn tell(&mut self, texts: &mut Texts, cx: &Context<Self>) {
        let streamer = cx.global::<Streamer>();
        let (revision, me) = (streamer.revision(), streamer.hidden().map(|me| &**me));
        for thread in &mut self.threads {
            for item in thread.readable_items() {
                let spot = comment_spot(item.key);
                if let Some(comment) = item.comment_mut() {
                    // Those that were never drawn don't know yet.
                    comment.entry.disguise(revision, me);
                    comment.entry.tell(spot, texts);
                }
            }
        }
    }

    fn show(&mut self, key: u64, cx: &mut Context<Self>) -> Option<Pixels> {
        let (index, item) = self.find(key)?;
        let thread = &mut self.threads[index];
        if item > 0 && !thread.is_open {
            thread.glide(cx);
            thread.is_open = true;
            cx.notify();
        }
        let above: Pixels = self.threads[..index].iter().map(|thread| thread.total_height()).sum();
        let thread = &self.threads[index];
        let rows = thread.rows().take_while(|row| *row != Row::Comment(item));
        Some(self.top + above + rows.map(|row| thread.height(row)).sum::<Pixels>())
    }

    fn unfold(&mut self, key: u64, cx: &mut Context<Self>) {
        let entry = self.find(key).and_then(|(index, item)| self.threads[index].item_mut(item));
        if let Some(comment) = entry.and_then(Item::comment_mut)
            && comment.entry.is_folded()
        {
            comment.entry.toggle(cx);
            cx.notify();
        }
    }
}
