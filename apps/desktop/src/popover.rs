use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Div, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, Point, Window, div, point, px, size,
};

use crate::motion::Look;
use crate::theme::Theme;

const SMALLEST: f32 = 0.88;

#[derive(Clone, Copy)]
pub enum Origin {
    // Where the mouse was.
    Mouse(Point<Pixels>),
    // From 0 to 1, from where lines start and from the top.
    Part(f32, f32),
}

impl Origin {
    pub const TOP_LEFT: Self = Self::Part(0.0, 0.0);
    pub const TOP: Self = Self::Part(0.5, 0.0);
    pub const TOP_RIGHT: Self = Self::Part(1.0, 0.0);
    pub const CENTER: Self = Self::Part(0.5, 0.5);

    fn within(self, bounds: Bounds<Pixels>, is_rtl: bool) -> Point<Pixels> {
        match self {
            Self::Mouse(at) => at.max(&bounds.origin).min(&bounds.bottom_right()),
            Self::Part(x, y) if is_rtl => Self::Part(1.0 - x, y).within(bounds, false),
            Self::Part(x, y) => bounds.origin + point(bounds.size.width * x, bounds.size.height * y),
        }
    }
}

// The card behind a menu or a question.
pub fn card(theme: &Theme) -> Div {
    div().rounded(px(12.0)).bg(theme.menu).shadow_lg()
}

// Between two groups of a menu.
pub fn separator(color: impl Into<Hsla>) -> Div {
    div().flex_none().my_2().h(px(1.0)).bg(color.into())
}

// Fades, and lets the card grow out of `origin`. What is on it stays in place and takes clicks from the start, but none
// once it's leaving: they reach what is behind.
pub fn popover(look: Look, origin: Origin, card: Div, content: impl IntoElement) -> Popover {
    let content = div().opacity(look.value).selectable(false).child(content).into_any_element();
    Popover { look, origin, card: card.size_full().opacity(look.value).into_any_element(), content }
}

pub struct Popover {
    look: Look,
    origin: Origin,
    card: AnyElement,
    content: AnyElement,
}

impl Element for Popover {
    type RequestLayoutState = ();
    type PrepaintState = Bounds<Pixels>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.look.follow(window);
        (self.content.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Bounds<Pixels> {
        let scale = SMALLEST + (1.0 - SMALLEST) * self.look.value;
        let origin = self.origin.within(bounds, window.is_rtl());
        let shown = Bounds::new(origin + (bounds.origin - origin) * scale, bounds.size.map(|side| side * scale));
        let space = size(AvailableSpace::Definite(shown.size.width), AvailableSpace::Definite(shown.size.height));
        self.card.prepaint_as_root(shown.origin, space, window, cx);
        // Nothing under an empty mask can be hit.
        let mask = self.look.is_leaving.then(ContentMask::default);
        window.with_content_mask(mask, |window| self.content.prepaint(window, cx));
        shown
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        shown: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.card.paint(window, cx);
        window.with_content_mask(Some(ContentMask { bounds: *shown }), |window| self.content.paint(window, cx));
    }
}
