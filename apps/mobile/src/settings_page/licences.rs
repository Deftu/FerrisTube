use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::Backend;
use ferristube_phone_sys::{licence, licences};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, Context, ListAlignment, ListState, Pixels, SharedString, Task, div, list, px};
use tokio::task::spawn_blocking;

use super::rows::{SIDE, leads, row};
use super::{Place, SettingsPage};

const OVERDRAW: f32 = 400.0;
// The list of all libraries is so long that only what shows of it can be laid out.
const LINES: usize = 12;
const OWN: &str = "FerrisTube is free software. YouTube and Google have no part in it.";

// What other people's work in the app may be used under.
pub struct Licences {
    names: Rc<[SharedString]>,
    text: Rc<[SharedString]>,
    list: ListState,
    load: Option<Task<()>>,
}

impl Default for Licences {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        Self { names: Rc::default(), text: Rc::default(), list, load: None }
    }
}

impl Licences {
    pub fn show(&mut self, text: &str) {
        let lines: Vec<_> = text.lines().collect();
        self.text = lines.chunks(LINES).map(|part| part.join("\n").into()).collect();
        self.list.reset(self.text.len());
    }
}

impl SettingsPage {
    pub(super) fn open_licences(&mut self, cx: &mut Context<Self>) {
        self.open(Place::Licences, cx);
        if !self.licences.names.is_empty() {
            return;
        }
        let names = cx.global::<Backend>().run(async { Ok(spawn_blocking(licences).await?) });
        self.licences.load = Some(cx.spawn(async move |this, cx| {
            let names: Result<Vec<String>> = names.await;
            let _ = this.update(cx, |this, cx| {
                this.licences.names = names.unwrap_or_default().into_iter().map(SharedString::from).collect();
                cx.notify();
            });
        }));
    }

    fn open_licence(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.open(Place::Licence, cx);
        self.licences.show("");
        let text = cx.global::<Backend>().run(async move { spawn_blocking(move || licence(&name)).await? });
        self.licences.load = Some(cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                let text = text.inspect_err(|error| log::warn!("a licence wasn't read: {error:#}")).unwrap_or_default();
                this.licences.show(&text);
                cx.notify();
            });
        }));
    }

    pub(super) fn render_licences(&self, theme: &Theme, cx: &Context<Self>) -> gpui::Div {
        let names = self.licences.names.iter().enumerate().map(|(index, name)| {
            let shown = name.rsplit_once('.').map_or_else(|| name.clone(), |(name, _)| name.to_owned().into());
            let name = name.clone();
            leads(row(("licence", index), shown, None, theme), theme)
                .on_click(cx.listener(move |this, _, _, cx| this.open_licence(name.clone(), cx)))
        });
        let own = div().px(px(SIDE)).py_2().text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary);
        div().child(own.child(OWN)).children(names.collect::<Vec<_>>())
    }

    pub(super) fn render_licence(&self, bar: Pixels, side: Pixels, theme: &Theme) -> AnyElement {
        let (text, color) = (self.licences.text.clone(), theme.text_secondary);
        let part = move |index: usize| {
            div()
                .w_full()
                .px(px(SIDE))
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(color)
                .children(text.get(index).cloned())
                .into_any_element()
        };
        list(self.licences.list.clone(), move |index, _, _| part(index)).size_full().px(side).pb(bar).into_any_element()
    }
}
