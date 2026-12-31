use std::rc::Rc;

use ferristube_innertube::{
    Album, Creator, CreatorLink, DescriptionSection, Making, RichText, SubjectEntry, Subjects, Target,
};
use ferristube_tidy::Part;
use ferristube_ui::fonts::Headline;
use ferristube_ui::icons::Icon;
use ferristube_ui::images::picture as local_or_web;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FontWeight, ImageSource, ObjectFit, Role, ScrollHandle,
    SharedString, Stateful, Window, div, img, linear_color_stop, linear_gradient, px,
};

use super::Watch;
use super::description::SIDE;
use super::details::Creator as Maker;
use crate::destination::Destination;
use crate::letters::Grows;
use crate::press::Touchable;
use crate::tools::hides;
use crate::video_row::avatar;

// All guessed: nobody has measured this part of YouTube's app.
const ALBUM: f32 = 160.0;
const SUBJECT: f32 = 128.0;
const BETWEEN_SUBJECTS: f32 = 12.0;
const RADIUS: f32 = 12.0;
const PERSON: f32 = 44.0;
const PERSON_ROW: f32 = 60.0;
const BUTTON: f32 = 36.0;
const NOTE: f32 = 40.0;

// What the description shows below its text, in YouTube's order: the music, the people and the channel.
#[derive(Default)]
pub struct Sections {
    making: Option<Making>,
    sections: Vec<Section>,
    // Where the one whose note is open is among them.
    open_note: Option<usize>,
}

enum Section {
    Album(AlbumView),
    Subjects(SubjectsView),
    Creator(Box<CreatorView>),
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
    entries: Vec<SubjectView>,
    scroll: ScrollHandle,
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
    subscribers: Option<SharedString>,
    avatar: Option<ImageSource>,
    channel: Option<Destination>,
    videos: Option<(SharedString, Destination)>,
    links: Vec<(SharedString, Target)>,
}

impl Sections {
    pub fn new(found: Vec<DescriptionSection>, making: Option<Making>) -> Self {
        Self { making, sections: found.into_iter().filter_map(Section::new).collect(), open_note: None }
    }
}

impl Section {
    // The page has buttons for the chapters and the transcript.
    fn new(found: DescriptionSection) -> Option<Self> {
        Some(match found {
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
                entries: entries.into_iter().map(Into::into).collect(),
                scroll: ScrollHandle::new(),
            }),
            DescriptionSection::Creator(creator) => Self::Creator(Box::new(creator.into())),
            DescriptionSection::Summary(_)
            | DescriptionSection::Making
            | DescriptionSection::Chapters
            | DescriptionSection::Transcript => return None,
        })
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
        let id = creator.channel_id;
        let videos = creator.videos.zip(id.clone());
        Self {
            name: creator.name.into(),
            subscribers: creator.subscribers.map(Into::into),
            avatar: creator.avatar.map(Into::into),
            channel: id.map(Destination::channel),
            videos: videos.map(|(page, id)| (page.label.into(), Destination::Channel { id, tab: page.params })),
            links: creator
                .links
                .into_iter()
                .map(|CreatorLink { title, url, .. }| (title.into(), Target::Web(url)))
                .collect(),
        }
    }
}

impl Watch {
    pub(super) fn render_sections(&self, on_open: &OnOpen, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.global::<Theme>();
        let making = self.sections.making.as_ref().map(|making| render_making(making, on_open, theme));
        let several = self.render_makers(theme, cx);
        let has_several = several.is_some();
        let render = |(index, section): (usize, &Section)| {
            Some(match section {
                Section::Album(album) if !hides(Part::Subjects, cx) => {
                    album.view(on_open, theme, cx).into_any_element()
                }
                Section::Subjects(subjects) if !hides(Part::Subjects, cx) => {
                    self.render_subjects(index, subjects, on_open, theme, cx).into_any_element()
                }
                Section::Creator(creator) if !hides(Part::CreatorLinks, cx) => {
                    self.render_creator(creator, !has_several, on_open, theme, cx).into_any_element()
                }
                _ => return None,
            })
        };
        let sections = self.sections.sections.iter().enumerate().filter_map(render);
        making.into_iter().chain(several).map(IntoElement::into_any_element).chain(sections).collect()
    }

    fn goes(to: &Destination, cx: &Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let to = to.clone();
        cx.listener(move |this, _, _, cx| this.go_to(to.clone(), cx))
    }

    // Everyone, for a video that several channels made together.
    fn render_makers(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let makers = self.details.as_ref().map(|details| &details.creators).filter(|makers| makers.len() > 1)?;
        let rows = makers.iter().enumerate().map(|(index, Maker { id, name, avatar: picture, .. })| {
            person(("maker", index).into(), name, None, picture.clone(), theme)
                .on_click(Self::goes(&Destination::channel(id.as_str()), cx))
        });
        Some(div().child(heading("Channels".into())).children(rows))
    }

    fn render_subjects(
        &self,
        index: usize,
        subjects: &SubjectsView,
        on_open: &OnOpen,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let has_note = !subjects.note.text.is_empty();
        let is_open = self.sections.open_note == Some(index);
        let info = has_note.then(|| {
            div()
                .id(("about-subjects", index))
                .role(Role::Button)
                .aria_label("About this list")
                .aria_expanded(is_open)
                .flex_none()
                .size(px(NOTE))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .lights_up(theme)
                .child(Icon::Info.view(20.0, theme.text_secondary))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let open = &mut this.sections.open_note;
                    *open = if *open == Some(index) { None } else { Some(index) };
                    cx.notify();
                }))
        });
        let words = div().min_w_0().flex_1().child(heading(subjects.title.clone())).children(
            subjects.subtitle.clone().map(|subtitle| {
                div().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(subtitle)
            }),
        );
        let note = (has_note && is_open).then(|| {
            let note = rich_text(("subjects-note", index).into(), &subjects.note, on_open.clone());
            div().p_3().rounded(px(RADIUS)).bg(theme.chip).text_size(px(12.0)).line_height(px(18.0)).child(note)
        });
        let cards = subjects.entries.iter().enumerate().map(|(at, entry)| entry.view(at, on_open, theme, cx));
        // The strip goes on to both edges of the screen.
        let strip = div()
            .id(("subjects", index))
            .mx(px(-SIDE))
            .px(px(SIDE))
            .flex()
            .gap(px(BETWEEN_SUBJECTS))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&subjects.scroll)
            .children(cards);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().items_center().child(words).children(info))
            .children(note)
            .child(strip)
    }

    fn render_creator(
        &self,
        creator: &CreatorView,
        has_name: bool,
        on_open: &OnOpen,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let name = has_name.then(|| {
            let row =
                person("creator".into(), &creator.name, creator.subscribers.clone(), creator.avatar.clone(), theme);
            row.when_some(creator.channel.as_ref(), |row, channel| row.on_click(Self::goes(channel, cx)))
        });
        let videos = creator.videos.as_ref().map(|(label, to)| {
            button("creator-videos".into(), label.clone(), theme)
                .child(Icon::PlayOutline.view(20.0, theme.text))
                .child(label.clone())
                .on_click(Self::goes(to, cx))
        });
        let links = creator.links.iter().enumerate().map(|(index, (title, target))| {
            button(("creator-link", index).into(), title.clone(), theme)
                .role(Role::Link)
                .child(div().min_w_0().truncate().child(title.clone()))
                .child(Icon::External.view(16.0, theme.text_secondary))
                .on_click(opens(target, on_open))
        });
        let buttons: Vec<_> = videos.into_iter().chain(links).collect();
        let cards = if hides(Part::InfoCards, cx) { Vec::new() } else { self.info_card_rows(cx) };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(name)
            .when(!cards.is_empty(), |section| section.child(div().mx(px(-SIDE)).children(cards)))
            .when(!buttons.is_empty(), |section| section.child(div().flex().flex_wrap().gap_2().children(buttons)))
    }
}

impl AlbumView {
    fn view(&self, on_open: &OnOpen, theme: &Theme, cx: &App) -> Stateful<Div> {
        let picture = self.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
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
        let title = div().w_full().line_clamp(2).text_ellipsis().text_size(px(18.0)).line_height(px(24.0)).headline();
        let artist = self.artist.clone().map(|artist| {
            let line = div().w_full().truncate().text_size(px(14.0)).line_height(px(20.0));
            line.text_color(white(0.7)).font_weight(FontWeight::MEDIUM).child(artist)
        });
        div()
            .id("album")
            .role(Role::Button)
            .aria_label(self.title.clone())
            .relative()
            .w_full()
            .tall(ALBUM)
            .overflow_hidden()
            .rounded(px(RADIUS))
            .bg(theme.chip)
            .text_color(white(1.0))
            .children(picture.map(|picture| {
                img(picture).absolute().inset_0().size_full().rounded(px(RADIUS)).object_fit(ObjectFit::Cover)
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p_3()
                    .flex()
                    .flex_col()
                    .items_start()
                    .rounded(px(RADIUS))
                    .bg(shade)
                    .children(label)
                    .child(div().flex_1())
                    .child(title.child(self.title.clone()))
                    .children(artist),
            )
            .lights_up_in(white(1.0))
            .on_click(opens(&self.target, on_open))
    }
}

impl SubjectView {
    fn view(&self, index: usize, on_open: &OnOpen, theme: &Theme, cx: &App) -> Stateful<Div> {
        let picture = self.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
        let small = |text: SharedString| {
            div()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(text)
        };
        let title = div().line_clamp(2).text_ellipsis().text_size(px(14.0)).line_height(px(20.0));
        div()
            .id(("subject", index))
            .aria_label(self.title.clone())
            .flex_none()
            .w(px(SUBJECT))
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(RADIUS))
            .child(div().size(px(SUBJECT)).rounded(px(RADIUS)).bg(theme.chip).children(picture.map(|picture| {
                img(picture).size_full().aspect_square().rounded(px(RADIUS)).object_fit(ObjectFit::Cover)
            })))
            .child(title.font_weight(FontWeight::MEDIUM).child(self.title.clone()))
            .children(self.subtitle.clone().map(small))
            .children(self.detail.clone().map(small))
            .when_some(self.target.as_ref(), |card, target| {
                card.role(Role::Button).lights_up(theme).on_click(opens(target, on_open))
            })
    }
}

fn opens(target: &Target, on_open: &OnOpen) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (target, on_open) = (target.clone(), Rc::clone(on_open));
    move |_, window, cx| on_open(&target, window, cx)
}

// Where the video comes from, such as from an AI.
fn render_making(making: &Making, on_open: &OnOpen, theme: &Theme) -> Div {
    let title = making.title.clone().map(|title| div().font_weight(FontWeight::MEDIUM).child(title));
    let text = |id: &'static str, text: &RichText| {
        (!text.text.is_empty()).then(|| rich_text(id.into(), text, on_open.clone()))
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .child(heading(making.heading.clone().into()))
        .children(title)
        .child(
            div()
                .text_color(theme.text_secondary)
                .children(text("making", &making.text))
                .children(text("making-credit", &making.credit)),
        )
}

fn heading(text: SharedString) -> Div {
    div().text_size(px(18.0)).line_height(px(24.0)).font_weight(FontWeight::BOLD).child(text)
}

fn person(
    id: ElementId,
    name: &SharedString,
    line: Option<SharedString>,
    picture: Option<ImageSource>,
    theme: &Theme,
) -> Stateful<Div> {
    let words = div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight::MEDIUM)
                .child(name.clone()),
        )
        .children(line.map(|line| {
            div().truncate().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(line)
        }));
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .mx(px(-SIDE))
        .px(px(SIDE))
        .tall(PERSON_ROW)
        .flex()
        .items_center()
        .gap_3()
        .ripples(theme)
        .child(avatar(picture, PERSON, theme))
        .child(words)
}

fn button(id: ElementId, label: SharedString, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .max_w_full()
        .tall(BUTTON)
        .px(px(14.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
}
