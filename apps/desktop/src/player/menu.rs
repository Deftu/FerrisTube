use ferristube_backend::{Word, word, word_or};
use ferristube_gpui_sys::{SYSTEM, can_stay_on_top};
use ferristube_tidy::Part;
use ferristube_ui::captions::{Captioned, LookOption};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, ScrollHandle, SharedString, Stateful, Window, div, px,
    transparent_black,
};

use super::layout::Layout;
use super::picture::is_offered;
use super::progress::HEIGHT as PROGRESS;
use super::view::PlayerView;
use crate::autoscroll::Scroller;
use crate::extensions::hides;
use crate::icons::Icon;
use crate::on_top::{is_on_top, set_on_top};
use crate::scrollbar::scrollbar;
use crate::settings::Settings;
use crate::theme::white;

const ROW: f32 = 48.0;
// Between a menu and the top of the player.
const MARGIN: f32 = 12.0;
pub const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Main,
    Sleep,
    Speed,
    Quality,
    Captions,
    Translate,
    CaptionOptions,
    CaptionOption(LookOption),
    VideoOverride(LookOption),
    AudioTrack,
    Picture,
    Devices,
    Extensions,
}

impl PlayerView {
    pub(super) fn render_menu(&self, layout: &Layout, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let items = match self.menu? {
            Menu::Main => self.main_menu(window, cx),
            Menu::Sleep => self.sleep_menu(cx),
            Menu::Speed => self.speed_menu(cx),
            Menu::Quality => self.quality_menu(cx),
            Menu::Captions => self.captions_menu(cx),
            Menu::Translate => self.translate_menu(cx),
            Menu::CaptionOptions => self.caption_options_menu(cx),
            Menu::CaptionOption(option) => self.caption_option_menu(option, cx),
            Menu::VideoOverride(option) => self.video_override_menu(option, cx),
            Menu::AudioTrack => self.audio_track_menu(cx),
            Menu::Devices => self.devices_menu(cx),
            Menu::Picture => self.picture_menu(cx),
            Menu::Extensions => self.extensions_menu(cx),
        };
        let is_seen_through = self.picture.is_dragged();
        let list = div()
            .id("settings-list")
            .flex()
            .flex_col()
            .max_h((self.area.height - px(layout.bar + PROGRESS + MARGIN)).min(px(420.0)))
            .overflow_y_scroll()
            .track_scroll(&self.menu_scroll)
            .p_2()
            .children(items);
        let menu = div()
            .id("settings-menu")
            .absolute()
            .right(px(layout.side))
            .bottom(px(layout.bar + PROGRESS))
            .w(px(280.0))
            .when(matches!(self.menu, Some(Menu::Main)), |menu| menu.w_auto().min_w(px(280.0)).max_w(px(340.0)))
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .rounded(px(12.0))
            // Whoever changes the picture wants to see it.
            .when(!is_seen_through, |menu| menu.bg(self.backdrop(0.85)))
            .text_size(px(14.0))
            .child(list)
            .child(scrollbar(&Scroller::Page(self.menu_scroll.clone())));
        Some(self.keep_keys(menu, cx).into_any_element())
    }

    // The controls in a menu can have the focus, but a click doesn't take the player's keys away.
    fn keep_keys<T: InteractiveElement>(&self, menu: T, cx: &Context<Self>) -> T {
        menu.capture_any_mouse_down(cx.listener(|this, _, window, cx| {
            window.prevent_default();
            window.focus(&this.focus, cx);
        }))
    }

    fn main_menu(&self, window: &Window, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut items = Vec::new();
        if self.has_stable_volume() {
            let state = if cx.global::<Settings>().stable_volume { "On" } else { "Off" };
            items.push(setting("stable-volume", Icon::StableVolume, "Stable volume", state.into(), false).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_stable_volume(cx);
                }),
            ));
        }
        if self.has_voice_boost() {
            let state = if cx.global::<Settings>().voice_boost { "On" } else { "Off" };
            items.push(setting("voice-boost", Icon::VolumeHigh, "Voice boost", state.into(), false).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_voice_boost(cx);
                }),
            ));
        }
        if SYSTEM.has_glow {
            let state = if Self::has_ambient_light(cx) { "On" } else { "Off" };
            items.push(setting("ambient-light", Icon::AmbientLight, "Ambient light", state.into(), false).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_ambient_light(cx);
                }),
            ));
        }
        if !self.audio_tracks().is_empty() {
            items.push(
                setting("audio-track", Icon::AudioTrack, word(Word::AudioTrack, cx), self.audio_track_label(), true)
                    .on_click(cx.listener(go_to(Menu::AudioTrack))),
            );
        }
        if self.has_captions() {
            items.push(
                setting(
                    "captions",
                    Icon::Captions,
                    word_or(Word::Captions, "Subtitles/CC", cx),
                    self.captions_label(cx),
                    true,
                )
                .on_click(cx.listener(go_to(Menu::Captions))),
            );
        }
        items.push(
            setting("sleep", Icon::SleepTimer, "Sleep timer", self.sleep_label(), true)
                .on_click(cx.listener(go_to(Menu::Sleep))),
        );
        if self.has_progress_bar() {
            items.push(
                setting("speed", Icon::Speed, word(Word::Speed, cx), speed_label(self.speed), true)
                    .on_click(cx.listener(go_to(Menu::Speed))),
            );
        }
        items.push(
            setting("quality", Icon::Quality, "Quality", self.quality_label(), true)
                .on_click(cx.listener(go_to(Menu::Quality))),
        );
        if is_offered(cx) {
            items.push(
                setting("picture", Icon::Filters, "Picture", self.picture_label(), true)
                    .on_click(cx.listener(go_to(Menu::Picture))),
            );
        }
        if can_stay_on_top(window) && !hides(Part::OnTopSwitch, cx) {
            let is_on = is_on_top(cx);
            let state = if is_on { "On" } else { "Off" };
            items.push(setting("on-top", Icon::Pin, "Keep window on top", state.into(), false).on_click(cx.listener(
                move |_, _, window, cx| {
                    cx.stop_propagation();
                    set_on_top(!is_on, window, cx);
                },
            )));
        }
        items
    }

    fn quality_label(&self) -> SharedString {
        let Some(content) = &self.content else { return SharedString::default() };
        match &content.qualities.wanted().choice {
            Some(label) => label.clone().into(),
            None => format!("Auto ({})", content.qualities.shown.format.label).into(),
        }
    }

    fn quality_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut items = vec![heading("Quality").on_click(cx.listener(go_to(Menu::Main)))];
        let Some(content) = &self.content else { return items };
        let current = &content.qualities.wanted().choice;
        let labels = content.qualities.offered.iter().map(|format| Some(format.label.clone())).chain([None]);
        items.extend(labels.enumerate().map(|(index, label)| {
            let text = label.clone().map_or("Auto".into(), SharedString::from);
            choice(("quality", index), text, *current == label).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_quality(label.clone(), cx);
                this.menu = None;
            }))
        }));
        items
    }
}

pub(super) fn go_to(menu: Menu) -> impl Fn(&mut PlayerView, &ClickEvent, &mut Window, &mut Context<PlayerView>) {
    move |player, _, _, cx| {
        cx.stop_propagation();
        player.menu = Some(menu);
        player.is_speed_dragged = false;
        player.picture.let_go();
        // Another list starts at its top.
        player.menu_scroll = ScrollHandle::new();
        cx.notify();
    }
}

pub fn speed_label(speed: f64) -> SharedString {
    if speed == 1.0 { "Normal".into() } else { speed.to_string().into() }
}

pub fn row(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).flex().flex_none().items_center().gap_3().cursor_pointer().hover(|style| style.bg(white(0.1)))
}

pub(super) fn setting_row(id: impl Into<ElementId>) -> Stateful<Div> {
    row(id)
        .tab_index(0)
        .h(px(ROW))
        .px(px(6.0))
        .rounded(px(8.0))
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|style| style.border_color(white(1.0)))
}

fn setting(
    id: &'static str,
    icon: Icon,
    name: impl Into<SharedString>,
    value: SharedString,
    opens: bool,
) -> Stateful<Div> {
    setting_row(id)
        .child(icon.view(24.0, white(1.0)))
        .child(div().flex_auto().whitespace_nowrap().child(name.into()))
        .child(div().min_w_0().truncate().text_size(px(12.0)).text_color(white(0.8)).child(value))
        .when(opens, |row| row.child(Icon::Forward.view(20.0, white(0.8))))
}

pub(super) fn heading(name: impl Into<SharedString>) -> Stateful<Div> {
    setting_row("back").child(Icon::Back.view(24.0, white(1.0))).child(div().flex_1().child(name.into()))
}

pub(super) fn choice(id: impl Into<ElementId>, name: SharedString, is_chosen: bool) -> Stateful<Div> {
    let mark = if is_chosen {
        Icon::Check.view(20.0, white(1.0)).into_any_element()
    } else {
        div().flex_none().w(px(20.0)).into_any_element()
    };
    setting_row(id).child(mark).child(div().min_w_0().truncate().child(name))
}
