use ferristube_backend::{Word, word};
use ferristube_extension::Info;
use gpui::prelude::*;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Window, div};

use super::buttons::{button, submit};
use super::field::Field;
use super::rows::{row, small};
use super::{OptionId, SettingsPage};
use crate::form::link;
use crate::secrets::Secrets;
use crate::text_input::TextInput;
use crate::theme::Theme;

// An option whose value the app keeps to itself.
pub struct Secret {
    id: OptionId,
    pub field: Field,
    change: FocusHandle,
    is_changing: bool,
}

impl Secret {
    pub fn extension(&self) -> &'static str {
        self.id.0
    }

    pub fn new(id: OptionId, cx: &mut Context<SettingsPage>) -> Self {
        let input = cx.new(|cx| TextInput::hidden("Paste your key", cx));
        let field = Field::new(input, cx);
        cx.observe(&field.input, |_, _, cx| cx.notify()).detach();
        Self { id, field, change: cx.focus_handle().tab_index(0).tab_stop(true), is_changing: false }
    }
}

// What an option shows, whatever its kind.
pub struct SecretRow {
    pub info: &'static Info,
    pub id: &'static str,
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub link: (&'static str, &'static str),
    pub is_active: bool,
}

impl SettingsPage {
    fn secret(&self, id: OptionId) -> Option<&Secret> {
        self.secrets.iter().find(|secret| secret.id == id)
    }

    // Whether there was one to focus.
    pub(super) fn focus_secret(&self, id: OptionId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(secret) = self.secret(id) else { return false };
        if secret.is_changing || !cx.global::<Secrets>().is_set(id.0, id.1) {
            secret.field.focus(window, cx);
        } else {
            window.focus(&secret.change, cx);
        }
        true
    }

    fn change_secret(&mut self, id: OptionId, is_changing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(secret) = self.secrets.iter_mut().find(|secret| secret.id == id) else { return };
        secret.is_changing = is_changing;
        secret.field.clear(cx);
        self.focus_secret(id, window, cx);
        cx.notify();
    }

    fn save_secret(&mut self, id: OptionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(secret) = self.secret(id).filter(|secret| secret.field.has_text(cx)) else { return };
        let text = secret.field.input.read(cx).text().to_string();
        Secrets::save(id.0, id.1, text, cx);
        self.change_secret(id, false, window, cx);
    }

    fn remove_secret(&mut self, id: OptionId, window: &mut Window, cx: &mut Context<Self>) {
        Secrets::remove(id.0, id.1, cx);
        self.change_secret(id, false, window, cx);
    }

    pub(super) fn render_secret(
        &self,
        shown: SecretRow,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let SecretRow { info, id: option, name, description, link: (site, url), is_active } = shown;
        let id = (info.id, option);
        let secret = self.secret(id)?;
        let secrets = cx.global::<Secrets>();
        let is_set = secrets.is_set(info.id, option);
        let has_field = !is_set || secret.is_changing;

        let head = row((option, 1_usize), name, description, theme);
        let head = if has_field {
            head.child(link((option, 2_usize), site, url, theme).tab_stop(is_active))
        } else {
            head.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(div().pr_2().text_color(theme.text_secondary).child("Key saved"))
                    .child(
                        button((option, 3_usize), "Change", theme)
                            .track_focus(&secret.change.clone().tab_stop(is_active))
                            .on_click(cx.listener(move |this, _, window, cx| this.change_secret(id, true, window, cx))),
                    )
                    .child(
                        button((option, 4_usize), "Remove", theme)
                            .tab_stop(is_active)
                            .on_click(cx.listener(move |this, _, window, cx| this.remove_secret(id, window, cx))),
                    ),
            )
        };
        let field = has_field.then(|| self.render_field(secret, option, is_set, is_active, theme, window, cx));
        let problem = secrets.problem(info.id, option);
        let row = div()
            .relative()
            .child(head)
            .children(field)
            .children(problem.map(|problem| small(problem, theme).px_4().pb_3().text_color(theme.text)));
        Some(self.marked(row, option, theme, cx))
    }

    #[expect(clippy::too_many_arguments, reason = "everything about one secret, for one caller")]
    fn render_field(
        &self,
        secret: &Secret,
        option: &'static str,
        is_set: bool,
        is_active: bool,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let id = secret.id;
        let can_save = secret.field.has_text(cx);
        let input = div().flex_1().min_w_0().h_full().child(secret.field.input.clone());
        let save = submit((option, 5_usize), "Save", can_save, is_active, theme);
        let save = if can_save {
            save.on_click(cx.listener(move |this, _, window, cx| this.save_secret(id, window, cx)))
        } else {
            save
        };
        div()
            .px_4()
            .pb_3()
            .flex()
            .items_center()
            .gap_2()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let is_typing = this.secret(id).is_some_and(|secret| secret.field.is_focused(window, cx));
                if event.keystroke.modifiers.modified() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "enter" if is_typing => this.save_secret(id, window, cx),
                    "escape" if is_set => this.change_secret(id, false, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(secret.field.view(is_active, theme, window, cx).flex_1().px_4().child(input))
            .child(save)
            .when(is_set, |field| {
                field.child(
                    button((option, 6_usize), word(Word::Cancel, cx), theme)
                        .tab_stop(is_active)
                        .on_click(cx.listener(move |this, _, window, cx| this.change_secret(id, false, window, cx))),
                )
            })
    }
}
