mod changes;
mod menus;
mod order;

use std::collections::HashSet;
use std::rc::Rc;

use ferristube_account::Identity;
use ferristube_backend::{Backend, Clicks, Word, unless_offline, word, word_or};
use ferristube_innertube::{HiddenVideos, NoPlaylist, Playlist, PlaylistRights, PlaylistVideo, RowEdits, Step};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use ferristube_ui::{RowDrag, privacy_words, without_videos};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, EventEmitter, FontWeight, ImageSource, ListAlignment, ListScrollEvent,
    ListState, ObjectFit, Rgba, Role, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div, img,
    linear_color_stop, linear_gradient, list, px, relative, rgb, unread,
};
use log::Level;

use self::changes::Pending;
use crate::chips::chips;
use crate::destination::{Destination, PageEvent, emits};
use crate::letters::{Grows, are_large};
use crate::motion::Spring;
use crate::own_playlists::OwnPlaylists;
use crate::press::Touchable;
use crate::slide_up::{SlideUp, is_up};
use crate::small_row::waiting_small_row;
use crate::soon::{message, wide_button};
use crate::tabs::bar_height;
use crate::top_bar::{TOP_BAR, icon_button};
use crate::video::{InPlaylist, Video};
use crate::video_row::{ASPECT, avatar};
use crate::wide::{ROWS, margin, page_insets, page_width};

const OVERDRAW: f32 = 800.0;
// This many lines before the end, more is asked for.
const EARLY: usize = 8;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;
// All guessed.
const SIDE: f32 = 16.0;
const PICTURE_SHARE: f32 = 0.72;
// Wider than on any phone.
const MOST_WIDE: f32 = 432.0;
const RADIUS: f32 = 12.0;
const BUTTON: f32 = 40.0;
// With large letters, so that its words fit.
const LEAST_BUTTON: f32 = 156.0;
const OWNER: f32 = 24.0;
const SORT: f32 = 44.0;

pub struct PlaylistPage {
    backend: Backend,
    id: String,
    // Whose page this is. Changes only go out for them.
    who: Option<Identity>,
    header: Option<Header>,
    filters: Vec<(SharedString, Option<String>)>,
    chosen: usize,
    filter_scroll: ScrollHandle,
    hidden: Option<HiddenVideos>,
    // With the unavailable videos, or in another order than the playlist's own.
    params: Option<String>,
    rows: Vec<Row>,
    // What the person changed and YouTube hasn't answered yet, in this order.
    pending: Vec<Pending>,
    removed: usize,
    // The order that was chosen since the page came.
    marked_order: Option<usize>,
    saves: Clicks<bool>,
    drag: Option<RowDrag>,
    // Its first line is the header, and its last one what comes after the videos.
    list: ListState,
    next: Option<String>,
    trouble: Option<Trouble>,
    load: Option<Task<()>>,
    description: SlideUp,
    description_scroll: ScrollHandle,
    _changes: Subscription,
}

struct Row {
    video: Rc<Video>,
    edits: RowEdits,
    // How far it's from its place, while it goes there.
    shift: Spring,
}

#[derive(Clone)]
struct Header {
    title: SharedString,
    owner: Option<SharedString>,
    owner_id: Option<SharedString>,
    owner_avatar: Option<ImageSource>,
    // As they came, before anything was removed.
    all_details: Option<SharedString>,
    details: Option<SharedString>,
    description: Option<SharedString>,
    picture: Option<ImageSource>,
    color: Option<Rgba>,
    shuffle: Option<Step>,
    rights: PlaylistRights,
}

enum Trouble {
    // YouTube's reason, which another try won't change.
    Refused(SharedString),
    Failed,
}

impl EventEmitter<PageEvent> for PlaylistPage {}

impl PlaylistPage {
    pub fn new(id: String, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(2, ListAlignment::Top, px(OVERDRAW));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, |this, cx| {
                    if this.next.is_some() && this.trouble.is_none() && this.load.is_none() {
                        this.load(cx);
                    }
                });
            }
        });
        let changes = OwnPlaylists::of(cx);
        // Else the page would come without the last change.
        changes.update(cx, OwnPlaylists::release);
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            id,
            who: None,
            header: None,
            filters: Vec::new(),
            chosen: 0,
            filter_scroll: ScrollHandle::new(),
            hidden: None,
            params: None,
            rows: Vec::new(),
            pending: Vec::new(),
            removed: 0,
            marked_order: None,
            saves: Clicks::new(false),
            drag: None,
            list,
            next: None,
            trouble: None,
            load: None,
            description: SlideUp::new(),
            description_scroll: ScrollHandle::new(),
            _changes: cx.subscribe(&changes, |this, _, event, cx| this.on_playlist(event, cx)),
        };
        this.load(cx);
        this
    }

    // From the start, or from where it goes on.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.trouble = None;
        let (youtube, id) = (self.backend.youtube.clone(), self.id.clone());
        let (next, params) = (self.next.clone(), self.params.clone());
        let is_more = next.is_some();
        if !is_more {
            self.who = youtube.account().identity();
        }
        let found = self.backend.run(async move {
            match next {
                Some(token) => youtube.more_playlist(&id, &token).await,
                None => youtube.playlist(&id, params.as_deref()).await,
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match found {
                    Ok(found) if is_more => {
                        this.add(found.videos, found.next);
                        this.apply_pending(cx);
                    }
                    Ok(found) => this.set(found, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "a playlist didn't load: {error:#}");
                        this.trouble = Some(match error.downcast_ref::<NoPlaylist>() {
                            Some(reason) => Trouble::Refused(reason.to_string().into()),
                            None => Trouble::Failed,
                        });
                    }
                }
                this.list.remeasure_items(this.rows.len() + 1..this.rows.len() + 2);
                cx.notify();
            });
        }));
        cx.notify();
    }

    // From the start, with what is there until the new list has come.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.next = None;
        self.load(cx);
    }

    fn set(&mut self, playlist: Playlist, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        // One that is loaded again stays where somebody reads it.
        let top = self.list.logical_scroll_top();
        self.clear();
        self.removed = 0;
        self.marked_order = None;
        if !self.saves.is_waiting() {
            self.saves.learn(playlist.rights.is_saved.unwrap_or(false));
        }
        let details = playlist.details.map(SharedString::from);
        self.chosen = playlist.filters.iter().position(|filter| filter.is_selected).unwrap_or(0);
        self.filters = playlist.filters.into_iter().map(|filter| (filter.name.into(), filter.token)).collect();
        self.hidden = playlist.hidden.filter(|_| self.params.is_none());
        self.header = Some(Header {
            title: playlist.title.into(),
            owner: playlist.owner.map(Into::into),
            owner_id: playlist.owner_id.map(Into::into),
            owner_avatar: playlist.owner_avatar.map(Into::into),
            details: details.as_deref().map(|details| without_videos(details, 0).replace(" • ", " · ").into()),
            all_details: details,
            description: playlist.description.map(Into::into),
            picture: playlist.thumbnail.map(Into::into),
            color: playlist.color.map(rgb),
            shuffle: playlist.shuffle,
            rights: playlist.rights,
        });
        self.add(playlist.videos, playlist.next);
        self.apply_pending(cx);
        self.list.remeasure_items(0..1);
        self.list.scroll_to(top);
    }

    fn clear(&mut self) {
        self.list.splice(1..self.rows.len() + 1, 0);
        self.rows.clear();
        // What would undo them is about rows that are gone.
        self.pending.iter_mut().for_each(Pending::forget);
        self.next = None;
    }

    fn add(&mut self, videos: Vec<PlaylistVideo>, next: Option<String>) {
        let old = self.rows.len();
        let playlist = Rc::new(InPlaylist::new(self.id.clone()));
        // What moved or left on this page also moves the pages after it.
        let known: HashSet<_> = self.rows.iter().filter_map(|row| row.edits.set_id.clone()).collect();
        let is_new = |row: &PlaylistVideo| row.edits.set_id.as_ref().is_none_or(|set_id| !known.contains(set_id));
        self.rows.extend(videos.into_iter().filter(is_new).map(|row| {
            let video = Rc::new(Video { playlist: Some(playlist.clone()), ..row.video.into() });
            Row { video, edits: row.edits, shift: Spring::at(0.0) }
        }));
        let added = self.rows.len() - old;
        self.list.splice(old + 1..old + 1, added);
        // A page without videos that still points to another one would load forever.
        self.next = next.filter(|_| added > 0);
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((_, token)) = self.filters.get(index).filter(|_| index != self.chosen) else { return };
        let token = token.clone();
        self.chosen = index;
        self.cancel_drag(cx);
        self.clear();
        // Without a token, it's the list as it came.
        self.next = token;
        self.load(cx);
    }

    fn show_hidden(&mut self, cx: &mut Context<Self>) {
        if let Some(hidden) = self.hidden.take() {
            self.params = Some(hidden.params);
            self.clear();
            self.load(cx);
        }
    }

    fn play_all(&self, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.iter().find(|row| !row.video.is_unavailable) {
            cx.emit(PageEvent::Open(row.video.clone()));
        }
    }

    fn play(&self, video: &Rc<Video>, cx: &mut Context<Self>) {
        cx.emit(match video.is_unavailable {
            true => PageEvent::Say(text::watch::VIDEO_UNAVAILABLE.get().into()),
            false => PageEvent::Open(video.clone()),
        });
    }

    // Whether only some of the videos show, such as the Shorts.
    fn is_filtered(&self) -> bool {
        self.filters.get(self.chosen).is_some_and(|(_, token)| token.is_some())
    }

    fn count_again(&mut self) {
        let removed = self.removed;
        if let Some(header) = &mut self.header {
            let details = header.all_details.as_deref();
            header.details = details.map(|details| without_videos(details, removed).replace(" • ", " · ").into());
            self.list.remeasure_items(0..1);
        }
    }

    fn shuffle(&self, cx: &mut Context<Self>) {
        let Some(step) = self.header.as_ref().and_then(|header| header.shuffle.clone()) else { return };
        let playlist = InPlaylist { id: self.id.clone(), is_shuffled: true, params: step.params };
        let known = self.rows.iter().find(|row| *row.video.id == *step.video_id);
        let video = known.map_or_else(|| Video::with_id(step.video_id), |row| Video::clone(&row.video));
        cx.emit(PageEvent::Open(Rc::new(Video { playlist: Some(Rc::new(playlist)), ..video })));
    }

    // One step within the page. Returns whether there was one.
    pub fn has_step(&self) -> bool {
        self.description.is_open()
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        let is_open = self.description.is_open();
        if is_open {
            self.description.close(cx);
            cx.notify();
        }
        is_open
    }

    // For the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        if self.description.is_open() {
            self.description.lean(share);
            cx.notify();
        }
    }

    fn render_header(&self, width: f32, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let Some(header) = &self.header else { return waiting_header(width, theme).into_any_element() };
        let picture = (width * PICTURE_SHARE).min(MOST_WIDE);
        let secondary = theme.text_secondary;
        let owner = header.owner.clone().map(|name| {
            let row = div()
                .id("owner")
                .min_h(px(36.0))
                .flex()
                .items_center()
                .gap_2()
                .font_weight(FontWeight::MEDIUM)
                .children(header.owner_avatar.clone().map(|picture| avatar(Some(picture), OWNER, theme)))
                .child(div().min_w_0().truncate().child(name.clone()));
            match &header.owner_id {
                Some(id) => row
                    .role(Role::Button)
                    .aria_label(name)
                    .ripples(theme)
                    .on_click(emits(PageEvent::Go(Destination::channel(id.to_string())), cx)),
                None => row,
            }
        });
        let description = header.description.clone().map(|text| {
            div()
                .id("description")
                .role(Role::Button)
                .aria_label(word(Word::Description, cx))
                .line_clamp(2)
                .text_ellipsis()
                .text_color(secondary)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.description.open(cx);
                    cx.notify();
                }))
                .child(text)
        });
        let play = big_button("play-all", Icon::Play, word(Word::PlayAll, cx), theme.inverse, theme.inverse_text)
            .on_click(cx.listener(|this, _, _, cx| this.play_all(cx)));
        let shuffle = header.shuffle.as_ref().map(|_| {
            big_button("shuffle", Icon::Shuffle, word(Word::Shuffle, cx), theme.chip, theme.text)
                .on_click(cx.listener(|this, _, _, cx| this.shuffle(cx)))
        });
        let round = |id, icon: Icon, label: SharedString| {
            let button = icon_button(id, icon, label, 22.0, theme).size(px(BUTTON));
            button.bg(theme.chip)
        };
        let edit = header.rights.can_edit && self.who.is_some();
        let edit = edit.then(|| {
            let edit = cx.listener(|this, _: &ClickEvent, window, cx| this.edit(window, cx));
            round("edit-playlist", Icon::Edit, text::playlist::EDIT.get().into()).on_click(edit)
        });
        let save = header.rights.is_saved.map(|is_saved| {
            let (icon, label) = if is_saved {
                (Icon::Saved, word_or(Word::DropPlaylist, text::youtube::REMOVE_FROM_LIBRARY.get(), cx))
            } else {
                (Icon::Save, word_or(Word::SavePlaylist, text::youtube::SAVE_TO_LIBRARY.get(), cx))
            };
            round("save-playlist", icon, label).on_click(cx.listener(|this, _, _, cx| this.turn_saved(cx)))
        });
        // Who can see it only stands there on one's own.
        let privacy = header.rights.privacy.map(|privacy| {
            let (icon, name, _) = privacy_words(privacy);
            div().flex_none().flex().items_center().gap_1().child(icon.view(16.0, secondary)).child(name)
        });
        let facts = header.details.clone().map(|details| {
            let line = div().min_w_0().child(details);
            if are_large() { line } else { line.truncate() }
        });
        let facts = div()
            .flex()
            .when(are_large(), Styled::flex_wrap)
            .items_center()
            .gap_2()
            .text_color(secondary)
            .children(privacy)
            .children(facts);
        // On a light page, YouTube's colour for the picture would hide the dark text.
        let color = header.color.filter(|_| theme.background.r < 0.5);
        let filters = (self.filters.len() > 1).then(|| {
            let this = cx.weak_entity();
            let names = self.filters.iter().map(|(name, _)| name.clone());
            chips(names, self.chosen, &self.filter_scroll, theme, move |index, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(index, cx));
            })
        });
        let hidden = self.hidden.as_ref().map(|hidden| {
            div()
                .id("show-hidden")
                .role(Role::Button)
                .aria_label(text::playlist::SHOW_HIDDEN_LABEL.get())
                .px(px(SIDE))
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .ripples(theme)
                .on_click(cx.listener(|this, _, _, cx| this.show_hidden(cx)))
                .child(Icon::Info.view(20.0, secondary))
                .child(div().flex_1().min_w_0().text_color(secondary).child(SharedString::from(&hidden.text)))
                .child(
                    div()
                        .flex_none()
                        .text_color(theme.link)
                        .font_weight(FontWeight::MEDIUM)
                        .child(text::playlist::SHOW_HIDDEN.get()),
                )
        });
        div()
            .w_full()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .px(px(SIDE))
                    .pt(px(SIDE))
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(color, |header, color| {
                        header.bg(linear_gradient(
                            180.0,
                            linear_color_stop(color, 0.0),
                            linear_color_stop(theme.background, 1.0),
                        ))
                    })
                    .child(div().flex().justify_center().pb_2().child(cover(header.picture.clone(), picture, theme)))
                    .child(
                        div()
                            .text_size(px(22.0))
                            .line_height(px(28.0))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(header.title.clone()),
                    )
                    .children(owner)
                    .child(facts)
                    .children(description)
                    .child(
                        div()
                            .pt_2()
                            .flex()
                            .when(are_large(), Styled::flex_wrap)
                            .gap_2()
                            .child(play)
                            .children(shuffle)
                            .children(edit)
                            .children(save),
                    ),
            )
            .children(filters)
            .children(hidden)
            .children(self.render_order(header, theme, cx))
            .into_any_element()
    }

    fn render_order(&self, header: &Header, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let orders = &header.rights.orders;
        if orders.is_empty() || self.rows.is_empty() || self.is_filtered() {
            return None;
        }
        let chosen = orders.iter().enumerate().find(|(index, order)| self.is_order(*index, order.is_selected));
        let label = chosen
            .map_or_else(|| text::playlist::SORT.get().into(), |(_, order)| SharedString::from(order.name.clone()));
        Some(
            div()
                .id("sort")
                .role(Role::Button)
                .aria_label(text::playlist::SORT.get())
                .tall(SORT)
                .px(px(SIDE))
                .flex()
                .items_center()
                .gap_2()
                .font_weight(FontWeight::MEDIUM)
                .ripples(theme)
                .on_click(cx.listener(|this, _, _, cx| this.open_orders(cx)))
                .child(Icon::Sort.view(22.0, theme.text))
                .child(label),
        )
    }

    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let end = div().w_full().pb(px(LAST_SPACE));
        if self.trouble.is_some() {
            let again = wide_button("try-again", text::common::TRY_AGAIN.get(), theme)
                .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
            let text = text::common::NOT_LOADED.get();
            let text = div().w_full().text_center().text_size(px(14.0)).line_height(px(20.0)).child(text);
            return end.p_6().flex().flex_col().items_center().gap_4().child(text).child(again).into_any_element();
        }
        if self.rows.is_empty() && self.load.is_none() {
            let text =
                div().w_full().py(px(48.0)).text_center().text_size(px(16.0)).child(text::playlist::NO_VIDEOS.get());
            return end.child(text).into_any_element();
        }
        let count = match (self.rows.is_empty(), self.load.is_some() || self.next.is_some()) {
            (true, _) => 6,
            (false, true) => 1,
            (false, false) => 0,
        };
        end.children((0..count).map(|_| waiting_small_row(theme))).into_any_element()
    }

    fn render_bar(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_scrolled = self.list.logical_scroll_top().item_ix > 0;
        let title = self.header.as_ref().filter(|_| is_scrolled).map(|header| header.title.clone());
        let back = icon_button("back", Icon::Back, text::common::BACK.get(), 24.0, theme)
            .on_click(emits(PageEvent::Leave, cx));
        let more =
            icon_button("page-menu", Icon::More, word_or(Word::MoreActions, text::common::MORE.get(), cx), 24.0, theme);
        let more = more.on_click(cx.listener(|this, _, _, cx| this.open_menu(cx)));
        let words = div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::MEDIUM);
        div()
            .flex_none()
            .w_full()
            .h(px(TOP_BAR))
            .flex()
            .items_center()
            .child(back)
            .child(words.children(title))
            .child(more)
    }

    fn render_description(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.description.is_there() {
            return None;
        }
        let text = self.header.as_ref().and_then(|header| header.description.clone())?;
        let body = div()
            .id("description-text")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.description_scroll)
            .child(
                div()
                    .px(px(SIDE))
                    .pb(px(SIDE) + bar_height(window))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(text),
            );
        let title = word(Word::Description, cx);
        let is_at_top = is_up(&self.description_scroll);
        self.description.view(
            title,
            body.into_any_element(),
            is_at_top,
            |page: &mut Self| &mut page.description,
            window,
            cx,
        )
    }
}

fn big_button(
    id: &'static str,
    icon: Icon,
    label: impl Into<SharedString>,
    background: Rgba,
    text: Rgba,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_1()
        .when(are_large(), |button| button.min_w(px(LEAST_BUTTON)))
        .tall(BUTTON)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_full()
        .bg(background)
        .text_color(text)
        .font_weight(FontWeight::MEDIUM)
        .lights_up_in(text)
        .child(icon.view(22.0, text))
        .child(label)
}

fn cover(picture: Option<ImageSource>, width: f32, theme: &Theme) -> Div {
    div().w(px(width)).h(px(width / ASPECT)).rounded(px(RADIUS)).overflow_hidden().bg(theme.chip).children(
        picture.map(|picture| {
            img(picture).size_full().aspect_ratio(ASPECT).rounded(px(RADIUS)).object_fit(ObjectFit::Cover)
        }),
    )
}

fn waiting_header(width: f32, theme: &Theme) -> Div {
    let bar = |share: f32| div().h(px(18.0)).w(relative(share)).rounded(px(4.0)).bg(theme.chip);
    div()
        .w_full()
        .p(px(SIDE))
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().justify_center().child(cover(None, (width * PICTURE_SHARE).min(MOST_WIDE), theme)))
        .child(bar(0.8))
        .child(bar(0.5))
}

impl Render for PlaylistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scroll_by_drag(window, cx);
        let (safe, side) = (page_insets(window), margin(ROWS, window));
        let width = page_width(window) - 2.0 * f32::from(side);
        let theme = cx.global::<Theme>().clone();
        let body = if let Some(Trouble::Refused(reason)) = &self.trouble {
            message(Some(Icon::Playlist), reason.clone(), None, &theme).pb(bar_height(window)).into_any_element()
        } else {
            let lines = cx.processor(move |this, index: usize, window: &mut Window, cx| {
                let theme = cx.global::<Theme>();
                let Some(place) = index.checked_sub(1) else { return this.render_header(width, theme, cx) };
                if place < this.rows.len() { this.render_row(place, window, cx) } else { this.render_end(theme, cx) }
            });
            list(self.list.clone(), lines).size_full().px(side).pb(bar_height(window)).into_any_element()
        };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(self.render_bar(&theme, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .when(self.is_leaving(), |page| page.opacity(0.5))
                    .child(unread(body, self.description.is_open()))
                    .children(self.drag_area(cx))
                    .children(self.render_dragged(cx).map(|row| row.px(side)))
                    .children(self.render_description(window, cx)),
            )
    }
}
