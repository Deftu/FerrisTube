use std::sync::Arc;

use ferristube_backend::downloads::fraction;
use ferristube_backend::{Word, word};
use ferristube_downloads::{Problem, ProblemKind, State, VideoId};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, CursorStyle, Div, FontWeight, MouseButton, MouseDownEvent, ObjectFit, Pixels,
    Point, SharedString, Stateful, Window, div, img, px, relative, transparent_black,
};

use super::line::{DamagedText, Entry, HEADING, ItemText, Key, ROW};
use super::{DownloadsPage, MARGIN};
use crate::buttons::pill as button_pill;
use crate::downloads::{ListOrder, VideoOrder};
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::player::AGREE;
use crate::theme::{Theme, black, white};
use crate::tooltip::tooltip;

const PICTURE: f32 = 128.0;
const PICTURE_HEIGHT: f32 = 72.0;
const HANDLE: f32 = 24.0;
const GROUP: &str = "download";

impl DownloadsPage {
    pub(super) fn pause(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.pause(id, cx));
    }

    pub(super) fn resume(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.resume(id, cx));
    }

    pub(super) fn cancel(&mut self, id: VideoId, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.cancel(id, cx));
    }

    pub(super) fn download_again(&mut self, text: &DamagedText, cx: &mut Context<Self>) {
        if text.can_replace() {
            let video_id = text.damaged.id.to_string().into();
            let (title, channel) = (SharedString::default(), SharedString::default());
            let order = VideoOrder { video_id, title, channel, is_public: false };
            cx.emit(PageEvent::Download(ListOrder::Video(order)));
        }
    }

    // Only the ones that wait have a place to choose.
    pub(super) fn can_move(&self, line: usize, cx: &Context<Self>) -> bool {
        self.active > 1
            && !self.is_searching(cx)
            && matches!(&self.lines[line].entry, Entry::Item(text) if text.item.state == State::Waiting)
    }

    // The list can have changed while the menu was open.
    fn download_next(&mut self, id: VideoId, cx: &mut Context<Self>) {
        let place = |entry: &Entry| matches!(entry, Entry::Item(text) if text.item.id == id);
        let Some(from) = self.lines.iter().position(|line| place(&line.entry)) else { return };
        let next = (1..from).find(|line| self.can_move(*line, cx));
        if let Some(next) = next.filter(|_| self.can_move(from, cx)) {
            self.move_active(from - 1, next - 1, cx);
        }
    }

    pub(super) fn open_line_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = match self.lines[index].entry.clone() {
            Entry::Heading(_) => return,
            Entry::Item(text) if text.is_finished() => return self.open_menu(&text.item, position, window, cx),
            Entry::Item(text) => {
                let id = text.item.id;
                let first = match &text.item.state {
                    State::Paused(_) => self.entry(Icon::Play, "Resume", cx, move |this, _, cx| this.resume(id, cx)),
                    State::Failed(problem) => {
                        let (icon, name) = again(problem);
                        self.entry(icon, name, cx, move |this, _, cx| this.resume(id, cx))
                    }
                    _ => self.entry(Icon::Pause, "Pause", cx, move |this, _, cx| this.pause(id, cx)),
                };
                let is_waiting = |line: &usize| self.can_move(*line, cx);
                let next = (1..=self.active).find(is_waiting).filter(|next| *next < index && is_waiting(&index));
                let next = next.map(|_| {
                    self.entry(Icon::MoveToTop, "Download next", cx, move |this, _, cx| this.download_next(id, cx))
                });
                let cancel = self.entry(Icon::Close, "Cancel download", cx, move |this, _, cx| this.cancel(id, cx));
                [first].into_iter().chain(next).chain([cancel.starting_group()]).collect()
            }
            Entry::Damaged(text) => {
                let folder = text.damaged.folder.clone();
                let show = self.entry(Icon::Folder, "Show folder", cx, move |_, _, cx| cx.reveal_path(&folder));
                let again = text.can_replace().then(|| {
                    self.entry(Icon::Download, "Download again", cx, move |this, _, cx| {
                        this.download_again(&text, cx);
                    })
                });
                [show].into_iter().chain(again).collect()
            }
        };
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    pub(super) fn render_line(
        &self,
        entry: &Entry,
        top: f32,
        is_dragged: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let place = div().absolute().left_0().right_0().top(px(top));
        match entry {
            Entry::Heading(name) => place
                .h(px(HEADING))
                .px(px(MARGIN))
                .flex()
                .items_center()
                .text_size(px(20.0))
                .line_height(px(28.0))
                .headline()
                .child(*name),
            Entry::Item(text) => place.child(self.render_item(text, is_dragged, window, cx)),
            Entry::Damaged(text) => place.child(self.render_damaged(text, theme, window, cx)),
        }
    }

    fn has_ring(&self, id: VideoId, window: &Window) -> bool {
        self.focused == Some(Key::Video(id)) && self.focus.is_focused(window) && window.last_input_was_keyboard()
    }

    fn frame(
        &self,
        id: VideoId,
        is_dragged: bool,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ring = match (self.has_ring(id, window), is_dragged) {
            (true, _) => theme.text.into(),
            (_, true) => theme.outline.into(),
            _ => transparent_black(),
        };
        div()
            .id(SharedString::from(id.to_string()))
            .group(GROUP)
            .h(px(ROW))
            .mx(px(MARGIN - 10.0))
            .px_2()
            .flex()
            .items_center()
            .gap_4()
            .rounded(px(12.0))
            .border_2()
            .border_color(ring)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if let Some(index) = this.line_of(Key::Video(id)) {
                        this.open_line_menu(index, event.position, window, cx);
                    }
                }),
            )
    }

    fn render_item(
        &self,
        text: &Arc<ItemText>,
        is_dragged: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let id = text.item.id;
        let is_finished = text.is_finished();
        let picture = div()
            .relative()
            .w(px(PICTURE))
            .h(px(PICTURE_HEIGHT))
            .flex_none()
            .rounded(px(8.0))
            .bg(theme.chip)
            .children(
                text.item
                    .thumbnail
                    .clone()
                    .map(|picture| img(picture).size_full().rounded(px(8.0)).object_fit(ObjectFit::Cover)),
            )
            .when(text.item.duration > 0.0, |picture| {
                picture.child(
                    div()
                        .absolute()
                        .right_1()
                        .bottom_1()
                        .px_1()
                        .rounded(px(4.0))
                        .bg(black(0.6))
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(white(1.0))
                        .child(text.length.clone()),
                )
            });
        let export = self.list.read(cx).export_of(id).map(|export| export.percent());
        let facts = match export {
            Some(percent) => SharedString::from(format!("Saving as a file • {percent}%")),
            None if self.list.read(cx).is_updating(id) => "Updating the details...".into(),
            None => text.facts.clone(),
        };
        let bar = match (&text.item.state, export) {
            (_, Some(percent)) => Some(percent as f32 / 100.0),
            (State::Finished(_), None) => None,
            _ => fraction(&text.item),
        };
        let small = || div().truncate().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary);
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(text.title.clone()))
            .child(small().child(text.channel.clone()))
            .child(small().child(facts))
            .children(text.missing.clone().map(|missing| small().child(missing)))
            .children(bar.map(|part| {
                div()
                    .mt_1()
                    .w_full()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(theme.chip_hover)
                    .child(div().h_full().w(relative(part)).rounded_full().bg(theme.link))
            }));
        let buttons = if is_finished {
            self.finished_buttons(text, export.is_some(), window, cx)
        } else {
            self.active_buttons(text, theme, cx)
        };
        let hover = theme.chip;
        let line = self.line_of(Key::Video(id));
        self.frame(id, is_dragged, theme, window, cx)
            .when(is_dragged, |row| row.bg(theme.menu).shadow_lg())
            .when(is_finished, |row| {
                row.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.play(id, cx)))
            })
            .when(line.is_some_and(|line| self.can_move(line, cx)), |row| row.child(self.render_handle(id, theme, cx)))
            .child(picture)
            .child(words)
            .child(div().flex().flex_none().gap_1().children(buttons))
    }

    fn render_handle(&self, id: VideoId, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("handle")
            .w(px(HANDLE))
            .h_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::OpenHand)
            .tooltip(tooltip("Drag to reorder"))
            .child(Icon::DragHandle.view(24.0, theme.text_secondary))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    if let Some(line) = this.line_of(Key::Video(id)) {
                        this.start_drag(line, event.position, window, cx);
                    }
                }),
            )
    }

    fn active_buttons(&self, text: &ItemText, theme: &Theme, cx: &Context<Self>) -> Vec<AnyElement> {
        let id = text.item.id;
        let (icon, name) = match &text.item.state {
            State::Paused(_) => (Icon::Play, "Resume"),
            State::Failed(problem) => again(problem),
            _ => (Icon::Pause, "Pause"),
        };
        let goes_on = !matches!(text.item.state, State::Paused(_) | State::Failed(_));
        let main = round_button(name, icon, name, theme).on_click(
            cx.listener(move |this, _, _, cx| if goes_on { this.pause(id, cx) } else { this.resume(id, cx) }),
        );
        let cancel = round_button("cancel", Icon::Close, "Cancel download", theme)
            .on_click(cx.listener(move |this, _, _, cx| this.cancel(id, cx)));
        vec![main.into_any_element(), cancel.into_any_element()]
    }

    fn finished_buttons(
        &self,
        text: &Arc<ItemText>,
        is_exported: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.global::<Theme>();
        let id = text.item.id;
        let has_ring = self.has_ring(id, window);
        let stop = is_exported.then(|| {
            round_button("stop-saving", Icon::Close, word(Word::Cancel, cx), theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(export) = this.list.read(cx).export_of(id) {
                        export.cancel();
                    }
                },
            ))
        });
        let item = text.item.clone();
        let more = div().when(!has_ring, |more| more.invisible().group_hover(GROUP, |style| style.visible())).child(
            round_button("more", Icon::More, word(Word::MoreActions, cx), theme).on_click(cx.listener(
                move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_menu(&item, event.position(), window, cx);
                },
            )),
        );
        stop.map(IntoElement::into_any_element).into_iter().chain([more.into_any_element()]).collect()
    }

    fn render_damaged(
        &self,
        text: &Arc<DamagedText>,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let folder = text.damaged.folder.clone();
        let show =
            pill("show-folder", "Show folder", theme).on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&folder)));
        let again = text.can_replace().then(|| {
            let text = text.clone();
            pill("download-again", "Download again", theme)
                .on_click(cx.listener(move |this, _, _, cx| this.download_again(&text, cx)))
        });
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(text.title.clone()))
            .child(
                div()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(theme.text_secondary)
                    .child(text.message.clone()),
            );
        self.frame(text.damaged.id, false, theme, window, cx)
            .child(words)
            .child(div().flex().flex_none().gap_2().child(show).children(again))
    }
}

fn round_button(id: &'static str, icon: Icon, name: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let name = name.into();
    let hover = theme.chip_hover;
    focusable(id, theme)
        .tab_stop(false)
        .size(px(40.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(move |style| style.bg(hover))
        .aria_label(name.clone())
        .tooltip(tooltip(name))
        .child(icon.view(24.0, theme.text))
}

fn pill(id: &'static str, name: &'static str, theme: &Theme) -> Stateful<Div> {
    button_pill(id, theme).tab_stop(false).child(name)
}

// What to do about it. A warning only needs the person's word.
fn again(problem: &Problem) -> (Icon, &'static str) {
    if problem.kind == ProblemKind::Warning { (Icon::Check, AGREE) } else { (Icon::Replay, "Try again") }
}
