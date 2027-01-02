use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::{Link, RichText, TextEmoji};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, HighlightStyle, ObjectFit, Pixels, SharedString, StyledText, TextLayout,
    Window, canvas, div, img, point,
};

use crate::fonts::{PICTURE, PICTURES};
use crate::images::picture;

// Of a letter's size, as on YouTube.
const SIZE: f32 = 16.0 / 14.0;

// The text alone, without links and nothing to select, for a card that is a button.
#[derive(IntoElement)]
pub struct PlainText(RichText);

pub fn plain_text(text: &RichText) -> PlainText {
    PlainText(RichText { links: Arc::default(), ..text.clone() })
}

impl RenderOnce for PlainText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(text) = self;
        let Some(pictured) = Pictured::new(&text, window, cx) else {
            return div().child(SharedString::from(text.text));
        };
        let text = pictured.styled(text.text.into(), HighlightStyle::default());
        let emojis = pictures(text.layout().clone(), pictured.places, window);
        div().child(text).child(emojis)
    }
}

// Where a picture goes in the text, and its address.
type Places = Rc<[(Range<usize>, SharedString)]>;

// A text whose emojis are pictures. Each of them has one wide and empty letter, which stands for its name.
pub(crate) struct Pictured {
    pub text: SharedString,
    // As they are in `text`.
    pub links: Arc<[Link]>,
    pub places: Places,
    pub spoken: SharedString,
    parts: Rc<[(Range<usize>, Range<usize>)]>,
}

impl Pictured {
    // Nothing for a text without any, or if none of them loads. Their names show then.
    pub fn new(rich: &RichText, window: &mut Window, cx: &mut App) -> Option<Self> {
        let mut is_there = |emoji: &&TextEmoji| !picture(emoji.picture.clone()).has_failed(window, cx);
        let emojis: Vec<_> = rich.emojis.iter().filter(&mut is_there).collect();
        if emojis.is_empty() {
            return None;
        }

        let (mut text, mut spoken) = (String::with_capacity(rich.text.len()), String::with_capacity(rich.text.len()));
        let (mut places, mut parts) = (Vec::with_capacity(emojis.len()), Vec::with_capacity(emojis.len()));
        let mut from = 0;
        for emoji in emojis {
            let before = rich.text.get(from..emoji.range.start)?;
            text.push_str(before);
            spoken.push_str(before);
            let place = text.len()..text.len() + PICTURE.len();
            text.push_str(PICTURE);
            // Names without a space between them would be read as one word.
            if !spoken.is_empty() && !spoken.ends_with(char::is_whitespace) {
                spoken.push(' ');
            }
            spoken.push_str(&emoji.label);
            from = emoji.range.end;
            if rich.text[from..].starts_with(char::is_alphanumeric) {
                spoken.push(' ');
            }
            places.push((place.clone(), SharedString::from(&emoji.picture)));
            parts.push((place, emoji.range.clone()));
        }
        text.push_str(&rich.text[from..]);
        spoken.push_str(&rich.text[from..]);

        let moved = |at: usize, inside: fn(&Range<usize>) -> usize| {
            let next = parts.partition_point(|(_, name)| name.end <= at);
            match (parts.get(next), next.checked_sub(1).map(|last| &parts[last])) {
                (Some((place, name)), _) if name.start < at => inside(place),
                (_, Some((place, name))) => place.end + (at - name.end),
                (_, None) => at,
            }
        };
        let links = rich.links.iter().map(|link| Link {
            range: moved(link.range.start, |place| place.start)..moved(link.range.end, |place| place.end),
            target: link.target.clone(),
        });
        let links = links.collect();
        Some(Self { text: text.into(), links, places: places.into(), spoken: spoken.into(), parts: parts.into() })
    }

    // `source` is the text with the names.
    pub fn styled(&self, source: SharedString, link: HighlightStyle) -> StyledText {
        let mut styles = Vec::with_capacity(self.links.len() + self.places.len());
        let mut places = self.places.iter().map(|(place, _)| place).peekable();
        // The letters of pictures need a style of their own to have another font, also inside a link.
        for own in self.links.iter().map(|link| &link.range) {
            let mut from = own.start;
            while let Some(place) = places.next_if(|place| place.start < own.end) {
                if from < place.start {
                    styles.push((from..place.start, link));
                }
                styles.push((place.clone(), HighlightStyle::default()));
                from = from.max(place.end);
            }
            if from < own.end {
                styles.push((from..own.end, link));
            }
        }
        styles.extend(places.map(|place| (place.clone(), HighlightStyle::default())));
        StyledText::new(self.text.clone())
            .with_highlights(styles)
            .with_font_family_overrides(self.places.iter().map(|(place, _)| (place.clone(), PICTURES.into())))
            .standing_for(source, self.parts.clone())
    }
}

// Goes over the text with this layout, as its sibling.
pub(crate) fn pictures(layout: TextLayout, places: Places, window: &Window) -> impl IntoElement {
    let side = window.text_style().font_size.to_pixels(window.rem_size()) * SIZE;
    let place = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let parts: Vec<_> = places.iter().enumerate().map(|(index, (place, _))| (place.clone(), index)).collect();
        let mut views = Vec::with_capacity(parts.len());
        layout.each_box_of(&parts, |letter, index| {
            let mut view = img(places[index].1.clone()).size(side).object_fit(ObjectFit::Contain).into_any_element();
            let corner = letter.center() - point(side / 2.0, side / 2.0);
            view.prepaint_as_root(corner, AvailableSpace::min_size(), window, cx);
            views.push(view);
        });
        views
    };
    let paint = |_: Bounds<Pixels>, views: Vec<AnyElement>, window: &mut Window, cx: &mut App| {
        views.into_iter().for_each(|mut view| view.paint(window, cx));
    };
    canvas(place, paint).absolute().inset_0()
}
