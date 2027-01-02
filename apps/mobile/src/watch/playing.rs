use std::ops::Range;
use std::rc::Rc;

use ferristube_backend::{Word, word, word_or};
use ferristube_links_sys::{CAN_SHARE, share};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, px,
    uniform_list,
};

use super::course::{Course, Repeat};
use super::{Watch, WatchEvent};
use crate::account::Deed;
use crate::destination::Destination;
use crate::letters::{are_large, grown_row};
use crate::press::Touchable;
use crate::rating::keep_playlist;
use crate::sheet::{Entry, Menu};
use crate::video::Video;
use crate::video_row::{ASPECT, thumbnail};

// All guessed.
const PICTURE: f32 = 112.0;
const ABOVE: f32 = 6.0;
pub const ROW: f32 = PICTURE / ASPECT + 2.0 * ABOVE;
const SIDE: f32 = 12.0;
const RADIUS: f32 = 8.0;
const BUTTON: f32 = 44.0;
const BAR: f32 = 48.0;

// The list of the playlist or mix, below the video.
impl Watch {
    fn turn_loop(&mut self, cx: &mut Context<Self>) {
        let Some(course) = &mut self.course else { return };
        let (repeat, text) = match course.repeat {
            Repeat::Off => (Repeat::Playlist, text::playlist::LOOP_ALL),
            Repeat::Playlist => (Repeat::Video, text::playlist::LOOP_ONE),
            Repeat::Video => (Repeat::Off, text::playlist::LOOP_OFF),
        };
        course.repeat = repeat;
        course.arrange();
        cx.emit(WatchEvent::Say(text.get().into()));
        cx.notify();
    }

    fn turn_shuffle(&mut self, cx: &mut Context<Self>) {
        let Some(course) = &mut self.course else { return };
        course.is_shuffled = !course.is_shuffled;
        course.arrange();
        let is_on = course.is_shuffled;
        cx.emit(WatchEvent::Say(word(if is_on { Word::ShuffleIsOn } else { Word::ShuffleIsOff }, cx)));
        cx.notify();
    }

    fn save_course(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return cx.emit(WatchEvent::Needs(Deed::SavePlaylist));
        };
        let Some(course) = &mut self.course else { return };
        let Some(is_saved) = course.is_saved else { return };
        course.is_saved = Some(!is_saved);
        let clicks = course.saves.clone();
        let sent = keep_playlist(&clicks, &self.backend, who, course.id.clone(), !is_saved, cx);
        cx.spawn(async move |this, cx| {
            let Some(kept) = sent.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(course) = this.course.as_mut().filter(|course| course.saves.is(&clicks)) {
                    course.is_saved = Some(kept.value);
                }
                cx.emit(WatchEvent::Say(kept.words));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn play_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(course) = &mut self.course else { return };
        let Some(video) = course.at(row).filter(|_| course.current != Some(row)) else { return };
        if video.is_unavailable {
            return cx.emit(WatchEvent::Say(text::watch::VIDEO_UNAVAILABLE.get().into()));
        }
        // The list stays open.
        if self.video.as_ref().is_some_and(|open| open.id == video.id) {
            course.move_to(row);
            cx.emit(WatchEvent::Seek(0.0));
            return cx.notify();
        }
        // Of several rows with the same video, this is the one.
        course.move_to(row);
        cx.emit(WatchEvent::Open { video, start: 0.0 });
    }

    fn offer_course(&mut self, cx: &mut Context<Self>) {
        let Some(course) = &self.course else { return };
        let mut entries = Vec::with_capacity(4);
        let go = |icon, name: &'static str, to: Destination| {
            let this = cx.weak_entity();
            let act = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.go_to(to.clone(), cx));
            };
            Entry::new(icon, name, Rc::new(act))
        };
        if !course.is_mix() {
            entries.push(go(Icon::Playlist, text::playlist::GO_TO.get(), Destination::Playlist(course.id.clone())));
        }
        if let Some(id) = &course.owner_id {
            entries.push(go(Icon::Account, text::watch::GO_TO_CHANNEL.get(), Destination::channel(id.to_string())));
        }
        if let Some(address) = course.address() {
            if CAN_SHARE {
                let (this, title, address) = (cx.weak_entity(), course.title(), address.clone());
                let act = move |_: &mut Window, cx: &mut App| {
                    if let Err(error) = share(Some(&title), &address) {
                        log::warn!("sharing: {error:#}");
                        let _ = this
                            .update(cx, |_, cx| cx.emit(WatchEvent::Say(text::playlist::SHARE_FAILED.get().into())));
                    }
                };
                entries.push(Entry::new(Icon::Share, word(Word::Share, cx), Rc::new(act)));
            }
            let this = cx.weak_entity();
            let copy = move |_: &mut Window, cx: &mut App| {
                cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
                let _ = this.update(cx, |_, cx| cx.emit(WatchEvent::Say(text::common::LINK_COPIED.get().into())));
            };
            entries.push(Entry::new(Icon::Copy, text::common::COPY_LINK.get(), Rc::new(copy)));
        }
        cx.emit(WatchEvent::Menu(Menu { title: Some(course.title()), entries, ..Menu::default() }));
    }

    pub(super) fn render_playing(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = cx.processor(|this, range: Range<usize>, _, cx: &mut Context<Self>| {
            let course = this.course.as_ref();
            let rows = range.filter_map(|index| {
                let course = course?;
                let is_current = course.current == Some(index);
                Some(render_row(index, course.rows.get(index)?, is_current, cx))
            });
            rows.collect::<Vec<_>>()
        });
        let Some(course) = &self.course else { return div().into_any_element() };
        let theme = cx.global::<Theme>();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(render_bar(course, theme, cx))
            .child(
                uniform_list("playing", course.rows.len(), rows)
                    .track_scroll(&course.scroll)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .pb(window.insets().safe_area.bottom),
            )
            .into_any_element()
    }
}

fn render_bar(course: &Course, theme: &Theme, cx: &Context<Watch>) -> Div {
    let place = (!course.is_mix()).then(|| div().flex_none().child(course.place.clone()));
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .gap_2()
        .text_size(px(12.0))
        .line_height(px(16.0))
        .text_color(theme.text_secondary)
        .children(course.owner.clone().map(|owner| div().min_w_0().truncate().child(owner)))
        .children(place);
    let (icon, is_on, next) = match course.repeat {
        Repeat::Off => (Icon::Loop, false, Word::LoopPlaylist),
        Repeat::Playlist => (Icon::Loop, true, Word::LoopVideo),
        Repeat::Video => (Icon::LoopOne, true, Word::LoopOff),
    };
    let repeat = switch("loop-playlist", icon, word_or(next, text::playlist::REPEAT.get(), cx), is_on, theme);
    let shuffle = switch(
        "shuffle-playlist",
        Icon::Shuffle,
        word_or(Word::ShufflePlaylist, text::playlist::SHUFFLE.get(), cx),
        course.is_shuffled,
        theme,
    );
    let save = course.is_saved.map(|is_saved| {
        let (icon, name) =
            if is_saved { (Icon::Saved, Word::RemoveFromLibrary) } else { (Icon::Save, Word::SaveToLibrary) };
        switch("save-playlist", icon, word(name, cx), is_saved, theme)
            .on_click(cx.listener(|this, _, _, cx| this.save_course(cx)))
    });
    let more = switch(
        "playlist-menu",
        Icon::MoreHorizontal,
        word_or(Word::MoreActions, text::common::MORE.get(), cx),
        false,
        theme,
    );
    div()
        .flex_none()
        .h(px(BAR))
        .pl(px(SIDE))
        .flex()
        .items_center()
        .child(words)
        .when(course.can_loop, |bar| bar.child(repeat.on_click(cx.listener(|this, _, _, cx| this.turn_loop(cx)))))
        .when(course.can_shuffle, |bar| {
            bar.child(shuffle.on_click(cx.listener(|this, _, _, cx| this.turn_shuffle(cx))))
        })
        .children(save)
        .child(more.on_click(cx.listener(|this, _, _, cx| this.offer_course(cx))))
}

fn switch(id: &'static str, icon: Icon, label: impl Into<SharedString>, is_on: bool, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(is_on)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .lights_up(theme)
        .child(icon.view(22.0, if is_on { theme.link } else { theme.text }))
}

fn render_row(index: usize, video: &Rc<Video>, is_current: bool, cx: &Context<Watch>) -> Stateful<Div> {
    let theme = cx.global::<Theme>();
    let (title, picture) = video.look(cx);
    let playing = is_current.then(|| {
        let shade = div().absolute().inset_0().rounded(px(RADIUS)).bg(black(0.6));
        // The length of the video would be below it.
        let shade = shade.flex();
        let shade = match are_large() {
            true => shade.items_start().pt_1().pl_1(),
            false => shade.items_center().justify_center(),
        };
        shade.child(Icon::Play.view(24.0, white(1.0)))
    });
    let line = div().mt(px(2.0)).truncate().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary);
    let words = div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM)
                .child(title.clone()),
        )
        .children(video.channel.clone().map(|channel| line.child(channel)));
    let ask = |video: &Rc<Video>| {
        let (this, video) = (cx.weak_entity(), video.clone());
        move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.offer(&video, cx));
        }
    };
    let more = (!video.is_unavailable).then(|| {
        let ask = ask(video);
        switch("more", Icon::MoreHorizontal, word_or(Word::MoreActions, text::common::MORE.get(), cx), false, theme)
            .size(px(40.0))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                ask(cx);
            })
    });
    let hold = (!video.is_unavailable).then(|| ask(video));
    div()
        .id(("playing", index))
        .role(Role::Button)
        .aria_label(title)
        .aria_selected(is_current)
        .w_full()
        .h(px(grown_row(ROW, 2.0 * ABOVE + 2.0, &[(14.0, 20.0), (14.0, 20.0), (12.0, 16.0)])))
        .pl(px(SIDE))
        .py(px(ABOVE))
        .flex()
        .gap(px(SIDE))
        .when(is_current, |row| row.bg(theme.chip))
        .ripples(theme)
        .on_click(cx.listener(move |this, _, _, cx| this.play_row(index, cx)))
        .when_some(hold, |row, hold| row.holds(move |_, cx| hold(cx)))
        .child(
            thumbnail(video, picture, PICTURE, PICTURE / ASPECT, RADIUS, theme)
                .when(video.is_unavailable, |picture| picture.opacity(0.5))
                .children(playing),
        )
        .child(words.when(video.is_unavailable, |words| words.opacity(0.5)))
        .children(more)
}
