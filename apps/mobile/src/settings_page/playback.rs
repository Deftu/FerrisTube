use std::rc::Rc;

use ferristube_backend::saved_playback::QUALITIES;
use ferristube_extension::Value;
use ferristube_media_sys::Ears;
use ferristube_tidy::{ALL_SHORTS, INFO as TIDY, Tidy};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context, Div, SharedString, Stateful, Window, div, px};

use super::rows::{SIDE, dependent, leads, row, value};
use super::{Field, Place, SettingsPage, field};
use crate::player::{SPEEDS, speed_label};
use crate::settings::{Background, ByItself, Settings};
use crate::sheet::Entry;
use crate::tools::Tools;
use crate::top_bar::icon_button;

// Of the rows that are always there.
const AFTER_BACKGROUND: usize = 10;

fn name(quality: Option<u32>) -> SharedString {
    quality.map_or("Auto".into(), |rows| format!("{rows}p").into())
}

impl SettingsPage {
    fn render_quality(
        id: &'static str,
        title: &'static str,
        field: Field<Option<u32>>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let chosen = (field.get)(cx.global::<Settings>());
        let offer = cx.listener(move |_, _, _, cx| {
            let entries = [None].into_iter().chain(QUALITIES.map(Some)).map(|quality| {
                let pick = move |_: &mut Window, cx: &mut App| {
                    Settings::change(|settings| (field.set)(settings, quality), cx);
                    cx.refresh_windows();
                };
                Entry::choice(name(quality), quality == chosen, Rc::new(pick))
            });
            Self::offer(title, entries.collect(), cx);
        });
        row(id, title.into(), None, theme).child(value(name(chosen), theme)).on_click(offer)
    }

    fn render_trailers(theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        const CHOICES: [(ByItself, &str); 3] =
            [(ByItself::Always, "Always"), (ByItself::OnWifi, "Wi-Fi only"), (ByItself::Never, "Off")];
        let chosen = cx.global::<Settings>().on_phone.trailers;
        let name = CHOICES.into_iter().find(|(choice, _)| *choice == chosen).map_or("", |(_, name)| name);
        let offer = cx.listener(move |_, _, _, cx| {
            let entries = CHOICES.map(|(choice, name)| {
                let pick = move |_: &mut Window, cx: &mut App| {
                    Settings::change(|settings| settings.on_phone.trailers = choice, cx);
                    cx.refresh_windows();
                };
                Entry::choice(name, choice == chosen, Rc::new(pick))
            });
            Self::offer("Autoplay trailers", entries.into(), cx);
        });
        row("trailers", "Autoplay trailers".into(), Some("On channel pages, without sound"), theme)
            .child(value(name, theme))
            .on_click(offer)
    }

    fn render_background(theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        const CHOICES: [(Background, &str); 3] =
            [(Background::Off, "Off"), (Background::WithHeadphones, "With headphones"), (Background::Always, "Always")];
        const TITLE: &str = "Play in the background";
        let chosen = cx.global::<Settings>().on_phone.plays_in_background;
        let name = CHOICES.into_iter().find(|(choice, _)| *choice == chosen).map_or("", |(_, name)| name);
        let offer = cx.listener(move |_, _, _, cx| {
            let choices =
                CHOICES.into_iter().filter(|(choice, _)| Ears::IS_SUPPORTED || *choice != Background::WithHeadphones);
            let entries = choices.map(|(choice, name)| {
                let pick = move |_: &mut Window, cx: &mut App| {
                    Settings::change(|settings| settings.on_phone.plays_in_background = choice, cx);
                    cx.refresh_windows();
                };
                Entry::choice(name, choice == chosen, Rc::new(pick))
            });
            let note = Ears::IS_SUPPORTED.then_some("Hearing aids, cars and Bluetooth speakers count as headphones.");
            Self::offer_with(TITLE, note, entries.collect(), cx);
        });
        row("background", TITLE.into(), None, theme).child(value(name, theme)).on_click(offer)
    }

    fn offer_speeds(cx: &mut Context<Self>) {
        let chosen = cx.global::<Settings>().playback.speed;
        let entries = SPEEDS.map(|speed| {
            let pick = move |_: &mut Window, cx: &mut App| {
                Settings::change(|settings| settings.playback.speed = speed, cx);
                cx.refresh_windows();
            };
            Entry::choice(speed_label(speed), (speed - chosen).abs() < f64::EPSILON, Rc::new(pick))
        });
        Self::offer("Speed", entries.into(), cx);
    }

    pub(super) fn render_speeds(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let speeds = cx.global::<Settings>().playback.channel_speeds.all().rev();
        let rows = speeds.enumerate().map(|(index, kept)| {
            let channel = kept.channel.clone();
            let remove = icon_button("remove", Icon::Close, "Remove", 20.0, theme).on_click(move |_, _, cx| {
                Settings::change(|settings| settings.playback.channel_speeds.forget(&channel), cx);
                cx.refresh_windows();
            });
            div()
                .id(("channel-speed", index))
                .pl(px(SIDE))
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_size(px(16.0)).child(SharedString::from(&kept.name)))
                .child(value(speed_label(kept.speed), theme))
                .child(remove)
        });
        div().children(rows.collect::<Vec<_>>())
    }

    pub(super) fn render_playback(theme: &Theme, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let speed = speed_label(cx.global::<Settings>().playback.speed);
        let mut rows = vec![
            Self::render_quality("quality", "Quality on Wi-Fi", field!(playback.quality), theme, cx),
            Self::render_quality(
                "mobile-quality",
                "Quality on mobile data",
                field!(on_phone.mobile_quality),
                theme,
                cx,
            ),
            row("speed", "Speed".into(), None, theme)
                .child(value(speed, theme))
                .on_click(cx.listener(|_, _, _, cx| Self::offer_speeds(cx))),
            Self::toggle(
                "original-audio",
                "Original sound",
                Some("Instead of dubs"),
                field!(playback.prefers_original_audio),
                cx,
            ),
            Self::toggle(
                "auto-captions",
                "Automatic captions",
                Some("Made by YouTube"),
                field!(captions.includes_auto_generated),
                cx,
            ),
            Self::toggle("resumes", "Continue where you left off", None, field!(resumes), cx),
            dependent(
                "continues-music-row",
                Self::toggle(
                    "continues-music",
                    "Continue music too",
                    Some("Songs and music videos"),
                    field!(playback.continues_music),
                    cx,
                ),
                cx.global::<Settings>().resumes,
            ),
            Self::toggle("autoplay", "Autoplay", None, field!(autoplay), cx),
            Self::render_trailers(theme, cx),
            Self::render_background(theme, cx),
            Self::toggle(
                "small-window",
                "Small window",
                Some("When you leave the app"),
                field!(on_phone.has_small_window),
                cx,
            ),
            Self::toggle(
                "channel-cards",
                "Cards over the video",
                Some("Videos and links from the channel"),
                field!(on_phone.has_channel_cards),
                cx,
            ),
            Self::toggle("copy-link", "Copy link button", None, field!(on_phone.has_copy_link), cx),
            Self::toggle(
                "copy-link-at-time",
                "Copy link with timestamp button",
                None,
                field!(on_phone.has_copy_link_at_time),
                cx,
            ),
        ];
        if Ears::IS_SUPPORTED {
            let ears = [
                Self::toggle(
                    "headphones",
                    "Go on when headphones connect",
                    Some("Up to 10 minutes after a pause"),
                    field!(on_phone.goes_on_with_headphones),
                    cx,
                ),
                Self::toggle(
                    "silent",
                    "Pause when the volume is at zero",
                    Some("Goes on when you turn it up"),
                    field!(on_phone.pauses_when_silent),
                    cx,
                ),
            ];
            rows.splice(AFTER_BACKGROUND..AFTER_BACKGROUND, ears);
        }
        // Beside the speed of all the others.
        if cx.global::<Settings>().playback.channel_speeds.all().next().is_some() {
            let speeds = leads(row("channel-speeds", "Speed of channels".into(), None, theme), theme);
            rows.insert(3, speeds.on_click(cx.listener(|this, _, _, cx| this.open(Place::Speeds, cx))));
        }
        rows
    }
}

pub fn hides_shorts(cx: &App) -> bool {
    Tools::is_on(&TIDY, cx) && Tools::options(&TIDY, cx).is_on(&TIDY, ALL_SHORTS)
}

// The same switch as in "Tidy up", which comes on with it. Returns false if that would bring back what else was chosen
// there before it was switched off.
pub fn toggle_shorts(cx: &mut App) -> bool {
    let is_hidden = hides_shorts(cx);
    if !Tools::is_on(&TIDY, cx) {
        let mut others = Tools::options(&TIDY, cx).clone();
        others.remove_value(ALL_SHORTS);
        if Tidy::read(&others) != Tidy::default() {
            return false;
        }
    }
    Tools::change(
        &TIDY,
        |choices| {
            choices.is_on = Some(true);
            choices.options.set(ALL_SHORTS, Value::Switch(!is_hidden));
        },
        cx,
    );
    cx.refresh_windows();
    true
}
