use std::rc::Rc;

use ferristube_innertube::{DescriptionSection, Making, RichText, Summary, Target};
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::fonts::Headline;
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::{Theme, black, white};
use ferristube_ui::{AlbumView, CreatorView, SubjectView, SubjectsView};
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
    Summary(SummaryView),
    Album(AlbumView),
    Subjects(SubjectsView, ScrollHandle),
    Creator(Box<CreatorView>),
}

// YouTube's AI summary of a video. It always says what it is, open or not.
struct SummaryView {
    title: SharedString,
    text: SharedString,
    note: Option<SharedString>,
    help: Option<String>,
    is_open: bool,
}

impl From<Summary> for SummaryView {
    fn from(summary: Summary) -> Self {
        Self {
            title: summary.title.into(),
            text: summary.text.into(),
            note: summary.note.map(Into::into),
            help: summary.help,
            is_open: false,
        }
    }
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
            DescriptionSection::Album(album) => Self::Album(album.into()),
            DescriptionSection::Subjects(subjects) => Self::Subjects(subjects.into(), ScrollHandle::new()),
            DescriptionSection::Creator(creator) => Self::Creator(Box::new(creator.into())),
            DescriptionSection::Summary(summary) => Self::Summary(summary.into()),
            DescriptionSection::Making | DescriptionSection::Chapters | DescriptionSection::Transcript => return None,
        })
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
                Section::Summary(summary) if !hides(Part::Summaries, cx) => {
                    render_summary(index, summary, on_open, theme, cx).into_any_element()
                }
                Section::Album(album) if !hides(Part::Subjects, cx) => {
                    render_album(album, on_open, theme, cx).into_any_element()
                }
                Section::Subjects(subjects, scroll) if !hides(Part::Subjects, cx) => {
                    self.render_subjects(index, subjects, scroll, on_open, theme, cx).into_any_element()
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

    fn toggle_summary(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(Section::Summary(summary)) = self.sections.sections.get_mut(index) {
            summary.is_open = !summary.is_open;
            cx.notify();
        }
    }

    fn goes(to: Destination, cx: &Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _, _, cx| this.go_to(to.clone(), cx))
    }

    // Everyone, for a video that several channels made together.
    fn render_makers(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let makers = self.details.as_ref().map(|details| &details.creators).filter(|makers| makers.len() > 1)?;
        let rows = makers.iter().enumerate().map(|(index, Maker { id, name, avatar: picture, .. })| {
            person(("maker", index).into(), name, None, picture.clone(), theme)
                .on_click(Self::goes(Destination::channel(id.as_str()), cx))
        });
        Some(div().child(heading(text::watch::MAKERS.get().into())).children(rows))
    }

    fn render_subjects(
        &self,
        index: usize,
        subjects: &SubjectsView,
        scroll: &ScrollHandle,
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
                .aria_label(text::watch::ABOUT_LIST.get())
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
        let cards =
            subjects.entries.iter().enumerate().map(|(at, entry)| render_subject(entry, at, on_open, theme, cx));
        // The strip goes on to both edges of the screen.
        let strip = div()
            .id(("subjects", index))
            .mx(px(-SIDE))
            .px(px(SIDE))
            .flex()
            .gap(px(BETWEEN_SUBJECTS))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(scroll)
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
            row.when_some(creator.channel.as_ref(), |row, channel| {
                row.on_click(Self::goes(Destination::channel(channel.as_str()), cx))
            })
        });
        let videos = creator.videos.as_ref().zip(creator.channel.as_ref()).map(|(page, channel)| {
            let to = Destination::Channel { id: channel.to_string(), tab: page.params.clone() };
            button("creator-videos".into(), page.label.clone(), theme)
                .child(Icon::PlayOutline.view(20.0, theme.text))
                .child(page.label.clone())
                .on_click(Self::goes(to, cx))
        });
        let links = creator.links.iter().enumerate().map(|(index, link)| {
            button(("creator-link", index).into(), link.title.clone(), theme)
                .role(Role::Link)
                .child(div().min_w_0().truncate().child(link.title.clone()))
                .child(Icon::External.view(16.0, theme.text_secondary))
                .on_click(opens(&Target::Web(link.url.to_string()), on_open))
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

fn render_summary(index: usize, summary: &SummaryView, on_open: &OnOpen, theme: &Theme, cx: &Context<Watch>) -> Div {
    let is_open = summary.is_open;
    let arrow = if is_open { Icon::ExpandLess } else { Icon::ExpandMore };
    let title = div()
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .child(Icon::Summary.view(20.0, theme.text))
        .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(summary.title.clone()))
        .child(arrow.view(24.0, theme.text));
    let start = div().w_full().truncate().text_color(theme.text_secondary).child(summary.text.clone());
    let head = div()
        .id(("summary", index))
        .role(Role::Button)
        .aria_label(summary.title.clone())
        .aria_expanded(is_open)
        .w_full()
        .p_3()
        .flex()
        .flex_col()
        .gap_1()
        .rounded(px(RADIUS))
        .ripples(theme)
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_summary(index, cx)))
        .child(title)
        .when(!is_open, |head| head.child(start));
    let note = summary.note.clone().map(|note| {
        let line = div().id("summary-note").flex().items_center().gap_1().text_size(px(12.0)).line_height(px(18.0));
        let line = line.text_color(theme.text_secondary).child(div().min_w_0().child(note.clone()));
        match summary.help.clone() {
            Some(url) => line
                .role(Role::Link)
                .aria_label(note)
                .child(Icon::External.view(14.0, theme.text_secondary))
                .on_click(opens(&Target::Web(url), on_open)),
            None => line,
        }
    });
    let body = is_open.then(|| {
        div().px_3().pb_3().flex().flex_col().items_start().gap_2().children(note).child(summary.text.clone())
    });
    div()
        .w_full()
        .rounded(px(RADIUS))
        .bg(theme.chip)
        .text_size(px(14.0))
        .line_height(px(20.0))
        .child(head)
        .children(body)
}

fn render_album(album: &AlbumView, on_open: &OnOpen, theme: &Theme, cx: &App) -> Stateful<Div> {
    let picture = album.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
    let shade = linear_gradient(180.0, linear_color_stop(black(0.3), 0.0), linear_color_stop(black(0.8), 1.0));
    let label = album.label.clone().map(|label| {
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
    let artist = album.artist.clone().map(|artist| {
        let line = div().w_full().truncate().text_size(px(14.0)).line_height(px(20.0));
        line.text_color(white(0.7)).font_weight(FontWeight::MEDIUM).child(artist)
    });
    div()
        .id("album")
        .role(Role::Button)
        .aria_label(album.title.clone())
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
                .child(title.child(album.title.clone()))
                .children(artist),
        )
        .lights_up_in(white(1.0))
        .on_click(opens(&album.target, on_open))
}

fn render_subject(subject: &SubjectView, index: usize, on_open: &OnOpen, theme: &Theme, cx: &App) -> Stateful<Div> {
    let picture = subject.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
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
        .aria_label(subject.title.clone())
        .flex_none()
        .w(px(SUBJECT))
        .flex()
        .flex_col()
        .gap_1()
        .rounded(px(RADIUS))
        .child(div().size(px(SUBJECT)).rounded(px(RADIUS)).bg(theme.chip).children(
            picture.map(|picture| {
                img(picture).size_full().aspect_square().rounded(px(RADIUS)).object_fit(ObjectFit::Cover)
            }),
        ))
        .child(title.font_weight(FontWeight::MEDIUM).child(subject.title.clone()))
        .children(subject.subtitle.clone().map(small))
        .children(subject.detail.clone().map(small))
        .when_some(subject.target.as_ref(), |card, target| {
            card.role(Role::Button).lights_up(theme).on_click(opens(target, on_open))
        })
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
