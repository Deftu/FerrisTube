use ferristube_backend::{Word, word};
use ferristube_gpui_sys::SYSTEM;
use ferristube_innertube::{AudioTrack, DismissalKind};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, ElementId, Pixels, Point, ScrollHandle, SharedString, Stateful, Window, anchored,
    deferred, div, px,
};

use super::mode::{EXIT_MODE, MODE};
use super::panel::Panel;
use super::short_view::{ShortEvent, ShortView};
use crate::devices::Devices;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::player::{CaptionLook, CaptionRow, Captioned, LookOption, SPEEDS, Zoom, speed_label};
use crate::popover::{Origin, card, popover};
use crate::settings::Settings;
use crate::theme::Theme;

const MARGIN: f32 = 8.0;

pub struct Menu {
    at: Point<Pixels>,
    list: List,
    scroll: ScrollHandle,
    pub presence: Presence,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Main,
    Speeds,
    Captions,
    Translations,
    Looks,
    Look(LookOption),
    AudioTracks,
}

impl ShortView {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let scroll = ScrollHandle::new();
        self.menu = Some(Menu { at, list: List::Main, scroll, presence: Presence::opening() });
        cx.notify();
    }

    fn show_list(&mut self, list: List, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.menu {
            menu.list = list;
            // Another list starts at its top.
            menu.scroll = ScrollHandle::new();
        }
        cx.notify();
    }

    pub(super) fn save(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.is_signed_in() {
            cx.emit(ShortEvent::Save(at));
        } else {
            self.tell("Sign in to save Shorts to a playlist.", cx);
        }
    }

    // A row that leads to another list, or back.
    fn door(&self, id: &'static str, icon: Icon, label: SharedString, to: List, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let row = row(id, icon, label, theme).on_click(cx.listener(move |this, _, _, cx| this.show_list(to, cx)));
        let opens = icon != Icon::Back;
        row.when(opens, |row| row.child(div().flex_1()).child(Icon::Forward.view(20.0, theme.text_secondary)))
    }

    fn main_rows(&self, window: &Window, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let theme = cx.global::<Theme>();
        let about =
            row("about", Icon::Info, word(Word::AboutShort, cx), theme).on_click(cx.listener(|this, _, _, cx| {
                this.close_menu(cx);
                cx.emit(ShortEvent::Toggle(Panel::Description));
            }));
        // The next Short peeks in with its buttons, but has neither yet.
        let captions = (self.shows_captions() && self.has_captions()).then(|| {
            let now = self.captions.choice().map_or_else(|| word(Word::CaptionsOff, cx), |choice| choice.name().into());
            self.door(
                "captions",
                Icon::Captions,
                format!("{}: {now}", word(Word::Captions, cx)).into(),
                List::Captions,
                cx,
            )
        });
        let audio = (self.shows_captions() && !self.audio_tracks().is_empty()).then(|| {
            let name = format!("{}: {}", word(Word::AudioTrack, cx), self.audio_track_name());
            self.door("audio-track", Icon::AudioTrack, name.into(), List::AudioTracks, cx)
        });
        let speed = format!("{}: {}", word(Word::Speed, cx), speed_label(self.speed(cx)));
        let speed = self.door("speeds", Icon::Speed, speed.into(), List::Speeds, cx);
        let full_screen = row("full-screen", Icon::Fullscreen, word(Word::FullScreen, cx), theme).on_click(
            cx.listener(|this, _, window, cx| {
                this.close_menu(cx);
                Zoom::toggle(window, cx);
            }),
        );
        let mode = (SYSTEM.reshapes_windows && !window.is_fullscreen()).then(|| {
            let name = if self.frame.is_edge_to_edge { EXIT_MODE } else { MODE };
            row("mode", Icon::ShortsMode, name.into(), theme).on_click(cx.listener(|this, _, window, cx| {
                this.close_menu(cx);
                cx.emit(ShortEvent::Mode(window.window_handle()));
            }))
        });
        let dismissals = self.about.iter().flat_map(|about| &about.dismissals).filter(|_| self.is_signed_in());
        let dismissals = dismissals.map(|dismissal| {
            let (kind, label) = (dismissal.kind, dismissal.label.clone());
            let (id, icon) = match kind {
                DismissalKind::Video => ("not-interested", Icon::NotInterested),
                DismissalKind::Channel => ("dont-recommend", Icon::DontRecommend),
            };
            row(id, icon, label.into(), theme).on_click(cx.listener(move |this, _, _, cx| {
                this.close_menu(cx);
                this.dismiss(kind, cx);
            }))
        });
        let report = self.about.as_ref().and_then(|about| about.report.clone()).map(|label| {
            row("report", Icon::ReportHistory, label.clone(), theme)
                .aria_label(format!("{label} (opens in browser)"))
                .child(div().flex_1())
                .child(Icon::External.view(16.0, theme.text_secondary))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_menu(cx);
                    this.report(cx);
                }))
        });
        let list = Devices::of(cx).read(cx);
        // Any TV that is known, because there is no other way to connect it here.
        let devices =
            list.rows(cx).into_iter().filter(|device| device.is_connected && device.can_play).chain(list.tv_rows(cx));
        let devices = devices.enumerate().map(|(index, device)| {
            entry(("device", index), theme)
                .child(Icon::Devices.view(24.0, theme.text))
                .child(format!("Play on {}", device.name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_menu(cx);
                    Devices::of(cx).update(cx, |devices, cx| devices.hand_over(device.id, cx));
                }))
        });
        let rows = [about].into_iter().chain(captions).chain(audio).chain([speed, full_screen]).chain(mode);
        rows.chain(dismissals).chain(report).chain(devices).collect()
    }

    fn speed_rows(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let speed = self.speed(cx);
        let row = |(index, choice)| {
            pick(("speed", index), speed_label(choice), choice == speed, cx.global::<Theme>()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.player.update(cx, |player, cx| player.set_speed(choice, cx));
                    this.close_menu(cx);
                },
            ))
        };
        let back = self.door("back", Icon::Back, word(Word::Speed, cx), List::Main, cx);
        [back].into_iter().chain(SPEEDS.into_iter().enumerate().map(row)).collect()
    }

    fn caption_rows(&self, id: &'static str, rows: Vec<CaptionRow>, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let row = |(index, CaptionRow { name, choice, is_chosen })| {
            pick((id, index), name, is_chosen, cx.global::<Theme>()).on_click(cx.listener(move |this, _, _, cx| {
                this.pick_captions(choice.clone(), cx);
                this.close_menu(cx);
            }))
        };
        rows.into_iter().enumerate().map(row).collect()
    }

    fn captions_rows(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut rows = vec![self.door("back", Icon::Back, word(Word::Captions, cx), List::Main, cx)];
        let Some((player, audio)) = self.captioned() else { return rows };
        rows.extend(self.caption_rows("caption-track", self.captions.rows(&player.captions, audio), cx));
        if !self.captions.translations(&player.captions).is_empty() {
            rows.push(self.door("translate", Icon::Translate, "Auto-translate".into(), List::Translations, cx));
        }
        rows.push(self.door("looks", Icon::SettingsOutline, "Options".into(), List::Looks, cx));
        rows
    }

    fn translation_rows(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut rows = vec![self.door("back", Icon::Back, "Auto-translate".into(), List::Captions, cx)];
        if let Some((player, _)) = self.captioned() {
            rows.extend(self.caption_rows("translation", self.captions.translations(&player.captions), cx));
        }
        rows
    }

    fn look_rows(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let (theme, look) = (cx.global::<Theme>(), &cx.global::<Settings>().captions.look);
        let mut rows = vec![self.door("back", Icon::Back, "Options".into(), List::Captions, cx)];
        rows.extend(LookOption::ALL.into_iter().enumerate().map(|(index, option)| {
            entry(("look", index), theme)
                .child(div().flex_1().child(option.name()))
                .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(look.chosen(option).1))
                .child(Icon::Forward.view(20.0, theme.text_secondary))
                .on_click(cx.listener(move |this, _, _, cx| this.show_list(List::Look(option), cx)))
        }));
        rows.push(entry("reset-looks", theme).child("Reset").on_click(cx.listener(|this, _, _, cx| {
            this.change_look(|look| *look = CaptionLook::default(), cx);
        })));
        rows
    }

    fn look_choices(&self, option: LookOption, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let chosen = cx.global::<Settings>().captions.look.chosen(option).0;
        let row = |(index, &(value, name)): (usize, &(u32, &'static str))| {
            pick(("look-choice", index), name.into(), value == chosen, cx.global::<Theme>()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.change_look(|look| look.set(option, value), cx);
                    this.show_list(List::Looks, cx);
                },
            ))
        };
        let back = self.door("back", Icon::Back, option.name().into(), List::Looks, cx);
        [back].into_iter().chain(option.choices().iter().enumerate().map(row)).collect()
    }

    fn audio_rows(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let current = self.audio_track();
        let row = |(index, track): (usize, &AudioTrack)| {
            let (id, is_chosen) = (track.id.clone(), Some(&*track.id) == current);
            pick(("audio", index), track.name.clone().into(), is_chosen, cx.global::<Theme>()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.pick_audio_track(id.clone(), cx);
                    this.close_menu(cx);
                },
            ))
        };
        let back = self.door("back", Icon::Back, word(Word::AudioTrack, cx), List::Main, cx);
        [back].into_iter().chain(self.audio_tracks().iter().enumerate().map(row)).collect()
    }

    pub(super) fn render_menu(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let look = menu.presence.look(cx)?;
        let theme = cx.global::<Theme>();
        let rows = match menu.list {
            List::Main => self.main_rows(window, cx),
            List::Speeds => self.speed_rows(cx),
            List::Captions => self.captions_rows(cx),
            List::Translations => self.translation_rows(cx),
            List::Looks => self.look_rows(cx),
            List::Look(option) => self.look_choices(option, cx),
            List::AudioTracks => self.audio_rows(cx),
        };
        let content = div()
            .id("short-menu")
            .occlude()
            .min_w(px(220.0))
            .max_w(px(360.0))
            .max_h(window.viewport_size().height - px(2.0 * MARGIN))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .py_2()
            .text_size(px(14.0))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.close_menu(cx);
            }))
            .children(rows);
        let card = card(theme);
        let content = popover(look, Origin::Mouse(menu.at), card, content);
        Some(
            deferred(anchored().position(menu.at).snap_to_window_with_margin(px(MARGIN)).child(content))
                .into_any_element(),
        )
    }
}

fn entry(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let (hover, pressed) = (theme.chip, theme.chip_hover);
    div()
        .id(id)
        .tab_index(0)
        .h(px(40.0))
        .px_4()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
}

fn row(id: &'static str, icon: Icon, label: SharedString, theme: &Theme) -> Stateful<Div> {
    entry(id, theme).child(icon.view(24.0, theme.text)).child(div().min_w_0().truncate().child(label))
}

fn pick(id: impl Into<ElementId>, label: SharedString, is_chosen: bool, theme: &Theme) -> Stateful<Div> {
    let mark = if is_chosen {
        Icon::Check.view(24.0, theme.text).into_any_element()
    } else {
        div().flex_none().size(px(24.0)).into_any_element()
    };
    entry(id, theme).child(mark).child(div().min_w_0().truncate().child(label))
}
