use std::ops::Range;
use std::rc::Rc;

use ferristube_innertube::{ChatEmoji, ChatPart, ChatText, Target};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Div, ElementId, FontStyle, FontWeight, HighlightStyle, Hsla,
    InteractiveText, ObjectFit, Pixels, SharedString, StyledText, Window, canvas, div, img, point, px,
};

use crate::icons::Icon;
use crate::rich_text::OnOpen;

pub const TEXT: f32 = 13.0;
pub const LINE: f32 = 20.0;
// With pictures in it.
const TALL_LINE: f32 = 24.0;
const EMOJI: f32 = 24.0;
const BADGE: f32 = 16.0;
// Wide enough for the picture that is drawn over them.
const EMOJI_ROOM: &str = "\u{2003}\u{2003}";
const BADGE_ROOM: &str = "\u{2003}\u{2005}\u{200a}";

// Text with small pictures in it. Cheap to clone.
#[derive(Clone, Default)]
pub struct Line {
    text: SharedString,
    styles: Rc<[(Range<usize>, HighlightStyle)]>,
    pictures: Rc<[(usize, Picture)]>,
    links: Rc<[(Range<usize>, Target)]>,
    is_tall: bool,
}

#[derive(Clone)]
pub enum Picture {
    Emoji(SharedString),
    Badge(SharedString),
    Icon(Icon, Hsla),
}

#[derive(Default)]
pub struct LineBuilder {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    pictures: Vec<(usize, Picture)>,
    links: Vec<(Range<usize>, Target)>,
    is_tall: bool,
}

impl Picture {
    // Stands in the text where the picture goes.
    fn room(&self) -> &'static str {
        match self {
            Self::Emoji(_) => EMOJI_ROOM,
            Self::Badge(_) | Self::Icon(..) => BADGE_ROOM,
        }
    }

    fn size(&self) -> f32 {
        match self {
            Self::Emoji(_) => EMOJI,
            Self::Badge(_) | Self::Icon(..) => BADGE,
        }
    }

    fn view(&self) -> AnyElement {
        match self {
            Self::Emoji(url) | Self::Badge(url) => {
                img(url.clone()).size(px(self.size())).object_fit(ObjectFit::Contain).into_any_element()
            }
            Self::Icon(icon, color) => icon.view(BADGE, *color).into_any_element(),
        }
    }
}

impl LineBuilder {
    pub fn text(&mut self, text: &str, style: HighlightStyle) -> &mut Self {
        let start = self.text.len();
        self.text.push_str(text);
        if style != HighlightStyle::default() && !text.is_empty() {
            self.styles.push((start..self.text.len(), style));
        }
        self
    }

    pub fn picture(&mut self, picture: Picture) -> &mut Self {
        let room = picture.room();
        self.is_tall |= matches!(picture, Picture::Emoji(_));
        self.pictures.push((self.text.len(), picture));
        self.text.push_str(room);
        self
    }

    fn emoji(&mut self, emoji: &ChatEmoji, style: HighlightStyle) {
        match &emoji.picture {
            Some(picture) if emoji.is_custom => {
                self.picture(Picture::Emoji(picture.clone().into()));
            }
            _ if emoji.is_custom => {
                self.text(emoji.shortcuts.first().map_or("", String::as_str), style);
            }
            _ => {
                self.text(&emoji.id, style);
            }
        }
    }

    pub fn chat_text(&mut self, text: &ChatText, style: HighlightStyle, link: Hsla) -> &mut Self {
        for part in &text.parts {
            match part {
                ChatPart::Emoji(emoji) => self.emoji(emoji, style),
                ChatPart::Text { text, is_bold, is_italic, link: target } => {
                    let start = self.text.len();
                    let style = HighlightStyle {
                        font_weight: if *is_bold { Some(FontWeight::BOLD) } else { style.font_weight },
                        font_style: if *is_italic { Some(FontStyle::Italic) } else { style.font_style },
                        color: if target.is_some() { Some(link) } else { style.color },
                        ..style
                    };
                    self.text(text, style);
                    if let Some(target) = target {
                        self.links.push((start..self.text.len(), target.clone()));
                    }
                }
            }
        }
        self
    }

    pub fn build(&mut self) -> Line {
        let Self { text, styles, pictures, links, is_tall } = std::mem::take(self);
        Line { text: text.into(), styles: styles.into(), pictures: pictures.into(), links: links.into(), is_tall }
    }
}

impl Line {
    pub fn plain(text: &ChatText, link: Hsla) -> Self {
        LineBuilder::default().chat_text(text, HighlightStyle::default(), link).build()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn has_links(&self) -> bool {
        !self.links.is_empty()
    }

    pub fn view(&self, id: impl Into<ElementId>, on_open: &OnOpen) -> Div {
        let text = StyledText::new(self.text.clone()).with_highlights(self.styles.iter().cloned());
        let layout = text.layout().clone();
        let text = if self.links.is_empty() {
            text.into_any_element()
        } else {
            let (links, on_open) = (self.links.clone(), on_open.clone());
            let ranges = links.iter().map(|(range, _)| range.clone()).collect();
            let open = move |index: usize, window: &mut Window, cx: &mut App| {
                if let Some((_, target)) = links.get(index) {
                    on_open(target, window, cx);
                }
            };
            InteractiveText::new(id, text).on_click(ranges, open).into_any_element()
        };
        let pictures = self.pictures.clone();
        let place = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let line = layout.line_height();
            let views = pictures.iter().filter_map(|(index, picture)| {
                let at = layout.position_for_range(&(*index..*index + picture.room().len()))?;
                let side = px(picture.size());
                let mut view = picture.view();
                view.prepaint_as_root(point(at.x, at.y + (line - side) / 2.0), AvailableSpace::min_size(), window, cx);
                Some(view)
            });
            views.collect::<Vec<_>>()
        };
        let has_pictures = !self.pictures.is_empty();
        div().relative().line_height(px(if self.is_tall { TALL_LINE } else { LINE })).child(text).when(
            has_pictures,
            |line| {
                let paint = |_, views: Vec<AnyElement>, window: &mut Window, cx: &mut App| {
                    views.into_iter().for_each(|mut view| view.paint(window, cx));
                };
                line.child(canvas(place, paint).absolute().inset_0())
            },
        )
    }
}
