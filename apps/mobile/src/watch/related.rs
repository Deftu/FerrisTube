use std::mem::take;
use std::rc::Rc;

use ferristube_innertube::Chip;
use ferristube_tidy::{Part, Sifted};
use ferristube_ui::theme::Theme;
use gpui::{Context, Div, Pixels, ScrollHandle, SharedString, Stateful, px};

use super::Watch;
use crate::chips::chips;
use crate::shorts_shelf::hider;
use crate::small_row::narrow_row_height;
use crate::tools::hides;
use crate::video::Video;
use crate::video_row::ASPECT;
use crate::wide::Grid;

// The filters over the related videos.
#[derive(Default)]
pub struct Filters {
    names: Vec<SharedString>,
    // For `YouTube::more_related`.
    tokens: Vec<Option<String>>,
    chosen: usize,
    // The one that the page came with.
    first: usize,
    // Its videos and what comes after them, while another one is chosen.
    kept: Option<(Sifted<Rc<Video>>, Option<String>)>,
    scroll: ScrollHandle,
}

impl Filters {
    pub fn new(found: Vec<Chip>) -> Self {
        let first = found.iter().position(|chip| chip.is_selected).unwrap_or(0);
        let (names, tokens) = found.into_iter().map(|chip| (chip.name.into(), chip.token)).unzip();
        Self { names, tokens, chosen: first, first, kept: None, scroll: ScrollHandle::new() }
    }

    fn is_there(&self) -> bool {
        self.names.len() > 1
    }

    pub fn is_first(&self) -> bool {
        self.chosen == self.first
    }
}

impl Watch {
    pub(super) fn choose_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        let is_first = index == self.filters.first;
        let token = self.filters.tokens.get(index).cloned().flatten();
        if index == self.filters.chosen || (!is_first && token.is_none()) {
            return;
        }
        let shown = self.related.len();
        let left = (take(&mut self.related), self.next.take());
        if self.filters.is_first() {
            self.filters.kept = Some(left);
        }
        self.filters.chosen = index;
        self.more = None;
        self.has_more_failed = false;
        if is_first {
            (self.related, self.next) = self.filters.kept.take().unwrap_or_default();
            // The person can have hidden something meanwhile.
            self.related.sift(hider(Some(&self.sieve)));
        } else {
            self.next = token;
        }
        // The line above them stays, and with it the place on the page.
        self.arrange(shown, 0);
        if !is_first {
            self.load_more(cx);
        }
        cx.notify();
    }

    pub(super) fn render_filters(&self, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.filters.is_there() || hides(Part::Related, cx) {
            return None;
        }
        let this = cx.weak_entity();
        let names = self.filters.names.iter().cloned();
        Some(chips(names, self.filters.chosen, &self.filters.scroll, theme, move |index, _, cx| {
            let _ = this.update(cx, |this, cx| this.choose_filter(index, cx));
        }))
    }

    // What the last line has to fill, so that a short list doesn't pull the filters down the screen.
    pub(super) fn space_below(&self, grid: Grid, width: f32, height: Pixels) -> Pixels {
        if self.filters.is_first() {
            return px(0.0);
        }
        // At least as high as this, since all of them have a picture.
        let row = if self.beside.is_some() { narrow_row_height() } else { grid.cell(width) / ASPECT };
        #[expect(clippy::cast_precision_loss, reason = "no list is that long")]
        let rows = self.rows() as f32 * row;
        (height - px(rows)).max(px(0.0))
    }
}
