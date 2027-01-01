use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, MouseButton, Pixels, SharedString, Stateful, TextRun, Window, div, px};

use super::PlaylistPage;
use super::header::copies;
use crate::streamer::without_handles;
use crate::theme::Theme;

const SIZE: f32 = 12.0;
const LINE: f32 = 18.0;
const GAP: f32 = 4.0;

// A description that is too long for two lines, cut so that "...more" fits behind it.
pub struct Summary {
    text: SharedString,
    more: SharedString,
    width: Pixels,
    // Nothing if all of it fits.
    lines: Option<(SharedString, Option<SharedString>)>,
}

impl Summary {
    pub fn new(text: SharedString, more: SharedString, width: Pixels, window: &Window) -> Self {
        let lines = cut(&text, &more, width, window);
        Self { text, more, width, lines }
    }

    pub fn is_for(&self, text: &SharedString, more: &SharedString, width: Pixels) -> bool {
        self.text == *text && self.more == *more && self.width == width
    }
}

fn cut(
    text: &SharedString,
    more: &str,
    width: Pixels,
    window: &Window,
) -> Option<(SharedString, Option<SharedString>)> {
    let style = window.text_style();
    let run = |len| TextRun { len, ..style.to_run(len) };
    let shaped = window.text_system().shape_text(text.clone(), px(SIZE), &[run(text.len())], Some(width), Some(3));
    let mut ends = Vec::with_capacity(3);
    let mut start = 0;
    for line in shaped.ok()? {
        let glyphs = line.wrap_boundaries().iter().filter_map(|wrap| {
            let glyph = line.runs().get(wrap.run_ix)?.glyphs.get(wrap.glyph_ix)?;
            Some(start + glyph.index)
        });
        ends.extend(glyphs);
        ends.push(start + line.len());
        start += line.len() + 1;
    }
    let &[first, second, _, ..] = ends.as_slice() else { return None };
    let first_line = text.get(..first)?.trim_end();
    let second_line = text.get(first..second)?.trim();
    let measure =
        |text: &str| window.text_system().shape_line(text.to_owned().into(), px(SIZE), &[run(text.len())], None);
    let room = width - measure(more).width() - px(GAP);
    let line = measure(second_line);
    let end = if line.width() > room { line.index_for_x(room)? } else { second_line.len() };
    let second_line = second_line.get(..end)?.trim_end();
    Some((first_line.to_owned().into(), (!second_line.is_empty()).then(|| second_line.to_owned().into())))
}

impl PlaylistPage {
    pub(super) fn render_description(
        &self,
        text: &SharedString,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let text = &without_handles(text, cx);
        let width = px(width);
        let more = SharedString::from(format!("...{}", word(Word::MoreInList, cx)));
        let mut summary = self.summary.borrow_mut();
        if summary.as_ref().is_none_or(|summary| !summary.is_for(text, &more, width)) {
            *summary = Some(Summary::new(text.clone(), more.clone(), width, window));
        }
        let lines = summary.as_ref().and_then(|summary| summary.lines.clone());
        let description = div()
            .id("description")
            .selectable(true)
            .pt(px(10.0))
            .text_size(px(SIZE))
            .line_height(px(LINE))
            .text_color(theme.text_secondary)
            .on_mouse_down(MouseButton::Right, copies(text.clone(), cx));
        let Some((first, second)) = lines else { return description.child(text.clone()) };
        let is_open = self.is_description_open;
        let toggle = |label: SharedString| div().flex_none().selectable(false).text_color(theme.text).child(label);
        let on_toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.is_description_open = !is_open;
            // It is a part of the first row while the page is narrow.
            this.list.remeasure_items(0..1);
            cx.notify();
        });
        if is_open {
            let less = toggle(word(Word::Less, cx)).id("less").cursor_pointer().on_click(on_toggle);
            return description.child(text.clone()).child(less);
        }
        let description = description.cursor_pointer().on_click(on_toggle);
        // An empty line has no height of its own.
        let line = |text| div().min_h(px(LINE)).whitespace_nowrap().child(text);
        description.child(line(first)).child(div().flex().gap(px(GAP)).children(second.map(line)).child(toggle(more)))
    }
}
