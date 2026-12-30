use std::cell::{Cell, RefCell};
use std::mem::take;
use std::panic::Location;
use std::rc::Rc;

use ferristube_wasm::Area;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Edges, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    Length, Pixels, Point, Position, SharedString, Size, Style, Window, point, px, relative, size,
};

use super::Placed;
use crate::player::ambient::Place;
use crate::player::captions::Overlay;
use crate::user_extensions::Corner;

// Of the picture, for all of them together: a quarter for the cards and what a spot says, and another for the
// areas of the spots, which cover nothing.
const PANEL_SHARE: f32 = 0.15;
pub const POPUP_SHARE: f32 = 0.10;
const SPOT_SHARE: f32 = 0.25;
const MARGIN: f32 = 12.0;
const GAP: f32 = 8.0;
// Nobody could point at less.
const LEAST_SPOT: f32 = 12.0;

// Puts what extensions show where the picture is in this frame, and out of the way of everything else.
pub struct Layer {
    pub place: Rc<Cell<Option<Place>>>,
    pub overlay: Rc<RefCell<Overlay>>,
    // From the player's corner.
    pub obstacles: Vec<Bounds<Pixels>>,
    pub controls: Pixels,
    pub captions: Option<AnyElement>,
    pub spots: Vec<Spot>,
    pub panels: Vec<Panel>,
    pub placed: Placed,
}

pub struct Spot {
    pub area: Area,
    pub view: AnyElement,
    pub popup: Option<AnyElement>,
}

pub struct Panel {
    pub id: SharedString,
    pub corner: Corner,
    // Nothing while the person has it folded.
    pub open: Option<AnyElement>,
    pub folded: AnyElement,
    // Where the pointer holds it.
    pub held: Option<Point<Pixels>>,
}

struct Room {
    player: Bounds<Pixels>,
    picture: Bounds<Pixels>,
    // Where the controls begin.
    floor: Pixels,
    taken: Vec<Bounds<Pixels>>,
}

impl Layer {
    fn arrange(&mut self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        self.placed.borrow_mut().clear();
        if let Some(captions) = &mut self.captions {
            captions.prepaint_as_root(origin, MAX_CONTENT, window, cx);
        }
        let Some(Place { player, picture }) = self.place.get() else { return Vec::new() };
        let taken = self.obstacles.iter().map(|obstacle| Bounds::new(player.origin + obstacle.origin, obstacle.size));
        let mut room = Room { player, picture, floor: player.bottom() - self.controls, taken: taken.collect() };

        let mut drawn = Vec::new();
        let popup = room.arrange_spots(take(&mut self.spots), &mut drawn, window, cx);
        room.taken.extend(self.overlay.borrow().areas().filter(|_| self.captions.is_some()));
        let mut left = share(picture, PANEL_SHARE);
        let mut held = None;
        for panel in take(&mut self.panels) {
            let (id, is_held) = (panel.id.clone(), panel.held.is_some());
            if let Some((view, bounds)) = room.arrange_panel(panel, &mut left, window, cx) {
                self.placed.borrow_mut().push((id, bounds));
                if is_held { held = Some(view) } else { drawn.push(view) }
            }
        }
        if let Some((spot, popup)) = popup {
            drawn.push(room.arrange_popup(spot, popup, window, cx));
        }
        drawn.extend(held);
        drawn
    }
}

impl Room {
    fn arrange_spots(
        &self,
        spots: Vec<Spot>,
        drawn: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Bounds<Pixels>, AnyElement)> {
        let mut left = share(self.picture, SPOT_SHARE);
        let mut open = None;
        let there = spots.into_iter().filter_map(|spot| Some((self.spot(spot.area)?, spot)));
        let mut there: Vec<_> = there.collect();
        // The small ones first, so that a large one can't take the room of all others.
        there.sort_by(|(one, _), (other, _)| surface(one.size).total_cmp(&surface(other.size)));
        for (bounds, Spot { mut view, popup, .. }) in there {
            let covered = surface(bounds.size);
            // Half a pixel of rounding isn't a reason to leave one out.
            if covered > left + 1.0 {
                continue;
            }
            left -= covered;
            view.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
            drawn.push(view);
            open = popup.map(|popup| (bounds, popup)).or(open);
        }
        open
    }

    // Nothing if something of the player is there.
    fn spot(&self, area: Area) -> Option<Bounds<Pixels>> {
        let Bounds { origin, size: picture } = self.picture;
        let corner = origin + point(picture.width * area.x as f32, picture.height * area.y as f32);
        let height = (picture.height * area.height as f32).min(self.floor - corner.y);
        let bounds = Bounds::new(corner, size(picture.width * area.width as f32, height));
        let is_large_enough = bounds.size.width >= px(LEAST_SPOT) && height >= px(LEAST_SPOT);
        (is_large_enough && !self.taken.iter().any(|taken| taken.intersects(&bounds))).then_some(bounds)
    }

    fn arrange_panel(
        &mut self,
        panel: Panel,
        left: &mut f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let Panel { corner, open, mut folded, held: hold, .. } = panel;
        if let Some(mut open) = open {
            let size = open.layout_as_root(MAX_CONTENT, window, cx);
            if let Some(at) = hold {
                let far = self.player.bottom_right() - point(size.width, size.height);
                let corner = self.player.origin;
                let at = point(at.x.min(far.x).max(corner.x), at.y.min(far.y).max(corner.y));
                open.prepaint_at(at, window, cx);
                return Some((open, Bounds::new(at, size)));
            }
            if let Some(bounds) = self.settle(corner, size) {
                let covered = surface(bounds.intersect(&self.picture).size);
                if covered <= *left {
                    *left -= covered;
                    self.taken.push(bounds);
                    open.prepaint_at(bounds.origin, window, cx);
                    return Some((open, bounds));
                }
            }
        }
        // There is always a little room for this.
        let size = folded.layout_as_root(MAX_CONTENT, window, cx);
        let bounds = self.settle(corner, size)?;
        *left -= surface(bounds.intersect(&self.picture).size);
        self.taken.push(bounds);
        folded.prepaint_at(bounds.origin, window, cx);
        Some((folded, bounds))
    }

    // From its corner towards the middle, until nothing is in the way.
    fn settle(&self, corner: Corner, size: Size<Pixels>) -> Option<Bounds<Pixels>> {
        let (player, margin, gap) = (self.player, px(MARGIN), px(GAP));
        let x = if corner.is_left() { player.left() + margin } else { player.right() - margin - size.width };
        let mut y = if corner.is_top() {
            player.top() + margin
        } else {
            player.bottom().min(self.floor) - margin - size.height
        };
        // Each step goes past at least one of them.
        for _ in 0..=self.taken.len() {
            let bounds = Bounds::new(point(x, y), size);
            let Some(taken) = self.taken.iter().find(|taken| taken.intersects(&bounds)) else {
                let is_inside = bounds.top() >= player.top() && bounds.bottom() <= player.bottom().min(self.floor);
                return is_inside.then_some(bounds);
            };
            y = if corner.is_top() { taken.bottom() + gap } else { taken.top() - gap - size.height };
        }
        None
    }

    fn arrange_popup(
        &self,
        spot: Bounds<Pixels>,
        mut popup: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let size = popup.layout_as_root(MAX_CONTENT, window, cx);
        let (top, left) = (self.player.top(), self.player.left());
        let (lowest, rightmost) = ((self.floor - size.height).max(top), (self.player.right() - size.width).max(left));
        let (x, y) = (spot.left().min(rightmost).max(left), spot.top().min(lowest).max(top));
        let places = [
            point(spot.right(), y),
            point(spot.left() - size.width, y),
            point(x, spot.bottom()),
            point(x, spot.top() - size.height),
        ];
        let is_inside = |at: &&Point<Pixels>| at.x >= left && at.x <= rightmost && at.y >= top && at.y <= lowest;
        let is_free = |at: &&Point<Pixels>| {
            let bounds = Bounds::new(**at, size);
            !self.taken.iter().any(|taken| taken.intersects(&bounds))
        };
        let inside = || places.iter().filter(is_inside);
        // Over the spot itself, if there is no room beside it.
        let at = inside().find(is_free).or_else(|| inside().next()).copied().unwrap_or(point(x, y));
        popup.prepaint_at(at, window, cx);
        popup
    }
}

const MAX_CONTENT: Size<AvailableSpace> =
    Size { width: AvailableSpace::MaxContent, height: AvailableSpace::MaxContent };

fn surface(size: Size<Pixels>) -> f32 {
    f32::from(size.width).max(0.0) * f32::from(size.height).max(0.0)
}

fn share(picture: Bounds<Pixels>, share: f32) -> f32 {
    surface(picture.size) * share
}

impl Element for Layer {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let corner = Edges { top: px(0.0).into(), left: px(0.0).into(), right: Length::Auto, bottom: Length::Auto };
        let whole = size(relative(1.0).into(), relative(1.0).into());
        let style = Style { position: Position::Absolute, inset: corner, size: whole, ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        self.arrange(bounds.origin, window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        drawn: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for view in drawn {
            view.paint(window, cx);
        }
        // Last, so that nothing ever covers a word of them.
        if let Some(captions) = &mut self.captions {
            captions.paint(window, cx);
        }
    }
}
