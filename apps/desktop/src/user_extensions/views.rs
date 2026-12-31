use std::mem::replace;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_wasm::{
    Action, Area, Look, Marker, Part, Picture, Row, Shown, ShownCard, Slot, Spot, TextStyle, Waypoint,
};
use gpui::{App, Image, ImageFormat, SharedString};
use url::Url;

use super::saved::CardPlace;

pub type Parts = Rc<[PartView]>;

// What one extension shows, ready to draw.
#[derive(Default)]
pub struct Shows {
    pub cards: Vec<Rc<CardView>>,
    pub spots: Rc<[SpotView]>,
    pub markers: Rc<[MarkerView]>,
    from: Shown,
    pictures: Vec<Arc<Image>>,
}

pub struct CardView {
    pub id: SharedString,
    pub title: SharedString,
    pub beside: Option<Parts>,
    pub corner: Option<Parts>,
    // Where it goes until the person moves it, if it has a place of its own.
    pub place: Option<CardPlace>,
    from: ShownCard,
}

pub struct SpotView {
    pub id: SharedString,
    pub title: SharedString,
    pub parts: Parts,
    path: Vec<Waypoint>,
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
            let is_it =
                |known: &&Rc<CardView>| Arc::ptr_eq(&known.from.card, &card.card) && known.from.slot == card.slot;
            let known = self.cards.iter().find(is_it);
            known.cloned().unwrap_or_else(|| Rc::new(CardView::new(card)))
        });
        self.cards = cards.collect();
        if !Arc::ptr_eq(&self.from.spots, &shown.spots) {
            self.spots = shown.spots.iter().map(SpotView::new).collect();
        }
        if !Arc::ptr_eq(&self.from.markers, &shown.markers) {
            self.markers = shown.markers.iter().map(MarkerView::new).collect();
        }
        self.from = shown;
        self.keep_pictures(cx);
        true
    }

    // GPUI keeps an unpacked picture until it's told that nobody needs it any more.
    fn keep_pictures(&mut self, cx: &mut App) {
        let looks = self.cards.iter().flat_map(|card| card.beside.iter().chain(&card.corner));
        let parts = looks.chain(self.spots.iter().map(|spot| &spot.parts)).flat_map(|parts| parts.iter());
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
        let (mut beside, mut corner) = (None, None);
        for look in &card.looks {
            match look {
                Look::Beside(parts) => beside = Some(views(parts)),
                Look::Corner(parts) => corner = Some(views(parts)),
            }
        }
        let place = shown.slot.map(|slot| if slot == Slot::Video { CardPlace::Video } else { CardPlace::Beside });
        let (id, title) = (card.id.clone().into(), card.title.clone().into());
        Self { id, title, beside, corner, place, from: shown.clone() }
    }
}

impl SpotView {
    fn new(spot: &Spot) -> Self {
        let (id, title) = (spot.id.clone().into(), spot.title.clone().into());
        Self { id, title, parts: views(&spot.parts), path: spot.path.clone() }
    }

    // Nothing while it isn't there.
    pub fn at(&self, time: f64) -> Option<Area> {
        let next = self.path.partition_point(|waypoint| waypoint.time <= time);
        let from = self.path.get(next.checked_sub(1)?)?;
        let Some(to) = self.path.get(next) else {
            let is_there = self.path.len() == 1 || from.time == time;
            return is_there.then_some(from.area);
        };
        let share = (time - from.time) / (to.time - from.time);
        let mix = |from: f64, to: f64| from + (to - from) * share;
        let (from, to) = (from.area, to.area);
        Some(Area {
            x: mix(from.x, to.x),
            y: mix(from.y, to.y),
            width: mix(from.width, to.width),
            height: mix(from.height, to.height),
        })
    }

    // Whether the next picture of the video needs it elsewhere.
    pub fn is_moving(&self, time: f64) -> bool {
        self.path.len() > 1 && self.at(time).is_some()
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
