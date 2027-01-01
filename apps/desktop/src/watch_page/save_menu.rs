use anyhow::Result;
use ferristube_account::Identity;
use ferristube_innertube::{EditFailure, SaveOption};
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Div, Empty, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle,
    SharedString, Stateful, Subscription, Task, Window, div, px,
};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::card_state::Clicks;
use crate::cards::{failure, spinner};
use crate::icons::Icon;
use crate::library::on_library_change;
use crate::motion::{Look, Presence};
use crate::navigation::PageEvent;
use crate::playlist_form::PlaylistForm;
use crate::popover::{Origin, card, popover};
use crate::streamer::{covers, small_cover};
use crate::stretch::Stretch;
use crate::theme::Theme;

// The person's playlists, with a tick at the ones that have the video.
pub struct SaveMenu {
    backend: Backend,
    video_id: String,
    // Whose playlists these are.
    who: Option<Identity>,
    presence: Presence,
    size: Stretch,
    options: Options,
    form: Entity<PlaylistForm>,
    // Counts the button below the playlists too.
    cursor: Option<usize>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    wants_focus: bool,
    // The person wants to see their playlists though Streamer mode covers them.
    is_uncovered: bool,
    _form: Subscription,
}

enum Options {
    Loading { _load: Option<Task<()>> },
    Failed,
    Ready(Vec<OptionRow>),
}

struct OptionRow {
    playlist: String,
    title: SharedString,
    is_saved: bool,
    clicks: Clicks<bool>,
}

impl EventEmitter<PageEvent> for SaveMenu {}

impl SaveMenu {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let form = cx.new(PlaylistForm::new);
        Self {
            backend: cx.global::<Backend>().clone(),
            video_id: String::new(),
            who: None,
            presence: Presence::hidden(),
            size: Stretch::default(),
            options: Options::Loading { _load: None },
            cursor: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            back: None,
            wants_focus: false,
            is_uncovered: false,
            _form: cx.subscribe(&form, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            form,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // Nothing if there's neither a menu nor its form to draw.
    pub fn look(&self, cx: &App) -> Option<Look> {
        self.presence.look(cx).or_else(|| self.form.read(cx).look(cx))
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.form.update(cx, PlaylistForm::dismiss);
        self.close_menu(cx);
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.wants_focus = false;
        self.presence.set(false);
        // What has loaded stays while the menu fades out.
        if matches!(self.options, Options::Loading { .. }) {
            self.options = Options::Loading { _load: None };
        }
        cx.notify();
    }

    pub fn open(&mut self, video_id: String, cx: &mut Context<Self>) {
        self.presence.set(true);
        self.is_uncovered = false;
        self.size.stop();
        self.video_id = video_id;
        self.cursor = None;
        self.wants_focus = true;
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.who = self.backend.youtube.account().identity();
        let (youtube, video_id) = (self.backend.youtube.clone(), self.video_id.clone());
        let options = self.backend.run(async move { youtube.save_options(&video_id).await });
        let load = cx.spawn(async move |this, cx| {
            let options = options.await;
            let _ = this.update(cx, |this, cx| this.receive(options, cx));
        });
        self.options = Options::Loading { _load: Some(load) };
        cx.notify();
    }

    fn receive(&mut self, options: Result<Vec<SaveOption>>, cx: &mut Context<Self>) {
        self.size.start(cx);
        self.options = match options {
            Ok(options) => {
                let row = |option: SaveOption| OptionRow {
                    playlist: option.playlist,
                    title: option.title.into(),
                    is_saved: option.is_saved,
                    clicks: Clicks::new(option.is_saved),
                };
                Options::Ready(options.into_iter().map(row).collect())
            }
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "the playlists didn't load: {error:#}");
                Options::Failed
            }
        };
        cx.notify();
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Options::Ready(rows), Some(who)) = (&mut self.options, self.who.clone()) else { return };
        let Some(row) = rows.get_mut(index) else { return };
        row.is_saved = !row.is_saved;
        let (is_saved, playlist, title) = (row.is_saved, row.playlist.clone(), row.title.clone());
        let (video_id, backend) = (self.video_id.clone(), self.backend.clone());
        let clicks = row.clicks.clone();
        let mut turn = clicks.take_turn();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent =
                backend.run(async move { Ok(youtube.set_saved(&who, &playlist, &video_id, is_saved).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                on_library_change(cx);
                let settled = clicks.settle(result.is_ok().then_some(is_saved));
                let row = match &mut this.options {
                    Options::Ready(rows) => rows.iter_mut().find(|row| row.clicks.is(&clicks)),
                    _ => None,
                };
                let notice = match result {
                    Ok(()) if is_saved => format!("Saved to {title}"),
                    Ok(()) => format!("Removed from {title}"),
                    Err(failure @ EditFailure::Unclear(_)) => {
                        log::warn!("nobody knows whether a playlist was changed: {failure}");
                        if row.is_some() && settled.is_some() && this.is_open() {
                            this.load(cx);
                        }
                        format!("YouTube didn't answer, so it's unclear whether {title} was changed.")
                    }
                    Err(failure) => {
                        log::warn!("a playlist wasn't changed: {failure}");
                        if let Some((row, settled)) = row.zip(settled) {
                            row.is_saved = settled.value;
                        }
                        format!("{title} wasn't changed. Try again.")
                    }
                };
                cx.emit(PageEvent::Notice(notice.into()));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn is_covered(&self, cx: &App) -> bool {
        covers(Cover::Pages, cx) && !self.is_uncovered
    }

    fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_uncovered = true;
        self.size.start(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn option_count(&self) -> usize {
        if let Options::Ready(options) = &self.options { options.len() } else { 0 }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.give_back_focus(window, cx);
        let video_ids = vec![self.video_id.clone()];
        self.form.update(cx, |form, cx| form.create("New playlist", video_ids, window, cx));
    }

    fn give_back_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.back.take().filter(|_| self.focus.is_focused(window)) {
            window.focus(&back, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.option_count();
        let cursor = match event.keystroke.key.as_str() {
            "enter" | "space" if self.is_covered(cx) => {
                self.uncover(window, cx);
                return cx.stop_propagation();
            }
            "down" | "up" | "home" | "end" if self.is_covered(cx) => return cx.stop_propagation(),
            "down" => self.cursor.map_or(0, |cursor| if cursor >= last { 0 } else { cursor + 1 }),
            "up" => self.cursor.map_or(last, |cursor| cursor.checked_sub(1).unwrap_or(last)),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                match self.cursor {
                    Some(cursor) if cursor < last => self.toggle(cursor, cx),
                    Some(_) => self.create(window, cx),
                    None => {}
                }
                return cx.stop_propagation();
            }
            "escape" | "tab" => {
                self.close_menu(cx);
                self.give_back_focus(window, cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        self.cursor = Some(cursor);
        self.scroll.scroll_to_item(cursor);
        cx.stop_propagation();
        cx.notify();
    }

    fn render_line(&self, index: usize, theme: &Theme) -> Stateful<Div> {
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        div()
            .id(("save-option", index))
            .h(px(40.0))
            .px_4()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .cursor_pointer()
            .when(self.cursor == Some(index), |line| line.bg(hover))
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
    }

    fn render_option(&self, index: usize, option: &OptionRow, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        self.render_line(index, theme)
            .child(div().size(px(18.0)).flex_none().rounded(px(2.0)).map(|tick| {
                if option.is_saved {
                    tick.bg(theme.inverse).child(Icon::Check.view(18.0, theme.inverse_text))
                } else {
                    tick.border_2().border_color(theme.text_secondary)
                }
            }))
            .child(div().truncate().child(option.title.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(index, cx)))
    }
}

impl Render for SaveMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.wants_focus {
            self.wants_focus = false;
            self.back = window.focused(cx).filter(|focused| *focused != self.focus).or(self.back.take());
            self.cursor = window.last_input_was_keyboard().then_some(0);
            cx.defer_in(window, |this, window, cx| window.focus(&this.focus, cx));
        }
        if !self.presence.is_shown() && self.focus.is_focused(window) {
            cx.defer_in(window, Self::give_back_focus);
        }
        let Some(look) = self.presence.look(cx) else {
            return if self.form.read(cx).look(cx).is_some() {
                self.form.clone().into_any_element()
            } else {
                Empty.into_any_element()
            };
        };
        let theme = cx.global::<Theme>();
        let body =
            div().id("save-options").flex().flex_col().max_h(px(280.0)).overflow_y_scroll().track_scroll(&self.scroll);
        let body = match &self.options {
            _ if self.is_covered(cx) => {
                let text = "Streamer mode is on, so your playlists are covered.";
                let on_show = cx.listener(|this, _: &ClickEvent, window, cx| this.uncover(window, cx));
                body.child(small_cover("show-playlists", text, theme, on_show))
            }
            Options::Loading { .. } => body.items_center().py_4().child(spinner(theme)),
            Options::Failed => body.px_4().py_2().child(failure("Your playlists didn't load.", theme, cx, Self::load)),
            Options::Ready(options) if options.is_empty() => {
                body.px_4().py_2().text_color(theme.text_secondary).child("You have no playlists yet.")
            }
            Options::Ready(options) => {
                body.children(options.iter().enumerate().map(|(index, row)| self.render_option(index, row, theme, cx)))
            }
        };
        let menu = div()
            .id("save-menu")
            .occlude()
            .w(px(260.0))
            .py_2()
            .border_1()
            .text_color(theme.text)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)))
            .child(div().px_4().py_2().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).child("Save video to..."))
            .child(self.size.view(body))
            .child(
                div().pt_2().mt_2().border_t_1().border_color(theme.outline).child(
                    self.render_line(self.option_count(), theme)
                        .child(Icon::Add.view(24.0, theme.text))
                        .child("New playlist")
                        .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                ),
            );
        let card = card(theme);
        div().child(popover(look, Origin::TOP_RIGHT, card, menu)).child(self.form.clone()).into_any_element()
    }
}
