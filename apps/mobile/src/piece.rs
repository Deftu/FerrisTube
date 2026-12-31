use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, StyleRefinement, Subscription, WeakEntity, Window, div};

type Draw<T> = fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement;

// A piece of a view that is only drawn anew once that view has changed, and not while something beside it moves.
pub struct Piece<T> {
    of: WeakEntity<T>,
    draw: Draw<T>,
    _changes: Subscription,
}

impl<T: 'static> Piece<T> {
    // For the view itself to keep.
    pub fn new(draw: Draw<T>, cx: &mut Context<T>) -> Entity<Self> {
        let whole = cx.entity();
        cx.new(|cx| Self { of: whole.downgrade(), draw, _changes: cx.observe(&whole, |_, _, cx| cx.notify()) })
    }
}

impl<T: 'static> Render for Piece<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let draw = self.draw;
        self.of.update(cx, |of, cx| draw(of, window, cx)).unwrap_or_else(|_| div().into_any_element())
    }
}

// Fills its parent.
pub fn filled<T: 'static>(part: &Entity<Piece<T>>) -> impl IntoElement + use<T> {
    part.clone().cached(StyleRefinement::default().size_full())
}
