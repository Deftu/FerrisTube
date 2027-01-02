use ferristube_text::{self as text, Text};
use ferristube_ui::captions::{CaptionLook, Captioned, LookOption};
use gpui::Context;

use super::{Player, PlayerEvent};
use crate::settings::Settings;
use crate::sheet::{Entry, Menu};

// The website has more of them than anybody changes on a phone. Those stay as they are.
pub const LOOKS: [(LookOption, Text); 6] = [
    (LookOption::Size, text::player::CAPTION_SIZE),
    (LookOption::Font, text::player::CAPTION_FONT),
    (LookOption::Color, text::player::CAPTION_COLOR),
    (LookOption::Background, text::player::CAPTION_BACKGROUND),
    (LookOption::BackgroundOpacity, text::player::CAPTION_OPACITY),
    (LookOption::Edge, text::player::CAPTION_EDGES),
];

impl Player {
    // The captions stay in sight, with a sample of the new look.
    pub(super) fn open_caption_looks(&mut self, cx: &mut Context<Self>) {
        self.controls_until = None;
        cx.notify();
        let look = &cx.global::<Settings>().captions.look;
        let mut entries: Vec<_> = LOOKS
            .iter()
            .map(|(option, name)| {
                let open = Self::act(cx, move |this, cx| this.open_caption_look(*option, *name, cx));
                Entry::choice(name.get(), false, open).set_to(look.chosen(*option).1)
            })
            .collect();
        let reset = Self::act(cx, |this, cx| {
            this.change_look(|look| *look = CaptionLook::default(), cx);
            this.open_caption_looks(cx);
        });
        entries.push(Entry::choice(text::common::RESET.get(), false, reset));
        self.show_clear_menu(text::player::CAPTION_STYLE.get(), entries, cx);
    }

    fn open_caption_look(&mut self, option: LookOption, name: Text, cx: &mut Context<Self>) {
        let chosen = cx.global::<Settings>().captions.look.chosen(option).0;
        let entries = option.choices().iter().map(|&(value, name)| {
            let pick = Self::act(cx, move |this, cx| {
                this.change_look(|look| look.set(option, value), cx);
                this.open_caption_looks(cx);
            });
            Entry::choice(name, value == chosen, pick)
        });
        let entries = entries.collect();
        self.show_clear_menu(name.get(), entries, cx);
    }

    fn show_clear_menu(&self, title: &'static str, entries: Vec<Entry>, cx: &mut Context<Self>) {
        let menu = Menu { title: Some(title.into()), entries, is_clear: true, ..Menu::default() };
        cx.emit(PlayerEvent::Menu(menu));
    }
}
