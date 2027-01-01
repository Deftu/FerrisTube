use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::AudioTrack;
use ferristube_ui::captions::{CaptionLook, CaptionRow, Captioned, LookOption};
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, SharedString, Stateful, div, px};

use super::menu::{Menu, choice, go_to, heading, setting_row};
use super::view::PlayerView;
use crate::icons::Icon;
use crate::theme::white;

impl PlayerView {
    // What the main menu says about them.
    pub(super) fn captions_label(&self, cx: &App) -> SharedString {
        self.captions.choice().map_or_else(|| word(Word::CaptionsOff, cx), |choice| choice.name().into())
    }

    pub(super) fn audio_track_label(&self) -> SharedString {
        let current = self.audio_track();
        let track = self.audio_tracks().iter().find(|track| Some(&*track.id) == current);
        track.map(|track| track.name.clone()).unwrap_or_default().into()
    }

    pub(super) fn captions_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let options = link("caption-options", "Options").on_click(cx.listener(go_to(Menu::CaptionOptions)));
        let mut items = vec![
            heading(word_or(Word::Captions, "Subtitles/CC", cx))
                .child(options)
                .on_click(cx.listener(go_to(Menu::Main))),
        ];
        let Some(content) = &self.content else { return items };
        let tracks = &content.player.captions;
        items.extend(Self::caption_rows("captions", self.captions.rows(tracks, self.audio_track()), cx));
        if !self.captions.translations(tracks).is_empty() {
            items.push(
                choice("auto-translate", "Auto-translate".into(), false)
                    .child(div().flex_1())
                    .child(Icon::Forward.view(20.0, white(0.8)))
                    .on_click(cx.listener(go_to(Menu::Translate))),
            );
        }
        items
    }

    fn caption_rows(id: &'static str, rows: Vec<CaptionRow>, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let pick = |(index, row): (usize, CaptionRow)| {
            let CaptionRow { name, choice: wanted, is_chosen } = row;
            choice((id, index), name, is_chosen).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.menu = Some(Menu::Main);
                this.pick_captions(wanted.clone(), cx);
            }))
        };
        rows.into_iter().enumerate().map(pick).collect()
    }

    pub(super) fn translate_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut items = vec![heading("Auto-translate").on_click(cx.listener(go_to(Menu::Captions)))];
        let Some(content) = &self.content else { return items };
        items.extend(Self::caption_rows("translation", self.captions.translations(&content.player.captions), cx));
        items
    }

    pub(super) fn caption_options_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let look = Self::caption_look(cx);
        let mut items = vec![heading("Options").on_click(cx.listener(go_to(Menu::Captions)))];
        items.extend(LookOption::ALL.into_iter().enumerate().map(|(index, option)| {
            setting_row(("caption-option", index))
                .px_3()
                .child(div().flex_1().child(option.name()))
                .child(div().text_size(px(12.0)).text_color(white(0.8)).child(look.chosen(option).1))
                .child(Icon::Forward.view(20.0, white(0.8)))
                .on_click(cx.listener(go_to(Menu::CaptionOption(option))))
        }));
        items.push(setting_row("reset-captions").px_3().child("Reset").on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.change_look(|look| *look = CaptionLook::default(), cx);
        })));
        items
    }

    pub(super) fn caption_option_menu(&self, option: LookOption, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let look = Self::caption_look(cx);
        let more = link("video-override", "Video Override").on_click(cx.listener(go_to(Menu::VideoOverride(option))));
        let mut items = vec![heading(option.name()).child(more).on_click(cx.listener(go_to(Menu::CaptionOptions)))];
        let chosen = look.chosen(option).0;
        items.extend(option.choices().iter().enumerate().map(|(index, &(value, name))| {
            choice(("caption-choice", index), name.into(), value == chosen).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.menu = Some(Menu::CaptionOptions);
                    this.change_look(|look| look.set(option, value), cx);
                },
            ))
        }));
        items
    }

    pub(super) fn video_override_menu(&self, option: LookOption, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let is_fixed = Self::caption_look(cx).is_fixed(option);
        let pick = |id, name: &'static str, fixes: bool| {
            choice(id, name.into(), is_fixed == fixes).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.menu = Some(Menu::CaptionOption(option));
                this.change_look(|look| look.fix(option, fixes), cx);
            }))
        };
        vec![
            heading("Video Override").on_click(cx.listener(go_to(Menu::CaptionOption(option)))),
            div()
                .id("about-override")
                .px_4()
                .py_2()
                .text_size(px(12.0))
                .text_color(white(0.8))
                .child("Allow for a different caption style if specified by the video."),
            pick("override-on", "On", false),
            pick("override-off", "Off", true),
        ]
    }

    pub(super) fn audio_track_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut items = vec![heading(word(Word::AudioTrack, cx)).on_click(cx.listener(go_to(Menu::Main)))];
        let current = self.audio_track();
        let tracks = || self.audio_tracks().iter().enumerate();
        let row = |(index, track): (usize, &AudioTrack)| {
            let id = track.id.clone();
            choice(("audio-track", index), track.name.clone().into(), Some(&*id) == current).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.menu = Some(Menu::Main);
                    this.pick_audio_track(id.clone(), cx);
                    cx.notify();
                },
            ))
        };
        items.extend(tracks().filter(|(_, track)| !track.is_auto_dubbed).map(row));
        if tracks().any(|(_, track)| track.is_auto_dubbed) {
            items.push(div().id("auto-dubbed").px_4().py_2().font_weight(FontWeight::MEDIUM).child("Auto-dubbed"));
        }
        items.extend(tracks().filter(|(_, track)| track.is_auto_dubbed).map(row));
        items
    }
}

fn link(id: &'static str, name: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px_2()
        .py_1()
        .rounded(px(4.0))
        .text_size(px(12.0))
        .underline()
        .cursor_pointer()
        .hover(|style| style.bg(white(0.1)))
        .child(name)
}
