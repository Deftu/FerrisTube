use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{DismissalKind, ReportForm};
use ferristube_link::{Video, VideoId};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Empty, Pixels, Point, ScrollHandle, SharedString, Window, anchored, deferred, div, px,
};

use crate::card_state::{CardDeed, CardState};
use crate::devices::Target;
use crate::downloads::{DownloadList, VideoOrder};
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::Place;
use crate::popover::{Origin, card, popover, separator};
use crate::post_card::{PostCard, PostDeed};
use crate::queue::{Queued, Spot};
use crate::root::Root;
use crate::share_dialog::Shared;
use crate::theme::Theme;
use crate::user_extensions::{CardPlace, ExtensionDeed, UserExtensions};

const SITE: &str = "https://www.youtube.com";
const ENTRY_HEIGHT: f32 = 40.0;
const MARGIN: f32 = 8.0;
const TO_CHANNEL: Label = Label::Text(SharedString::new_static("Go to channel"));

#[derive(Clone)]
pub struct ContextMenu {
    position: Point<Pixels>,
    entries: Vec<Entry>,
    presence: Presence,
    // The entry that the keys are on.
    cursor: Option<usize>,
    // The one that it's about.
    video: Option<Video>,
    scroll: ScrollHandle,
}

// In the order they are shown, with a line between them. What people use most comes first, here and in each group.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Selection,
    Play,
    Devices,
    Save,
    Link,
    Website,
    Hide,
}

#[derive(Clone)]
enum Label {
    Text(SharedString),
    Word(Word),
}

impl Label {
    fn text(&self, cx: &App) -> SharedString {
        match self {
            Self::Text(text) => text.clone(),
            Self::Word(known) => word(*known, cx),
        }
    }
}

#[derive(Clone)]
struct Entry {
    group: Group,
    icon: Icon,
    label: Label,
    action: Action,
}

#[derive(Clone)]
pub enum Action {
    Go(Place),
    Copy { text: String, notice: &'static str },
    CopySelection,
    OpenInBrowser(String),
    SaveToWatchLater(String),
    // Opens the list of playlists there.
    SaveToPlaylist(String, Point<Pixels>),
    Queue(Queued, Spot),
    // One after the other, from the first one on.
    PlayAll(Rc<[Queued]>),
    Unqueue(SharedString),
    HideChannel { id: SharedString, name: SharedString },
    Download(VideoOrder),
    Card(Rc<CardState>, CardDeed),
    Post(Rc<PostCard>, PostDeed),
    // From the one at that place on.
    ShowPictures(Rc<[SharedString]>, usize),
    Report(ReportForm),
    Share(Shared),
    PlayOn(Target, Video),
    QueueOn(Target, Video),
    Extension(SharedString, ExtensionDeed),
}

impl ContextMenu {
    fn new(position: Point<Pixels>) -> Self {
        Self {
            position,
            entries: Vec::new(),
            presence: Presence::opening(),
            cursor: None,
            video: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn with(self, group: Group, icon: Icon, label: impl Into<SharedString>, action: Action) -> Self {
        self.with_label(group, icon, Label::Text(label.into()), action)
    }

    // Its text is looked up when the menu shows.
    fn with_word(self, group: Group, icon: Icon, word: Word, action: Action) -> Self {
        self.with_label(group, icon, Label::Word(word), action)
    }

    fn with_label(mut self, group: Group, icon: Icon, label: Label, action: Action) -> Self {
        let place = self.entries.partition_point(|entry| entry.group <= group);
        self.entries.insert(place, Entry { group, icon, label, action });
        self
    }

    pub fn video(position: Point<Pixels>, place: Place, video: impl Into<Queued>, channel_id: Option<&str>) -> Self {
        let video = video.into();
        let id = video.video_id.clone();
        let download = VideoOrder::new(&video);
        Self::about_video(position, &place, &id, channel_id)
            .with(Group::Play, Icon::PlayNext, "Play next", Action::Queue(video.clone(), Spot::Next))
            .with_word(Group::Play, Icon::AddToQueue, Word::AddToQueue, Action::Queue(video, Spot::End))
            .with(Group::Play, Icon::Play, "Play", Action::Go(place))
            .with_download(download)
    }

    pub fn queued_video(position: Point<Pixels>, place: Place, id: &SharedString, channel_id: Option<&str>) -> Self {
        Self::about_video(position, &place, id, channel_id)
            .with(Group::Play, Icon::Delete, "Remove from queue", Action::Unqueue(id.clone()))
            .with(Group::Play, Icon::Play, "Play", Action::Go(place))
            .with_download(VideoOrder::new(&id.into()))
    }

    fn about_video(position: Point<Pixels>, place: &Place, video_id: &str, channel_id: Option<&str>) -> Self {
        let is_short = matches!(place, Place::Short(_));
        let page = if is_short { "shorts/" } else { "watch?v=" };
        let url = format!("{SITE}/{page}{video_id}");
        let shared = if is_short { Shared::short(video_id) } else { Shared::video(video_id, None, None) };
        let save = Action::SaveToWatchLater(video_id.to_owned());
        let pick = Action::SaveToPlaylist(video_id.to_owned(), position);
        let video = VideoId::new(video_id).map(|id| Video { id, is_short });
        Self { video, ..Self::new(position) }
            .with(Group::Save, Icon::WatchLater, "Save to Watch later", save)
            .with_word(Group::Save, Icon::Save, Word::SaveToPlaylist, pick)
            .with_word(Group::Link, Icon::Share, Word::Share, Action::Share(shared))
            .with_place(channel_id.map(|id| (Icon::Account, TO_CHANNEL, Place::channel(id))))
            .with_browser(url)
    }

    // For each of the devices that are connected.
    pub fn with_devices(self, devices: impl IntoIterator<Item = (Target, SharedString)>) -> Self {
        let Some(video) = self.video else { return self };
        devices.into_iter().fold(self, |menu, (id, name)| {
            menu.with(Group::Devices, Icon::Devices, format!("Play on {name}"), Action::PlayOn(id, video)).with(
                Group::Devices,
                Icon::AddToQueue,
                format!("Add to queue on {name}"),
                Action::QueueOn(id, video),
            )
        })
    }

    pub fn channel(position: Point<Pixels>, id: &str) -> Self {
        let channel = (Icon::Account, TO_CHANNEL, Place::channel(id));
        Self::new(position).with_link(format!("{SITE}/channel/{id}"), Some(channel))
    }

    pub fn playlist(position: Point<Pixels>, id: &str) -> Self {
        Self::new(position)
            .with_word(Group::Play, Icon::Playlist, Word::FullPlaylist, Action::Go(Place::Playlist(id.to_owned())))
            .with_word(Group::Link, Icon::Share, Word::Share, Action::Share(Shared::playlist(id)))
            .with_browser(format!("{SITE}/playlist?list={id}"))
    }

    pub fn link(position: Point<Pixels>, url: String) -> Self {
        let place = match Place::at(&url) {
            Some(place @ Place::Channel { .. }) => Some((Icon::Account, TO_CHANNEL, place)),
            Some(place @ Place::Playlist(_)) => Some((Icon::Playlist, Label::Word(Word::FullPlaylist), place)),
            _ => None,
        };
        Self::new(position).with_link(url, place)
    }

    // On a card of an extension that the person installed.
    pub fn extension(position: Point<Pixels>, id: &SharedString, is_on_video: bool, cx: &App) -> Self {
        let preference = UserExtensions::preference(id, cx);
        let deed = |deed| Action::Extension(id.clone(), deed);
        let mut menu = Self::new(position);
        let extension = UserExtensions::get(cx).find(id);
        let elsewhere = if is_on_video { CardPlace::Beside } else { CardPlace::Video };
        if extension.is_some_and(|extension| extension.places().any(|place| place == elsewhere)) {
            let (icon, label) = match elsewhere {
                CardPlace::Beside => (Icon::ListView, "Show beside the video"),
                _ => (Icon::PictureInPicture, "Show on the video"),
            };
            menu = menu.with(Group::Save, icon, label, deed(ExtensionDeed::Place(elsewhere)));
        }
        if is_on_video {
            let (icon, label) = match preference.fades {
                true => (Icon::Pin, "Keep on screen"),
                false => (Icon::VisibilityOff, "Hide with the controls"),
            };
            menu = menu.with(Group::Save, icon, label, deed(ExtensionDeed::Fade(!preference.fades)));
        }
        menu.with(Group::Link, Icon::Settings, word(Word::Settings, cx), deed(ExtensionDeed::Settings))
            .with(Group::Hide, Icon::VisibilityOff, "Hide", deed(ExtensionDeed::Place(CardPlace::Hidden)))
            .with(Group::Hide, Icon::Close, "Turn off", deed(ExtensionDeed::TurnOff))
    }

    pub fn selection(position: Point<Pixels>) -> Self {
        Self::new(position).with_selection()
    }

    pub fn with_selection(self) -> Self {
        self.with(Group::Selection, Icon::Copy, "Copy", Action::CopySelection)
    }

    pub fn text(position: Point<Pixels>, text: String) -> Self {
        Self::new(position).with_text(text)
    }

    pub fn with_text(self, text: String) -> Self {
        self.with(Group::Link, Icon::Copy, "Copy text", Action::Copy { text, notice: "Text copied" })
    }

    // Only where YouTube takes reports from this person.
    pub fn with_report(self, form: Option<ReportForm>) -> Self {
        match form {
            Some(form) => self.with_word(Group::Hide, Icon::ReportHistory, Word::Report, Action::Report(form)),
            None => self,
        }
    }

    // The menu asks the list of downloads for the icon and the text while it shows.
    pub fn with_download(self, order: Option<VideoOrder>) -> Self {
        match order {
            Some(order) => self.with(Group::Save, Icon::Download, "Download", Action::Download(order)),
            None => self,
        }
    }

    // Only what YouTube offers for the card, in its own words.
    pub fn with_dismissal(self, card: &Rc<CardState>, kind: DismissalKind) -> Self {
        if card.dismissal(kind).is_none() {
            return self;
        }
        let (icon, label) = match kind {
            DismissalKind::Video => (Icon::NotInterested, "Not interested"),
            DismissalKind::Channel => (Icon::DontRecommend, "Don't recommend channel"),
        };
        self.with(Group::Hide, icon, label, Action::Card(card.clone(), CardDeed::Dismiss(kind)))
    }

    pub fn with_hide_channel(self, id: SharedString, name: SharedString) -> Self {
        self.with(Group::Hide, Icon::VisibilityOff, "Hide this channel", Action::HideChannel { id, name })
    }

    // Only the website can do it.
    pub fn with_on_website(self, icon: Icon, label: SharedString, url: String) -> Self {
        self.with(Group::Website, icon, label, Action::OpenInBrowser(url))
    }

    fn with_link(self, url: String, place: Option<(Icon, Label, Place)>) -> Self {
        let copy = Action::Copy { text: url.clone(), notice: "Link copied" };
        self.with(Group::Link, Icon::Copy, "Copy link", copy).with_place(place).with_browser(url)
    }

    fn with_place(self, place: Option<(Icon, Label, Place)>) -> Self {
        match place {
            Some((icon, label, place)) => self.with_label(Group::Link, icon, label, Action::Go(place)),
            None => self,
        }
    }

    fn with_browser(self, url: String) -> Self {
        self.with(Group::Link, Icon::External, "Open in browser", Action::OpenInBrowser(url))
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn close(&mut self) {
        self.presence.set(false);
    }

    // Any key but these closes it. Returns what was chosen.
    pub fn on_key(&mut self, key: &str) -> Option<Action> {
        let last = self.entries.len().saturating_sub(1);
        self.cursor = match (key, self.cursor) {
            ("down", Some(cursor)) if cursor < last => Some(cursor + 1),
            ("down" | "home", _) => Some(0),
            ("up", Some(cursor)) if cursor > 0 => Some(cursor - 1),
            ("up" | "end", _) => Some(last),
            ("enter" | "space", cursor) => {
                let action = self.entries.get(cursor?)?.action.clone();
                self.close();
                return Some(action);
            }
            _ => {
                self.close();
                return None;
            }
        };
        if let Some(cursor) = self.cursor {
            self.scroll.scroll_to_item(cursor);
        }
        None
    }

    pub fn view(&self, window: &Window, cx: &Context<Root>) -> AnyElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let menu = div()
            .id("context-menu")
            .occlude()
            .min_w(px(200.0))
            .max_h(window.viewport_size().height - px(2.0 * MARGIN))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .py_2()
            .text_size(px(14.0))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_context_menu(cx)))
            .children(self.entries.iter().enumerate().map(|(index, Entry { group, icon, label, action })| {
                let (hover, pressed) = (theme.chip, theme.chip_hover);
                let (icon, label) = match action {
                    Action::Download(order) => DownloadList::of(cx).read(cx).menu_label(&order.video_id),
                    Action::Card(card, CardDeed::Dismiss(kind)) => {
                        let sent = card.dismissal(*kind).map(|dismissal| dismissal.label.clone().into());
                        (*icon, sent.unwrap_or_else(|| label.text(cx)))
                    }
                    _ => (*icon, label.text(cx)),
                };
                let action = action.clone();
                let starts_group = index > 0 && self.entries[index - 1].group != *group;
                let entry = div()
                    .id(("context-entry", index))
                    .h(px(ENTRY_HEIGHT))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .when(self.cursor == Some(index), |entry| entry.bg(hover))
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .child(icon.view(24.0, theme.text))
                    .child(label)
                    .when(*group == Group::Website, |entry| {
                        let mark = Icon::External.view(16.0, theme.text_secondary);
                        entry.child(div().flex_1().min_w_0()).child(mark)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.act(action.clone(), cx);
                    }));
                div().flex_none().when(starts_group, |part| part.child(separator(theme.outline))).child(entry)
            }));
        let card = card(theme);
        let menu = popover(look, Origin::Mouse(self.position), card, menu);
        deferred(anchored().position(self.position).snap_to_window_with_margin(px(MARGIN)).child(menu))
            .into_any_element()
    }
}
