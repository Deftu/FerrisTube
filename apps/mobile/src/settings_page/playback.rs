use std::rc::Rc;

use ferristube_backend::saved_playback::QUALITIES;
use ferristube_extension::Value;
use ferristube_tidy::{ALL_SHORTS, INFO as TIDY, Tidy};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context, Div, SharedString, Stateful, Window};

use super::rows::{row, value};
use super::{Field, SettingsPage, field};
use crate::player::{SPEEDS, speed_label};
use crate::settings::Settings;
use crate::sheet::Entry;
use crate::tools::Tools;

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

    pub(super) fn render_playback(theme: &Theme, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let speed = speed_label(cx.global::<Settings>().playback.speed);
        vec![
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
                "auto-captions",
                "Automatic captions",
                Some("Made by YouTube"),
                field!(captions.includes_auto_generated),
                cx,
            ),
            Self::toggle("resumes", "Continue where you left off", None, field!(resumes), cx),
            Self::toggle("autoplay", "Autoplay", None, field!(autoplay), cx),
            Self::toggle("background", "Play in the background", None, field!(on_phone.plays_in_background), cx),
            Self::toggle(
                "small-window",
                "Small window",
                Some("When you leave the app"),
                field!(on_phone.has_small_window),
                cx,
            ),
        ]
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
