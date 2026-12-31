use gpui::prelude::*;
use gpui::{Context, Div, Stateful, div, img, px};

use super::OpenExtensionCards;
use crate::icons::Icon;
use crate::player::controls::control;
use crate::player::layout::Layout;
use crate::player::menu::{Menu, setting_row};
use crate::player::view::{PlayerEvent, PlayerView};
use crate::shortcuts::Shortcut;
use crate::theme::white;
use crate::user_extensions::{CardPlace, UserExtensions};

impl PlayerView {
    // Nobody without extensions ever sees it.
    pub(in crate::player) fn render_extensions_button(
        &self,
        layout: &Layout,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let is_there = !self.is_ad() && UserExtensions::get(cx).has_anything();
        is_there.then(|| {
            control("extensions", ("Extensions", Shortcut::Extensions), layout.button, layout)
                .child(
                    Icon::Extension.view(layout.icon, white(if UserExtensions::is_on_video(cx) { 1.0 } else { 0.5 })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu = (this.menu != Some(Menu::Extensions)).then_some(Menu::Extensions);
                    cx.notify();
                }))
        })
    }

    pub(in crate::player) fn extensions_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let extensions = UserExtensions::get(cx);
        let value = |text: &'static str| {
            div().flex_none().text_size(px(12.0)).text_color(white(0.8)).child(text).into_any_element()
        };
        let state = if UserExtensions::is_on_video(cx) { "On" } else { "Off" };
        let mut items = vec![
            setting_row("extensions-on-video")
                .child(Icon::Extension.view(24.0, white(1.0)))
                .child(div().flex_1().min_w_0().truncate().child("Show on the video"))
                .child(value(state))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    UserExtensions::of(cx).update(cx, UserExtensions::toggle_on_video);
                })),
        ];
        // The page only has buttons over the video in full screen.
        if self.cover.has_buttons && extensions.has_beside(cx) {
            items.push(
                setting_row("extensions-beside")
                    .child(Icon::ListView.view(24.0, white(1.0)))
                    .child(div().flex_1().min_w_0().truncate().child("Open the other cards"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.menu = None;
                        cx.emit(OpenExtensionCards);
                        cx.notify();
                    })),
            );
        }
        let shown = extensions.all().iter().filter(|extension| extension.has_anything()).enumerate();
        items.extend(shown.map(|(index, extension)| {
            let place = extension.place(cx);
            let has_cards = !extension.shows.cards.is_empty();
            let hides_spots = UserExtensions::preference(&extension.id, cx).hides_spots;
            let is_hidden = if has_cards { place == CardPlace::Hidden } else { hides_spots };
            let is_in = |place| extension.cards_in(place, cx).next().is_some();
            let name = match place {
                _ if is_hidden => "Hidden",
                _ if !has_cards => CardPlace::Video.name(),
                _ if is_in(CardPlace::Video) && is_in(CardPlace::Beside) => "On and beside the video",
                _ if is_in(CardPlace::Beside) => CardPlace::Beside.name(),
                _ => CardPlace::Video.name(),
            };
            let id = extension.id.clone();
            setting_row(("extension", index))
                .child(img(extension.icon.clone()).flex_none().size(px(24.0)).rounded(px(4.0)))
                .child(div().flex_1().min_w_0().truncate().child(extension.name.clone()))
                .child(value(name))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    UserExtensions::of(cx).update(cx, |extensions, cx| {
                        extensions.prefer(
                            &id,
                            |preference| {
                                preference.hides_spots = !is_hidden;
                                preference.place = if is_hidden { None } else { Some(CardPlace::Hidden) };
                            },
                            cx,
                        );
                    });
                }))
        }));
        items
    }

    pub(in crate::player) fn toggle_extensions_by_key(&mut self, cx: &mut Context<Self>) {
        if !UserExtensions::get(cx).has_anything() {
            return cx.emit(PlayerEvent::Notice("No extension shows anything right now.".into()));
        }
        UserExtensions::of(cx).update(cx, UserExtensions::toggle_on_video);
        let label = if UserExtensions::is_on_video(cx) { "Extensions on" } else { "Extensions off" };
        self.feedback.show(Icon::Extension, Some(label.into()));
    }
}
