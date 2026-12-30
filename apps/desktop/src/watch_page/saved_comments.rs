use std::cell::RefCell;
use std::collections::HashMap;

use ferristube_downloads::SavedComment;
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, SharedString, div, px};

use super::WatchPage;
use super::details::{heading, text_button};
use crate::streamer::{Streamer, channel_label};
use crate::theme::Theme;

const SHOWN_FIRST: usize = 10;

// The comments that were saved with a download.
pub struct SavedComments {
    comments: Vec<Line>,
    is_open: bool,
    // The texts without the person's own name while it has to stay hidden, for that revision of Streamer mode.
    disguised: RefCell<(Option<u64>, HashMap<usize, SharedString>)>,
}

struct Line {
    author: SharedString,
    text: SharedString,
    replies: Option<SharedString>,
}

impl SavedComments {
    pub fn new(comments: Vec<SavedComment>) -> Option<Self> {
        let line = |comment: SavedComment| Line {
            author: comment.author.into(),
            text: comment.text.into(),
            replies: match comment.replies {
                0 => None,
                1 => Some("1 reply".into()),
                count => Some(format!("{count} replies").into()),
            },
        };
        let comments: Vec<_> = comments.into_iter().map(line).collect();
        (!comments.is_empty()).then(|| Self { comments, is_open: false, disguised: RefCell::default() })
    }

    fn text(&self, index: usize, line: &Line) -> SharedString {
        self.disguised.borrow().1.get(&index).unwrap_or(&line.text).clone()
    }

    fn disguise(&self, cx: &App) {
        let streamer = cx.global::<Streamer>();
        let mut disguised = self.disguised.borrow_mut();
        if disguised.0 == Some(streamer.revision()) {
            return;
        }
        let texts = streamer.hidden().map(|me| {
            let lines = self.comments.iter().enumerate();
            lines.filter_map(|(index, line)| Some((index, me.leave_out(&line.text)?.into()))).collect()
        });
        *disguised = (Some(streamer.revision()), texts.unwrap_or_default());
    }
}

impl WatchPage {
    pub(super) fn render_saved_comments(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let saved = self.saved_comments.as_ref()?;
        saved.disguise(cx);
        let SavedComments { comments, is_open, .. } = saved;
        let shown = if *is_open { comments.len() } else { SHOWN_FIRST };
        let small = |text: SharedString| {
            div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text)
        };
        let lines = comments.iter().take(shown).enumerate().map(|(index, line)| {
            div()
                .id(("saved-comment", index))
                .selectable(true)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(channel_label(&line.author, None, cx)),
                )
                .child(saved.text(index, line))
                .children(line.replies.clone().map(small))
        });
        let more = (shown < comments.len()).then(|| {
            text_button("all-saved-comments", theme).child(format!("Show all {}", comments.len())).on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some(comments) = &mut this.saved_comments {
                        comments.is_open = true;
                    }
                    cx.notify();
                }),
            )
        });
        let list = div()
            .pt_6()
            .flex()
            .flex_col()
            .items_start()
            .gap_4()
            .child(div().child(heading("Top comments")).child(small("Saved with this download".into())))
            .children(lines)
            .children(more);
        Some(list)
    }
}
