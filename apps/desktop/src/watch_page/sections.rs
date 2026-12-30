use std::cell::Cell;
use std::rc::Rc;

use ferristube_innertube::{Album, Creator, CreatorPage, DescriptionSection, RichText, SubjectEntry, Subjects, Target};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, ImageSource, MouseButton, MouseDownEvent, ObjectFit,
    SharedString, Stateful, Window, div, img, linear_color_stop, linear_gradient, px,
};

use super::WatchPage;
use super::details::{Details, heading};
use crate::browser::open_in_browser;
use crate::buttons::{outlined, pill};
use crate::cards::{avatar, hides_counts};
use crate::channel_page::ShowAbout;
use crate::context_menu::ContextMenu;
use crate::extensions::hides;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::images::picture as local_or_web;
use crate::info_cards::InfoCards;
use crate::navigation::{PageEvent, Place};
use crate::rich_text::{OnOpen, link_menu, rich_text};
use crate::streamer::{channel_label, is_hidden_channel};
use crate::strip::Strip;
use crate::summary::SummaryBox;
use crate::theme::{Theme, black, white};
use crate::tooltip::tooltip;

const ALBUM_WIDTH: f32 = 340.0;
const ALBUM_HEIGHT: f32 = 160.0;
const SUBJECT: f32 = 136.0;
const SUBJECT_GAP: f32 = 12.0;
const RADIUS: f32 = 12.0;
// Of a button that can be reached with Tab. What is in it still lines up with the text around it.
const EDGE: f32 = 2.0;
const CREATOR_PICTURE: f32 = 48.0;
const LINK_ICON: f32 = 16.0;

// What the open description shows below its text.
pub struct Sections {
    sections: Vec<Section>,
    cards: Rc<InfoCards>,
}

enum Section {
    Making,
    Chapters,
    Transcript,
    Summary(SummaryBox),
    Album(AlbumView),
    Subjects(SubjectsView),
    Creator(CreatorView),
}

struct AlbumView {
    label: Option<SharedString>,
    title: SharedString,
    artist: Option<SharedString>,
    picture: Option<ImageSource>,
    target: Target,
}

struct SubjectsView {
    title: SharedString,
    subtitle: Option<SharedString>,
    note: RichText,
    is_note_open: Cell<bool>,
    entries: Vec<SubjectView>,
    strip: Strip,
}

struct SubjectView {
    title: SharedString,
    subtitle: Option<SharedString>,
    detail: Option<SharedString>,
    picture: Option<ImageSource>,
    target: Option<Target>,
}

struct CreatorView {
    name: SharedString,
    channel: Option<SharedString>,
    subscribers: Option<SharedString>,
    avatar: Option<ImageSource>,
    videos: Option<PageView>,
    about: Option<PageView>,
    links: Vec<LinkView>,
}

struct PageView {
    label: SharedString,
    params: Option<String>,
}

struct LinkView {
    title: SharedString,
    url: SharedString,
    icon: Option<ImageSource>,
}

impl Sections {
    pub fn new(sections: Vec<DescriptionSection>, cards: Rc<InfoCards>) -> Self {
        // A download only has the ones of its own.
        let sections = match sections.is_empty() {
            true => vec![Section::Making, Section::Chapters, Section::Transcript],
            false => sections.into_iter().map(Into::into).collect(),
        };
        Self { sections, cards }
    }
}

impl From<DescriptionSection> for Section {
    fn from(section: DescriptionSection) -> Self {
        match section {
            DescriptionSection::Making => Self::Making,
            DescriptionSection::Chapters => Self::Chapters,
            DescriptionSection::Transcript => Self::Transcript,
            DescriptionSection::Summary(summary) => Self::Summary(summary.into()),
            DescriptionSection::Album(Album { label, title, artist, picture, target }) => Self::Album(AlbumView {
                label: label.map(Into::into),
                title: title.into(),
                artist: artist.map(Into::into),
                picture: picture.map(Into::into),
                target,
            }),
            DescriptionSection::Subjects(Subjects { title, subtitle, note, entries }) => Self::Subjects(SubjectsView {
                title: title.into(),
                subtitle: subtitle.map(Into::into),
                note,
                is_note_open: Cell::new(false),
                entries: entries.into_iter().map(Into::into).collect(),
                strip: Strip::default(),
            }),
            DescriptionSection::Creator(creator) => Self::Creator(creator.into()),
        }
    }
}

impl From<SubjectEntry> for SubjectView {
    fn from(entry: SubjectEntry) -> Self {
        Self {
            title: entry.title.into(),
            subtitle: entry.subtitle.map(Into::into),
            detail: entry.detail.map(Into::into),
            picture: entry.picture.map(local_or_web),
            target: entry.target,
        }
    }
}

impl From<Creator> for CreatorView {
    fn from(creator: Creator) -> Self {
        let page = |CreatorPage { label, params }| PageView { label: label.into(), params };
        let links = creator.links.into_iter().map(|link| LinkView {
            title: link.title.into(),
            url: link.url.into(),
            icon: link.icon.map(Into::into),
        });
        Self {
            name: creator.name.into(),
            channel: creator.channel_id.map(Into::into),
            subscribers: creator.subscribers.map(Into::into),
            avatar: creator.avatar.map(Into::into),
            videos: creator.videos.map(page),
            about: creator.about.map(page),
            links: links.collect(),
        }
    }
}

impl WatchPage {
    pub(super) fn render_sections(
        &self,
        details: &Details,
        width: f32,
        on_open: &OnOpen,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.global::<Theme>();
        let Sections { sections, cards } = &details.sections;
        let render = |(index, section): (usize, &Section)| {
            let is_shown = |part| !hides(part, cx);
            Some(match section {
                Section::Making => details.info_panels.render_making(on_open.clone())?.into_any_element(),
                Section::Chapters => self.render_chapters(details, width, window, cx)?.into_any_element(),
                Section::Transcript => self.render_transcript(details, theme, cx)?.into_any_element(),
                Section::Summary(summary) if is_shown(Part::Summaries) => {
                    let toggled = cx.listener(move |this, _, _, cx| this.toggle_summary(index, cx));
                    div().pt_6().child(summary.view("summary", theme, toggled)).into_any_element()
                }
                Section::Album(album) if is_shown(Part::Subjects) => {
                    div().pt_6().flex().child(album.view(width, on_open, theme, cx)).into_any_element()
                }
                Section::Subjects(subjects) if is_shown(Part::Subjects) => {
                    subjects.view(index, width, on_open, window, theme, cx).into_any_element()
                }
                Section::Creator(creator) if is_shown(Part::CreatorLinks) => {
                    creator.view(cards, theme, cx).into_any_element()
                }
                _ => return None,
            })
        };
        sections.iter().enumerate().filter_map(render).collect()
    }

    fn toggle_summary(&self, index: usize, cx: &mut Context<Self>) {
        let sections = self.details.as_ref().map(|details| &details.sections.sections);
        if let Some(Section::Summary(summary)) = sections.and_then(|sections| sections.get(index)) {
            summary.toggle();
            cx.notify();
        }
    }

    fn toggle_note(&self, index: usize, cx: &mut Context<Self>) {
        let sections = self.details.as_ref().map(|details| &details.sections.sections);
        if let Some(Section::Subjects(subjects)) = sections.and_then(|sections| sections.get(index)) {
            subjects.is_note_open.set(!subjects.is_note_open.get());
            cx.notify();
        }
    }
}

fn opens(target: &Target, on_open: &OnOpen) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (target, on_open) = (target.clone(), on_open.clone());
    move |_, window, cx| on_open(&target, window, cx)
}

fn asks(target: &Target, cx: &Context<WatchPage>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let target = target.clone();
    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
        cx.stop_propagation();
        cx.emit(PageEvent::Menu(link_menu(&target, event.position)));
    })
}

impl AlbumView {
    fn view(&self, room: f32, on_open: &OnOpen, theme: &Theme, cx: &Context<WatchPage>) -> Stateful<Div> {
        let picture = self.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
        let width = ALBUM_WIDTH.min(room);
        let shade = linear_gradient(180.0, linear_color_stop(black(0.3), 0.0), linear_color_stop(black(0.8), 1.0));
        let label = self.label.clone().map(|label| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .rounded(px(4.0))
                .bg(black(0.6))
                .text_size(px(12.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .child(Icon::Music.view(12.0, white(1.0)))
                .child(label)
        });
        let title = div()
            .w_full()
            .line_clamp(2)
            .text_ellipsis()
            .text_size(px(18.0))
            .line_height(px(24.0))
            .headline()
            .child(self.title.clone());
        let artist = self.artist.clone().map(|artist| {
            div().w_full().truncate().text_color(white(0.7)).font_weight(FontWeight::MEDIUM).child(artist)
        });
        focusable("album", theme)
            .relative()
            .w(px(width))
            .h(px(ALBUM_HEIGHT))
            .rounded(px(RADIUS))
            .text_color(white(1.0))
            .child(div().absolute().inset_0().rounded(px(RADIUS - 2.0)).bg(theme.chip))
            .children(picture.map(|picture| {
                img(picture)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .aspect_ratio(width / ALBUM_HEIGHT)
                    .rounded(px(RADIUS - 2.0))
                    .object_fit(ObjectFit::Cover)
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p_3()
                    .flex()
                    .flex_col()
                    .items_start()
                    .rounded(px(RADIUS - 2.0))
                    .bg(shade)
                    .children(label)
                    .child(div().flex_1())
                    .child(title)
                    .children(artist),
            )
            .on_click(opens(&self.target, on_open))
            .on_mouse_down(MouseButton::Right, asks(&self.target, cx))
    }
}

impl SubjectsView {
    fn view(
        &self,
        index: usize,
        width: f32,
        on_open: &OnOpen,
        window: &Window,
        theme: &Theme,
        cx: &Context<WatchPage>,
    ) -> Div {
        let has_note = !self.note.text.is_empty();
        let hover = theme.chip_hover;
        let info = has_note.then(|| {
            focusable(("subjects-note", index), theme)
                .size(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hover(move |style| style.bg(hover))
                .aria_label("About this list")
                .tooltip(tooltip("About this list"))
                .child(Icon::Info.view(18.0, theme.text_secondary))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_note(index, cx)))
        });
        let subtitle = self.subtitle.clone().map(|subtitle| div().text_color(theme.text_secondary).child(subtitle));
        let header = div()
            .child(div().flex().items_center().gap_1().child(heading(self.title.clone())).children(info))
            .children(subtitle);
        let note = (has_note && self.is_note_open.get()).then(|| {
            let note = rich_text(("subjects-note-text", index).into(), &self.note, on_open.clone());
            div().p_3().rounded(px(8.0)).bg(theme.chip).child(note)
        });
        let cards = self.entries.iter().enumerate().map(|(at, entry)| entry.view(at, on_open, theme, cx));
        let size = [width, width - SUBJECT, SUBJECT / 2.0 - 20.0];
        let line = div().ml(px(-EDGE)).gap(px(SUBJECT_GAP)).children(cards);
        let strip = self.strip.view(("subjects", index), line, size, window, cx);
        div().pt_6().flex().flex_col().gap_2().child(header).children(note).child(strip)
    }
}

impl SubjectView {
    fn view(&self, index: usize, on_open: &OnOpen, theme: &Theme, cx: &Context<WatchPage>) -> Stateful<Div> {
        let picture = self.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
        let small = |text: SharedString| {
            div()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(theme.text_secondary)
                .child(text)
        };
        let content = |card: Stateful<Div>| {
            card.w(px(SUBJECT))
                .flex_none()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().w_full().h(px(SUBJECT)).rounded(px(RADIUS)).bg(theme.chip).children(picture.map(
                    |picture| img(picture).size_full().aspect_square().rounded(px(RADIUS)).object_fit(ObjectFit::Cover),
                )))
                .child(div().line_clamp(2).text_ellipsis().font_weight(FontWeight::MEDIUM).child(self.title.clone()))
                .children(self.subtitle.clone().map(small))
                .children(self.detail.clone().map(small))
        };
        match &self.target {
            Some(target) => content(focusable(("subject", index), theme).rounded(px(RADIUS + 2.0)))
                .on_click(opens(target, on_open))
                .on_mouse_down(MouseButton::Right, asks(target, cx)),
            None => content(div().id(("subject", index))),
        }
    }
}

impl CreatorView {
    fn view(&self, cards: &InfoCards, theme: &Theme, cx: &Context<WatchPage>) -> Div {
        let is_hidden = is_hidden_channel(self.channel.as_ref(), cx);
        let photo = self.avatar.as_ref().filter(|_| !is_hidden);
        let picture = (!hides(Part::ChannelPictures, cx)).then(|| avatar(photo, CREATOR_PICTURE, theme));
        let subscribers = self.subscribers.clone().filter(|_| !hides_counts(cx) && !is_hidden);
        let name = div()
            .min_w_0()
            .child(div().truncate().text_size(px(16.0)).line_height(px(22.0)).headline().child(channel_label(
                &self.name,
                self.channel.as_ref(),
                cx,
            )))
            .children(subscribers.map(|count| {
                div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(count)
            }));
        let header = focusable("creator", theme)
            .ml(px(-EDGE))
            .self_start()
            .max_w_full()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .children(picture)
            .child(name)
            .when_some(self.channel.clone(), |header, id| {
                let asked = id.clone();
                header
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(PageEvent::Go(Place::channel(id.to_string())));
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            cx.emit(PageEvent::Menu(ContextMenu::channel(event.position, &asked)));
                        }),
                    )
            });
        let has_cards = !hides(Part::InfoCards, cx) && !cards.is_empty(cx);
        let rows = has_cards.then(|| div().py_1().flex().flex_col().gap_4().children(cards.rows(theme, cx)));
        let videos = self.videos.as_ref().zip(self.channel.clone()).map(|(page, id)| {
            let tab = page.params.clone();
            pill("creator-videos", theme)
                .child(Icon::PlayOutline.view(20.0, theme.text))
                .child(page.label.clone())
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(PageEvent::Go(Place::Channel { id: id.to_string(), tab: tab.clone() }));
                }))
        });
        let about = self.about.as_ref().zip(self.channel.clone()).map(|(page, id)| {
            pill("creator-about", theme).child(Icon::Account.view(20.0, theme.text)).child(page.label.clone()).on_click(
                cx.listener(move |_, _, _, cx| {
                    cx.set_global(ShowAbout);
                    cx.emit(PageEvent::Go(Place::channel(id.to_string())));
                }),
            )
        });
        let links = self.links.iter().filter(|_| !is_hidden).enumerate().map(|(index, link)| link.view(index, theme));
        let has_buttons = videos.is_some() || about.is_some() || !self.links.is_empty();
        let buttons =
            has_buttons.then(|| div().flex().flex_wrap().gap_2().children(videos).children(about).children(links));
        div().pt_6().flex().flex_col().gap_3().child(header).children(rows).children(buttons)
    }
}

impl LinkView {
    fn view(&self, index: usize, theme: &Theme) -> Stateful<Div> {
        let url = self.url.clone();
        outlined(("creator-link", index), theme)
            .children(self.icon.clone().map(|icon| img(icon).flex_none().size(px(LINK_ICON))))
            .child(self.title.clone())
            .child(Icon::External.view(LINK_ICON, theme.text_secondary))
            .on_click(move |_, _, cx| open_in_browser(&url, cx))
    }
}
