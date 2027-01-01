use ferristube_backend::{Word, word};
use ferristube_ui::buttons::tick_mark;
use gpui::prelude::*;
use gpui::{Context, Div, Empty, KeyDownEvent, Role, SharedString, Stateful, Toggled, Window, div, px};

use super::{Known, YourData, words};
use crate::backend::Backend;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::settings_page::folder_label;
use crate::theme::Theme;

const WIDTH: f32 = 480.0;
const TICK: f32 = 18.0;

impl YourData {
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let has_tick = self.known.as_ref().is_some_and(|known| known.here().is_some());
        let stops = [has_tick.then_some(&self.tick), Some(&self.cancel), Some(&self.confirm)];
        let stops: Vec<_> = stops.into_iter().flatten().collect();
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_videos(&self, known: &Known, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (count, bytes, folders) = known.here()?;
        let hover = theme.chip;
        let places = folders.into_iter().map(|folder| quiet(folder_label(folder, cx), theme));
        let text = div().flex_1().min_w_0().child(words::VIDEOS).child(quiet(words::videos(count, bytes), theme));
        let row = focusable("delete-videos", theme)
            .track_focus(&self.tick)
            .role(Role::CheckBox)
            .aria_label(words::VIDEOS)
            .aria_toggled(if self.has_videos { Toggled::True } else { Toggled::False })
            // Its mark is below the other texts, and what shows that it can be pressed goes beyond them.
            .mx(px(-10.0))
            .px_2()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .hover(move |style| style.bg(hover))
            .child(tick_mark(TICK, self.has_videos, theme))
            .child(text.children(places))
            .on_click(cx.listener(|this, _, _, cx| {
                this.has_videos = !this.has_videos;
                cx.notify();
            }));
        Some(row)
    }

    fn render_body(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let body = div().pt_2().flex().flex_col().gap_3().text_color(theme.text);
        let lead = div().text_color(theme.text_secondary).child(words::LEAD);
        let Some(known) = &self.known else {
            return body.child(lead).child(div().text_color(theme.text_secondary).child(words::LOOKING));
        };
        let part =
            |name: &'static str, bytes| {
                div().flex().gap_4().child(div().flex_1().min_w_0().child(name)).child(
                    div().flex_none().text_color(theme.text_secondary).child(SharedString::from(words::size(bytes))),
                )
            };
        let stays = known.videos.iter().filter_map(|videos| {
            Some(quiet(words::stays(&folder_label(&videos.folder, cx), videos.stays.as_ref()?), theme))
        });
        let is_signed_in = !cx.global::<Backend>().youtube.account().summaries().is_empty();
        let notes = [
            Some(words::OWN),
            is_signed_in.then_some(words::SESSION),
            self.setup.places.is_portable().then_some(words::PORTABLE),
        ];
        let trouble = self.problem.or(self.others_run.then_some(words::OTHERS));
        body.child(lead)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(part(words::SETTINGS, known.settings))
                    .when(known.rest > 0, |list| list.child(part(words::REST, known.rest))),
            )
            .children(self.render_videos(known, theme, cx))
            .children(stays)
            .children(notes.into_iter().flatten().map(|note| quiet(note, theme)))
            .children(trouble.map(|trouble| div().text_color(theme.text).child(trouble)))
    }
}

fn quiet(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text.into())
}

impl Render for YourData {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let cancel = dialog_button("cancel", word(Word::Cancel, cx), theme)
            .track_focus(&self.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let confirm = dialog_button("delete-data-now", words::DELETE, theme).track_focus(&self.confirm);
        let confirm = if self.can_delete() {
            confirm.text_color(theme.link).on_click(cx.listener(|this, _, _, cx| this.delete(cx)))
        } else {
            confirm.opacity(0.5).cursor_default()
        };
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: words::TITLE.into(),
            body: self.render_body(theme, cx).into_any_element(),
            buttons: vec![cancel, confirm],
        };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
