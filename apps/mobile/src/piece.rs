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

// Fills its parent, and stays as it was drawn until it hears of a change. A view that is drawn again has to tell it.
pub fn filled<T: Render>(view: &Entity<T>) -> impl IntoElement + use<T> {
    view.clone().kept(StyleRefinement::default().size_full())
}

// For one that also goes by something which the view around it only finds out while it's drawn. What is drawn without the
// cache isn't in it, so the frame after the last change is drawn anew as well.
pub fn filled_while<T: Render>(is_same: bool, view: &Entity<T>) -> AnyElement {
    if is_same { filled(view).into_any_element() } else { view.clone().into_any_element() }
}
