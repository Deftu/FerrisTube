use ferristube_backend::{Word, word};
use ferristube_gpui_sys::SYSTEM;
use ferristube_ui::downloads::megabytes;
use ferristube_voice_sys::{MODEL, PERMISSION_PAGE};
use gpui::prelude::*;
use gpui::{App, Context, Div, Empty, SharedString, Stateful, Window, div, px, relative, rgb};

use super::{Stage, VoiceDialog};
use crate::confirm::lines;
use crate::dialog::{Dialog, dialog_button};
use crate::form::focusable;
use crate::icons::Icon;
use crate::theme::{BRAND, Theme, white};
use crate::tooltip::tooltip;

const WIDTH: f32 = 480.0;
const MICROPHONE: f32 = 64.0;
// How far the ring around it goes when someone is loud.
const RING: f32 = 48.0;
// Two lines, so that the window keeps its size while the words come.
const WORDS_HEIGHT: f32 = 64.0;

impl VoiceDialog {
    fn title(&self, cx: &App) -> SharedString {
        match self.stage {
            Stage::Offer => word(Word::VoiceSearch, cx),
            Stage::Loading(_) => "Downloading voice search".into(),
            Stage::LoadFailed => "The download didn't finish".into(),
            Stage::Ready => "Voice search is ready".into(),
            Stage::Starting => "One moment...".into(),
            Stage::Listening => word(Word::Listening, cx),
            Stage::Finishing => "Searching...".into(),
            Stage::NothingHeard => word(Word::NothingHeard, cx),
            Stage::NoMicrophone => "No microphone found".into(),
            Stage::NoPermission => "Your microphone is blocked".into(),
            Stage::UnknownLanguage(_) => "This language doesn't work yet".into(),
            Stage::Broken => "Voice search didn't work".into(),
        }
    }

    fn text(&self) -> Vec<SharedString> {
        match &self.stage {
            Stage::Offer => {
                let size = megabytes(MODEL.size);
                vec![
                    format!(
                        "This needs a {size} download, once. It comes from Hugging Face, which sees your IP address \
                         when you download it."
                    )
                    .into(),
                    "What you say is turned into words on this computer. The sound isn't sent anywhere or saved. \
                     YouTube only gets the words you search for."
                        .into(),
                ]
            }
            Stage::LoadFailed => vec!["Check your connection and your free disk space, then try again.".into()],
            Stage::Ready => vec!["Your microphone is only on while this window is listening.".into()],
            Stage::NoMicrophone => vec!["Connect one, then try again.".into()],
            Stage::NoPermission => vec![
                SYSTEM
                    .words(
                        "Windows doesn't let FerrisTube use it. In Windows Settings, turn on microphone access and \
                         “Let desktop apps access your microphone”. Then try again.",
                        "Your system doesn't let FerrisTube use it. Allow the microphone in your system's settings, \
                         then try again.",
                    )
                    .into(),
            ],
            Stage::UnknownLanguage(name) => {
                let name = if name.is_empty() { "your YouTube language" } else { name };
                vec![format!("Voice search doesn't understand {name}. You can choose another one in Settings.").into()]
            }
            Stage::Broken => vec!["Something went wrong. Try again.".into()],
            Stage::Loading(_) | Stage::Starting | Stage::Listening | Stage::Finishing | Stage::NothingHeard => {
                Vec::new()
            }
        }
    }

    fn render_microphone(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_on = self.stage == Stage::Listening;
        let can_press = is_on || self.stage == Stage::NothingHeard;
        let hint = if is_on { "Search now" } else { "Try again" };
        let hover = theme.chip_hover;
        let ring = MICROPHONE + RING * if cx.reduce_motion() { 0.5 } else { self.level };
        let button = focusable("voice-microphone", theme)
            .size(px(MICROPHONE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .map(|button| match is_on {
                true => button.bg(rgb(BRAND)).child(Icon::Microphone.view(32.0, white(1.0))),
                false => button.bg(theme.chip).child(Icon::Microphone.view(32.0, theme.text)),
            })
            .map(|button| {
                if !can_press {
                    return button.opacity(0.5).cursor_default();
                }
                button
                    .track_focus(&self.microphone)
                    .aria_label(hint)
                    .tooltip(tooltip(hint))
                    .when(!is_on, |button| button.hover(move |style| style.bg(hover)))
                    .on_click(cx.listener(|this, _, window, cx| this.press_microphone(window, cx)))
            });
        let place = MICROPHONE + RING;
        let around = div()
            .absolute()
            .left(px((place - ring) / 2.0))
            .top(px((place - ring) / 2.0))
            .size(px(ring))
            .rounded_full()
            .bg(theme.chip_hover);
        div()
            .relative()
            .size(px(place))
            .flex()
            .items_center()
            .justify_center()
            .when(is_on, |place| place.child(around))
            .child(button)
    }

    fn render_listening(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let hint = match self.stage {
            Stage::Listening => "Say what you want to search for",
            Stage::NothingHeard => "Press the microphone to try again. Check that it isn't muted.",
            _ => "",
        };
        let words = if self.words.is_empty() {
            div().text_color(theme.text_secondary).child(hint)
        } else {
            div().text_size(px(24.0)).line_height(px(32.0)).child(self.words.clone())
        };
        div()
            .pt_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(div().w_full().min_h(px(WORDS_HEIGHT)).child(words))
            .child(self.render_microphone(theme, cx))
    }

    fn render_loading(saved: u64, theme: &Theme) -> Div {
        let share = saved as f32 / MODEL.size as f32;
        div()
            .pt_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(format!("{} of {}", megabytes(saved), megabytes(MODEL.size)))
            .child(
                div()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(theme.chip_hover)
                    .child(div().h_full().w(relative(share)).rounded_full().bg(theme.link)),
            )
            .child(div().text_color(theme.text_secondary).child("It goes on if you close this window."))
    }

    fn render_buttons(&self, theme: &Theme, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let close = |label: SharedString| {
            dialog_button("voice-cancel", label, theme)
                .track_focus(&self.cancel)
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
        };
        let main = |label: SharedString| {
            dialog_button("voice-main", label, theme).track_focus(&self.main).text_color(theme.link)
        };
        match self.stage {
            Stage::Offer => {
                vec![
                    close(word(Word::Cancel, cx)),
                    main("Download".into()).on_click(cx.listener(|_, _, _, cx| Self::download(cx))),
                ]
            }
            Stage::LoadFailed => {
                vec![
                    close(word(Word::Cancel, cx)),
                    main("Try again".into()).on_click(cx.listener(|_, _, _, cx| Self::download(cx))),
                ]
            }
            Stage::Loading(_) => {
                let stop = dialog_button("voice-stop", "Stop", theme)
                    .track_focus(&self.cancel)
                    .on_click(cx.listener(|_, _, _, cx| Self::stop_download(cx)));
                vec![
                    stop,
                    main(word(Word::Close, cx)).on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                ]
            }
            Stage::Ready => {
                let start = main("Start".into()).on_click(cx.listener(|this, _, window, cx| this.listen(window, cx)));
                vec![close(word(Word::Cancel, cx)), start]
            }
            Stage::Starting | Stage::Listening | Stage::Finishing | Stage::NothingHeard => {
                vec![close(word(Word::Cancel, cx))]
            }
            Stage::NoMicrophone | Stage::Broken => {
                let again =
                    main("Try again".into()).on_click(cx.listener(|this, _, window, cx| this.listen(window, cx)));
                vec![close(word(Word::Cancel, cx)), again]
            }
            Stage::NoPermission => {
                let again = dialog_button("voice-again", "Try again", theme)
                    .track_focus(&self.other)
                    .on_click(cx.listener(|this, _, window, cx| this.listen(window, cx)));
                let settings = (!PERMISSION_PAGE.is_empty()).then(|| {
                    main(SYSTEM.words("Open Windows Settings", "Open settings").into())
                        .on_click(cx.listener(|_, _, _, cx| Self::open_permissions(cx)))
                });
                [close(word(Word::Cancel, cx)), again].into_iter().chain(settings).collect()
            }
            Stage::UnknownLanguage(_) => {
                let choose = main("Open Settings".into())
                    .on_click(cx.listener(|this, _, window, cx| this.choose_language(window, cx)));
                vec![close(word(Word::Cancel, cx)), choose]
            }
        }
    }
}

impl Render for VoiceDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let body = match self.stage {
            Stage::Loading(saved) => Self::render_loading(saved, theme).into_any_element(),
            Stage::Starting | Stage::Listening | Stage::Finishing | Stage::NothingHeard => {
                self.render_listening(theme, cx).into_any_element()
            }
            _ => lines(&self.text(), theme).into_any_element(),
        };
        let dialog =
            Dialog { look, width: WIDTH, title: self.title(cx), body, buttons: self.render_buttons(theme, cx) };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
