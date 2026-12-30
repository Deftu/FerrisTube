use ferristube_ui::downloads::megabytes;
use ferristube_voice_sys::MODEL;
use gpui::prelude::*;
use gpui::{Context, Div, Window, div};

use super::buttons::button;
use super::general::Choice;
use super::rows::{card, heading, row};
use super::{OptionId, SettingsPage};
use crate::settings::Settings;
use crate::theme::Theme;
use crate::voice_search::{ModelStage, Spoken, VoiceModel};

const LANGUAGE_MENU: OptionId = ("voice", "voice-language");

pub const VOICE_LANGUAGE: (&str, &str, &str) =
    (LANGUAGE_MENU.1, "Language you speak", "Common languages work best. Others can come out wrong more often.");

impl SettingsPage {
    pub(super) fn render_voice(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let chosen = Spoken::chosen(cx.global::<Settings>());
        let choice = Choice {
            menu: LANGUAGE_MENU,
            names: || Spoken::all().map(|spoken| spoken.name().into()).collect(),
            count: Spoken::all().count(),
            chosen: Spoken::all().position(|spoken| spoken == chosen),
            name: chosen.name().into(),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some(spoken) = Spoken::all().nth(index) {
                Self::change(|settings| settings.voice_language = spoken.code(), cx);
            }
        });
        let (id, name, description) = VOICE_LANGUAGE;
        let language = row(("row", 6_usize), name, Some(description), theme).child(menu);
        let language = self.marked(language, id, theme, cx);
        let has_model = VoiceModel::of(cx).read(cx).stage == ModelStage::Ready;
        let model = has_model.then(|| {
            let remove = button("remove-voice-model", format!("Remove {}", megabytes(MODEL.size)), theme)
                .on_click(|_, _, cx| VoiceModel::of(cx).update(cx, VoiceModel::remove));
            let description = "Voice search needs it to understand you without sending the sound anywhere.";
            row(("row", 7_usize), "Downloaded file", Some(description), theme).child(remove)
        });
        div().child(heading("Voice search", None, theme)).child(card(theme).child(language).children(model))
    }
}
