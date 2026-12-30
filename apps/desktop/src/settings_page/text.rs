use std::time::Duration;

use ferristube_extension::{Info, Kind, MAX_ENTRY_LENGTH, Options, Value};
use gpui::prelude::*;
use gpui::{App, Context, Div, Subscription, Task, Window, div, px};

use super::field::Field;
use super::{OptionId, SettingsPage};
use crate::settings::Settings;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;

const WIDTH: f32 = 240.0;
// Half a word would be seen by others already.
const PAUSE: Duration = Duration::from_millis(800);

// An option whose value the user types.
pub struct Text {
    info: &'static Info,
    option: &'static str,
    pub field: Field,
    // Keeps what was typed after a pause.
    keep: Option<Task<()>>,
    _edits: Subscription,
}

impl Text {
    pub fn all(info: &'static Info, cx: &mut Context<SettingsPage>) -> Vec<Self> {
        let texts = info.options.iter().filter_map(|option| match option.kind {
            Kind::Text { hint } => Some((option.id, hint)),
            _ => None,
        });
        texts.map(|(option, hint)| Self::new(info, option, hint, cx)).collect()
    }

    fn new(info: &'static Info, option: &'static str, hint: &'static str, cx: &mut Context<SettingsPage>) -> Self {
        let input = cx.new(|cx| TextInput::new(hint, cx));
        let field = Field::new(input, cx);
        let id = (info.id, option);
        let edits = cx.subscribe(&field.input, move |this, _, _: &Edited, cx| {
            let keep = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let _ = this.update(cx, |this, cx| this.keep_text(id, cx));
            });
            if let Some(text) = this.texts.iter_mut().find(|text| text.id() == id) {
                text.keep = Some(keep);
            }
        });
        let text = Self { info, option, field, keep: None, _edits: edits };
        text.refresh(cx);
        text
    }

    fn id(&self) -> OptionId {
        (self.info.id, self.option)
    }

    pub fn extension(&self) -> &'static str {
        self.info.id
    }

    // It can change elsewhere too, when a backup is restored.
    pub fn refresh(&self, cx: &mut App) {
        let options = cx.global::<Settings>().extensions.get(self.info.id).map(|choices| &choices.options);
        let saved = options.map_or("", |options: &Options| options.text(self.info, self.option));
        if self.keep.is_none() && saved != self.field.input.read(cx).text().as_ref() {
            let saved = saved.to_owned();
            self.field.input.update(cx, |input, cx| input.set_text(saved, cx));
        }
    }
}

impl SettingsPage {
    fn text(&self, id: OptionId) -> Option<&Text> {
        self.texts.iter().find(|text| text.id() == id)
    }

    // Whether there was one to focus.
    pub(super) fn focus_text(&self, id: OptionId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.text(id);
        if let Some(text) = text {
            text.field.focus(window, cx);
        }
        text.is_some()
    }

    fn keep_text(&mut self, id: OptionId, cx: &mut Context<Self>) {
        let Some(text) = self.texts.iter_mut().find(|text| text.id() == id) else { return };
        text.keep = None;
        let (info, option) = (text.info, text.option);
        let typed = text.field.input.read(cx).text().chars().take(MAX_ENTRY_LENGTH).collect();
        self.set_option(info, option, Value::Choice(typed), cx);
    }

    pub(super) fn render_text(
        &self,
        id: OptionId,
        is_active: bool,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let field = &self.text(id)?.field;
        let input = div().flex_1().min_w_0().h_full().child(field.input.clone());
        Some(field.view(is_active, theme, window, cx).flex_none().w(px(WIDTH)).px_4().child(input))
    }
}
