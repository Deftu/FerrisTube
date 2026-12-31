use std::mem::replace;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_wasm::{Action, Look, Marker, Part, Picture, Row, Shown, ShownCard, TextStyle};
use gpui::{App, Image, ImageFormat, SharedString};
use url::Url;

pub type Parts = Rc<[PartView]>;

// What one extension shows, ready to draw.
#[derive(Default)]
pub struct Shows {
    pub cards: Vec<Rc<CardView>>,
    pub markers: Rc<[MarkerView]>,
    from: Shown,
    pictures: Vec<Arc<Image>>,
}

pub struct CardView {
    pub id: SharedString,
    pub title: SharedString,
    pub parts: Parts,
    from: ShownCard,
}

pub struct MarkerView {
    pub start: f64,
    pub end: Option<f64>,
    pub label: SharedString,
    pub colour: u32,
}

pub enum PartView {
    Text { text: SharedString, style: TextStyle },
    Picture { image: Arc<Image>, description: SharedString },
    Rows(Rc<[RowView]>),
    Progress { label: SharedString, value: Option<f32> },
    // A link is a button that looks like one.
    Button { label: SharedString, act: Act, is_link: bool },
}

pub struct RowView {
    pub title: SharedString,
    pub detail: Option<SharedString>,
    pub act: Option<Act>,
    pub is_current: bool,
}

// What a press does.
#[derive(Clone)]
pub enum Act {
    Tell(SharedString),
    GoTo(f64),
    // With the name of the site, so that nobody is led somewhere without knowing.
    Open { address: SharedString, site: SharedString },
}

impl Shows {
    // Only makes again what is new. Returns whether anything is.
    pub fn update(&mut self, shown: Shown, cx: &mut App) -> bool {
        if self.from == shown {
            return false;
        }
        let cards = shown.cards.iter().map(|card| {
            let known = self.cards.iter().find(|known| Arc::ptr_eq(&known.from.card, &card.card));
            known.cloned().unwrap_or_else(|| Rc::new(CardView::new(card)))
        });
        self.cards = cards.collect();
        if !Arc::ptr_eq(&self.from.markers, &shown.markers) {
            self.markers = shown.markers.iter().map(MarkerView::new).collect();
        }
        self.from = shown;
        self.keep_pictures(cx);
        true
    }

    // GPUI keeps an unpacked picture until it's told that nobody needs it any more.
    fn keep_pictures(&mut self, cx: &mut App) {
        let parts = self.cards.iter().flat_map(|card| card.parts.iter());
        let pictures: Vec<_> = parts
            .filter_map(|part| match part {
                PartView::Picture { image, .. } => Some(image.clone()),
                _ => None,
            })
            .collect();
        pictures.iter().for_each(|picture| picture.claim_asset(cx));
        for picture in replace(&mut self.pictures, pictures) {
            picture.release_asset(cx);
        }
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.update(Shown::default(), cx);
    }
}

impl CardView {
    fn new(shown: &ShownCard) -> Self {
        let card = &shown.card;
        // The one for the corner of the video is short, and a phone has no room on the video.
        let beside = card.looks.iter().find_map(|look| match look {
            Look::Beside(parts) => Some(parts),
            Look::Corner(_) => None,
        });
        let corner = || {
            card.looks.iter().find_map(|look| match look {
                Look::Corner(parts) => Some(parts),
                Look::Beside(_) => None,
            })
        };
        let parts = beside.or_else(corner).map_or_else(Parts::default, |parts| views(parts));
        let (id, title) = (card.id.clone().into(), card.title.clone().into());
        Self { id, title, parts, from: shown.clone() }
    }
}

impl MarkerView {
    fn new(marker: &Marker) -> Self {
        let Marker { start, end, label, colour } = marker;
        Self { start: *start, end: *end, label: label.clone().into(), colour: *colour }
    }
}

impl Act {
    fn new(action: &Action) -> Self {
        match action {
            Action::Tell(text) => Self::Tell(text.clone().into()),
            Action::GoTo(time) => Self::GoTo(*time),
            Action::Open(address) => Self::open(address),
        }
    }

    fn open(address: &str) -> Self {
        let site = Url::parse(address).ok().and_then(|address| Some(address.host_str()?.to_owned()));
        Self::Open { address: address.to_owned().into(), site: site.unwrap_or_default().into() }
    }

    pub fn site(&self) -> Option<&SharedString> {
        match self {
            Self::Open { site, .. } => Some(site),
            _ => None,
        }
    }
}

fn views(parts: &[Part]) -> Parts {
    let view = |part: &Part| match part {
        Part::Text(text) => PartView::Text { text: text.text.clone().into(), style: text.style },
        Part::Picture(picture) => {
            PartView::Picture { image: image(picture), description: picture.description.clone().into() }
        }
        Part::Rows(rows) => PartView::Rows(rows.iter().map(row).collect()),
        Part::Progress(progress) => {
            PartView::Progress { label: progress.label.clone().into(), value: progress.value.map(|value| value as f32) }
        }
        Part::Button(button) => {
            PartView::Button { label: button.label.clone().into(), act: Act::new(&button.action), is_link: false }
        }
        Part::Link(link) => {
            PartView::Button { label: link.label.clone().into(), act: Act::open(&link.address), is_link: true }
        }
    };
    parts.iter().map(view).collect()
}

fn row(row: &Row) -> RowView {
    RowView {
        title: row.title.clone().into(),
        detail: row.detail.clone().map(Into::into),
        act: row.action.as_ref().map(Act::new),
        is_current: row.is_current,
    }
}

// The kind was checked before. The first byte tells which one it is.
fn image(picture: &Picture) -> Arc<Image> {
    let format = match picture.data.first() {
        Some(0x89) => ImageFormat::Png,
        Some(0xff) => ImageFormat::Jpeg,
        _ => ImageFormat::Webp,
    };
    Arc::new(Image::from_bytes(format, picture.data.clone()))
}
