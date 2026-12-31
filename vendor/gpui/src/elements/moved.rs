// Added for FerrisTube. See PATCHES.md.
use crate::{
    AnyElement, App, Bounds, Change, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Window, point, px,
    scene::SceneMove,
};

/// Where [`moved`] shows an element, from where it was laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    /// How far it is shifted.
    pub shift: Point<Pixels>,
    /// How many times as large it is. Has to be above zero.
    pub scale: f32,
    /// What stays in its place while it's scaled: 0 is the left or upper edge, 1 the right or lower one.
    pub around: Point<f32>,
    /// Multiplies the opacity of everything in it, but not of videos.
    pub opacity: f32,
    /// The radius of its corners once it is scaled. Only what reaches exactly into a corner is rounded there.
    pub radius: Pixels,
    /// Whether it takes touches and clicks. Else they go to what lies below it, and screen readers don't find it.
    pub takes_touches: bool,
}

impl Default for Move {
    fn default() -> Self {
        Self {
            shift: Point::default(),
            scale: 1.0,
            around: point(0.5, 0.5),
            opacity: 1.0,
            radius: px(0.0),
            takes_touches: true,
        }
    }
}

/// Shows `child` elsewhere, larger, smaller or fainter while it is drawn. Its layout doesn't know about
/// that, so a cached view in it is drawn from the last frame and isn't rendered again. It takes touches
/// and clicks where it's seen. What a `deferred` element in it shows stays where it was laid out.
pub fn moved(child: impl IntoElement, by: Move) -> Moved {
    Moved { child: child.into_any_element(), by }
}

/// See [`moved`].
pub struct Moved {
    child: AnyElement,
    by: Move,
}

impl Element for Moved {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        if self.by == Move::default() {
            child.prepaint(window, cx);
        } else {
            window.with_moved_hitboxes(self.by, bounds, |window| {
                if self.by.takes_touches {
                    child.prepaint(window, cx);
                } else {
                    window.without_a11y(|window| child.prepaint(window, cx));
                }
            });
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        if self.by == Move::default() {
            child.paint(window, cx);
        } else {
            window.with_moved_scene(self.by, bounds, |window| child.paint(window, cx));
        }
    }
}

/// Keeps `child` from screen readers while `is_unread`, because something else covers it. It's drawn as always, and still
/// takes the touches that reach it.
pub fn unread(child: impl IntoElement, is_unread: bool) -> Unread {
    Unread { child: child.into_any_element(), is_unread }
}

/// See [`unread`].
pub struct Unread {
    child: AnyElement,
    is_unread: bool,
}

impl Element for Unread {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        if self.is_unread {
            window.without_a11y(|window| child.prepaint(window, cx));
        } else {
            child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// Lets the quads, images and svgs that `child` paints change over time, without drawing them again. Text in
/// it stays as it is.
pub fn changing(child: impl IntoElement, change: Option<Change>) -> Changing {
    Changing { child: child.into_any_element(), change }
}

/// See [`changing`].
pub struct Changing {
    child: AnyElement,
    change: Option<Change>,
}

impl Element for Changing {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        let now = cx.animation_clock();
        match self.change.filter(|change| now < change.since + change.lasts && !cx.reduce_motion()) {
            Some(change) => window.with_change(change, |window| child.paint(window, cx)),
            None => child.paint(window, cx),
        }
    }
}

impl Move {
    // In device pixels. Without scaling, it goes to whole ones, so that text stays sharp.
    pub(crate) fn in_scene(
        self,
        bounds: Bounds<Pixels>,
        clip: Bounds<crate::ScaledPixels>,
        scale_factor: f32,
    ) -> SceneMove {
        let fixed = |start: Pixels, side: Pixels, around: f32| f32::from(start) + f32::from(side) * around;
        let way = |shift: Pixels, fixed: f32| {
            let way = (f32::from(shift) + fixed * (1.0 - self.scale)) * scale_factor;
            if self.scale == 1.0 { way.round() } else { way }
        };
        SceneMove {
            scale: self.scale,
            shift: [
                way(self.shift.x, fixed(bounds.left(), bounds.size.width, self.around.x)),
                way(self.shift.y, fixed(bounds.top(), bounds.size.height, self.around.y)),
            ],
            opacity: self.opacity,
            clip,
            corners: (self.radius > px(0.0))
                .then(|| (bounds.scale(scale_factor), self.radius.scale(scale_factor) / self.scale)),
        }
    }
}
