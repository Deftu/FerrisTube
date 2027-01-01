mod playlist;
mod video;

use std::mem::take;

use ferristube_backend::downloads::NOTICE;
use ferristube_backend::{Word, word};
use ferristube_downloads::{CaptionChoice, Choice, PlaylistInfo, Quality};
use gpui::prelude::*;
use gpui::{
    Context, Div, Empty, Entity, EventEmitter, FocusHandle, KeyDownEvent, Role, SharedString, Stateful, Toggled,
    Window, div, px,
};

use self::playlist::PlaylistForm;
use self::video::VideoForm;
use crate::backend::Backend;
use crate::dialog::{Dialog, cycle_focus, dialog_button};
use crate::downloads::{DownloadList, ListOrder, VideoOrder};
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::PageEvent;
use crate::player::AGREE;
use crate::settings::Settings;
use crate::theme::Theme;

const WIDTH: f32 = 440.0;
const ROW: f32 = 40.0;
// What the choice is until the person makes another one.
const USUAL_ROWS: u32 = 1080;

// Asks what to download of a video or a playlist.
pub struct DownloadDialog {
    list: Entity<DownloadList>,
    presence: Presence,
    form: Form,
    // Chosen, and only waiting for the notice.
    chosen: Option<Chosen>,
    is_remembered: bool,
    stops: Stops,
    // Set until the first frame.
    is_new: bool,
    // What gets the keys back.
    back: Option<FocusHandle>,
}

enum Form {
    None,
    Video(VideoForm),
    Playlist(PlaylistForm),
}

struct Chosen {
    orders: Vec<VideoOrder>,
    choice: Choice,
    // The one they are from.
    playlist: Option<PlaylistInfo>,
}

struct Stops {
    qualities: FocusHandle,
    audio: FocusHandle,
    captions: FocusHandle,
    remember: FocusHandle,
    cancel: FocusHandle,
    confirm: FocusHandle,
}

impl EventEmitter<PageEvent> for DownloadDialog {}

impl DownloadDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            list: DownloadList::of(cx),
            presence: Presence::hidden(),
            form: Form::None,
            chosen: None,
            is_remembered: false,
            stops: Stops {
                qualities: cx.focus_handle(),
                audio: cx.focus_handle(),
                captions: cx.focus_handle(),
                remember: cx.focus_handle(),
                cancel: cx.focus_handle(),
                confirm: cx.focus_handle(),
            },
            is_new: false,
            back: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // Doesn't ask if the person wanted their choice to be remembered.
    pub fn open(&mut self, order: ListOrder, cx: &mut Context<Self>) {
        self.chosen = None;
        self.is_remembered = false;
        match order {
            ListOrder::Video(order) => {
                if let Some(choice) = cx.global::<Settings>().downloads.choice() {
                    self.form = Form::None;
                    self.choose(Chosen { orders: vec![order], choice, playlist: None }, cx);
                    return;
                }
                self.form = Form::Video(VideoForm::new(order, &self.list, cx));
            }
            ListOrder::Playlist(order) => self.form = Form::Playlist(PlaylistForm::new(order, &self.list, cx)),
        }
        self.show(cx);
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        if !self.presence.is_shown() {
            self.presence.set(true);
            self.is_new = true;
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        self.leave(cx);
    }

    // The form stays for as long as it fades out, but asks for nothing more.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.is_new = false;
        match &mut self.form {
            Form::Video(form) => form.stop(),
            Form::Playlist(form) => form.stop(),
            Form::None => {}
        }
        cx.notify();
    }

    // Before the first download, the person has to read the notice.
    fn choose(&mut self, chosen: Chosen, cx: &mut Context<Self>) {
        self.chosen = Some(chosen);
        if cx.global::<Settings>().downloads.has_accepted_notice {
            self.finish(cx);
        } else {
            self.show(cx);
        }
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(Chosen { orders, choice, playlist }) = self.chosen.take() else { return };
        let count = orders.len();
        self.list.update(cx, |list, cx| list.add(orders, &choice, playlist.as_ref(), cx));
        let notice =
            if count == 1 { "Added to Downloads".into() } else { format!("Added {count} videos to Downloads") };
        cx.emit(PageEvent::Notice(notice.into()));
    }

    fn is_refused(&self) -> bool {
        matches!(&self.form, Form::Video(form) if form.is_refused())
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        if self.chosen.is_some() {
            cx.global_mut::<Settings>().downloads.has_accepted_notice = true;
            cx.global::<Settings>().save(cx);
            self.finish(cx);
            self.close(window, cx);
            return;
        }
        if self.is_refused() {
            return self.close(window, cx);
        }
        let chosen = match &mut self.form {
            Form::Video(form) if form.has_failed() => {
                if form.is_warned() {
                    cx.global::<Backend>().youtube.agree_to_warning(form.video_id());
                }
                form.load(&self.list, cx);
                window.focus(&self.stops.qualities, cx);
                cx.notify();
                return;
            }
            Form::Video(form) => form.chosen(),
            Form::Playlist(form) => form.chosen(),
            Form::None => None,
        };
        let Some(chosen) = chosen else { return };
        if self.is_remembered {
            self.remember(&chosen.choice, cx);
        }
        self.choose(chosen, cx);
        if self.chosen.is_none() {
            self.close(window, cx);
        } else {
            window.focus(&self.stops.confirm, cx);
        }
    }

    fn remember(&self, choice: &Choice, cx: &mut Context<Self>) {
        let downloads = &mut cx.global_mut::<Settings>().downloads;
        match &self.form {
            Form::Video(form) => {
                downloads.quality = Some(form.remembered_quality(choice));
                if let Some(takes_original) = form.takes_original_audio() {
                    downloads.takes_original_audio = takes_original;
                }
                if form.has_captions_menu() {
                    downloads.has_captions = has_captions(choice);
                }
            }
            _ => {
                downloads.quality = Some(choice.quality.clone());
                downloads.has_captions = has_captions(choice);
            }
        }
        cx.global::<Settings>().save(cx);
    }

    fn move_focus(&self, is_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let stops = &self.stops;
        let mut all = Vec::new();
        if self.chosen.is_none() {
            match &self.form {
                Form::Video(form) if form.has_offer() => {
                    all.push(&stops.qualities);
                    all.extend(form.has_audio_menu().then_some(&stops.audio));
                    all.extend(form.has_captions_menu().then_some(&stops.captions));
                    all.push(&stops.remember);
                }
                Form::Playlist(_) => all.extend([&stops.qualities, &stops.captions, &stops.remember]),
                _ => {}
            }
        }
        all.extend([&stops.cancel, &stops.confirm]);
        cycle_focus(&all, is_back, window, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if let Form::Video(form) = &mut self.form
            && self.chosen.is_none()
            && form.on_key(key, &self.stops, window, cx)
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match key {
            "escape" => self.close(window, cx),
            "tab" => self.move_focus(event.keystroke.modifiers.shift, window, cx),
            "up" | "down" if self.stops.qualities.is_focused(window) => {
                match &mut self.form {
                    Form::Video(form) => form.step(key == "down"),
                    Form::Playlist(form) => form.step(key == "down"),
                    Form::None => {}
                }
                cx.notify();
            }
            "enter" if self.stops.qualities.is_focused(window) => self.confirm(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_quality(
        &self,
        index: usize,
        name: SharedString,
        size: Option<SharedString>,
        is_chosen: bool,
        theme: &Theme,
    ) -> Stateful<Div> {
        let hover = theme.chip;
        let ring = if is_chosen { theme.link } else { theme.text_secondary };
        let mark = div().size(px(18.0)).flex_none().p(px(3.0)).rounded_full().border_2().border_color(ring);
        div()
            .id(("quality", index))
            .role(Role::RadioButton)
            .h(px(ROW))
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(mark.when(is_chosen, |mark| mark.child(div().size_full().rounded_full().bg(theme.link))))
            .child(div().flex_1().child(name))
            .children(size.map(|size| div().text_color(theme.text_secondary).child(size)))
    }

    // The rows share one stop for Tab. The arrow keys go through them.
    fn frame_qualities(&self, theme: &Theme) -> Stateful<Div> {
        focusable("qualities", theme)
            .track_focus(&self.stops.qualities)
            .role(Role::RadioGroup)
            .cursor_default()
            .flex()
            .flex_col()
            .rounded(px(8.0))
    }

    fn render_check(
        &self,
        id: &'static str,
        label: &'static str,
        is_on: bool,
        stop: &FocusHandle,
        theme: &Theme,
    ) -> Stateful<Div> {
        let hover = theme.chip;
        let mark = div().size(px(18.0)).flex_none().flex().items_center().justify_center().rounded(px(3.0));
        let mark = if is_on {
            mark.bg(theme.link).child(Icon::Check.view(16.0, theme.background))
        } else {
            mark.border_2().border_color(theme.text_secondary)
        };
        focusable(id, theme)
            .track_focus(stop)
            .role(Role::CheckBox)
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .h(px(ROW))
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .hover(move |style| style.bg(hover))
            .child(mark)
            .child(label)
    }

    fn render_remember(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        self.render_check("remember", "Remember my choice", self.is_remembered, &self.stops.remember, theme).on_click(
            cx.listener(|this, _, _, cx| {
                this.is_remembered = !this.is_remembered;
                cx.notify();
            }),
        )
    }
}

impl Render for DownloadDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        if take(&mut self.is_new) {
            self.back = window.focused(cx);
            let first = if self.chosen.is_some() { &self.stops.confirm } else { &self.stops.qualities };
            window.focus(first, cx);
        }
        let theme = cx.global::<Theme>();
        let (title, body, answer) = match (&self.chosen, &self.form) {
            (Some(_), _) | (None, Form::None) => {
                let notice = div().pt_2().text_color(theme.text_secondary).child(NOTICE);
                ("Before you download", notice.into_any_element(), Some("Download"))
            }
            (None, Form::Video(form)) => {
                let answer = match form {
                    _ if form.is_refused() => None,
                    _ if form.is_warned() => Some(AGREE),
                    _ if form.has_failed() => Some("Try again"),
                    _ => form.has_offer().then_some("Download"),
                };
                ("Download video", self.render_video(form, theme, window, cx), answer)
            }
            (None, Form::Playlist(form)) => {
                let answer = form.is_ready().then_some("Download");
                ("Download playlist", self.render_playlist(form, theme, cx), answer)
            }
        };
        let is_refused = self.is_refused();
        let cancel = dialog_button("cancel", word(if is_refused { Word::Close } else { Word::Cancel }, cx), theme)
            .track_focus(&self.stops.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let confirm = dialog_button("confirm", answer.unwrap_or("Download"), theme)
            .track_focus(&self.stops.confirm)
            .text_color(theme.link)
            .map(|button| match answer {
                Some(_) => button.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                None => button.opacity(0.5).cursor_default(),
            });
        let buttons = if is_refused { vec![cancel] } else { vec![cancel, confirm] };
        let dialog = Dialog { look, width: WIDTH, title: title.into(), body, buttons };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

fn has_captions(choice: &Choice) -> bool {
    match &choice.captions {
        CaptionChoice::None => false,
        CaptionChoice::Default => true,
        CaptionChoice::These(ids) => !ids.is_empty(),
    }
}

// The first is the best, which is more than most people need.
fn usual(qualities: impl Iterator<Item = (Quality, u32)>) -> Option<Quality> {
    let mut smallest = None;
    for (quality, rows) in qualities {
        if rows <= USUAL_ROWS {
            return Some(quality);
        }
        smallest = Some(quality);
    }
    smallest
}
