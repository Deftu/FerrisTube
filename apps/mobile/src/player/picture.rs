use std::rc::Rc;

use ferristube_backend::saved_playback::{PICTURE, PicturePart};
use ferristube_enhancer::Filters;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use gpui::{App, Context};

use super::{Player, PlayerEvent};
use crate::settings::Settings;
use crate::sheet::{Entry, Menu, Slider};
use crate::tools::hides;

// Brightness and the like, for the video that is open.
#[derive(Default)]
pub struct PictureLook {
    pub filters: Filters,
    // What every video starts with.
    usual: Filters,
}

impl Player {
    // For another video.
    pub(super) fn reset_picture(&mut self, cx: &Context<Self>) {
        let usual = cx.global::<Settings>().playback.picture;
        self.look = PictureLook { filters: usual, usual };
    }

    fn change_picture(&mut self, filters: Filters, cx: &mut Context<Self>) {
        if self.look.filters != filters {
            self.look.filters = filters;
            self.wake(cx);
        }
    }

    fn set_picture_part(&mut self, part: &PicturePart, value: f32, cx: &mut Context<Self>) {
        let mut filters = self.look.filters;
        let (least, most) = part.range;
        *(part.value)(&mut filters) = Filters::round(value).clamp(least, most);
        self.change_picture(filters, cx);
    }

    pub(super) fn picture_entry(&self, cx: &Context<Self>) -> Option<Entry> {
        let is_changed = self.look.filters != Filters::default();
        let entry = Entry::new(Icon::Filters, text::player::PICTURE.get(), Self::act(cx, Self::open_picture));
        let label = if is_changed { text::player::PICTURE_CHANGED } else { text::player::PICTURE_ORIGINAL };
        (!hides(Part::PictureMenu, cx)).then(|| entry.set_to(label.get()))
    }

    fn open_picture(&mut self, cx: &mut Context<Self>) {
        self.controls_until = None;
        cx.notify();
        let sliders = PICTURE.iter().filter(|part| part.id != "sharpness").map(|part| {
            let this = cx.weak_entity();
            let act = move |value: f32, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.set_picture_part(part, value, cx));
            };
            let value = *(part.value)(&mut self.look.filters.clone());
            Slider { name: part.name, range: part.range, value, act: Rc::new(act) }
        });
        let sliders = sliders.collect();
        let reset = Self::act(cx, |this, cx| {
            this.change_picture(Filters::default(), cx);
            this.open_picture(cx);
        });
        let keep = Self::act(cx, |this, cx| {
            let filters = this.look.filters;
            this.look.usual = filters;
            Settings::change(|settings| settings.playback.picture = filters, cx);
            cx.emit(PlayerEvent::Say(text::player::PICTURE_USED_ALWAYS.get().into()));
        });
        let entries = vec![
            Entry::new(Icon::Replay, text::common::RESET.get(), reset),
            Entry::new(Icon::Filters, text::player::PICTURE_USE_ALWAYS.get(), keep),
        ];
        let menu = Menu {
            title: Some(text::player::PICTURE.get().into()),
            sliders,
            entries,
            is_clear: true,
            ..Menu::default()
        };
        cx.emit(PlayerEvent::Menu(menu));
    }
}
