use gpui::{AnyEntity, App, Entity, Pixels, TextSpot, Window};

use super::{Findable, More, Texts};
use crate::autoscroll::Scroller;

// The page that is searched, whichever it is. Cheap to make for each frame.
#[derive(Clone)]
pub struct Target {
    page: AnyEntity,
    calls: Calls,
}

#[derive(Clone, Copy)]
struct Calls {
    texts: fn(&AnyEntity, &mut Texts, &mut App),
    scrollers: fn(&AnyEntity, TextSpot, &mut App) -> Vec<Scroller>,
    show: fn(&AnyEntity, TextSpot, &mut Window, &mut App) -> Option<Pixels>,
    unfold: fn(&AnyEntity, TextSpot, &mut Window, &mut App),
    more: fn(&AnyEntity, &mut App) -> More,
    load_next: fn(&AnyEntity, &mut App),
}

fn page<T: Findable>(page: &AnyEntity) -> Entity<T> {
    page.clone().downcast().expect("the calls were made for this type")
}

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        self.page.entity_id() == other.page.entity_id()
    }
}

impl Target {
    pub fn of<T: Findable>(entity: &Entity<T>) -> Self {
        let calls = Calls {
            texts: |it, texts, cx| page::<T>(it).update(cx, |page, cx| page.texts(texts, cx)),
            scrollers: |it, spot, cx| page::<T>(it).update(cx, |page, cx| page.scrollers(spot, cx)),
            show: |it, spot, window, cx| page::<T>(it).update(cx, |page, cx| page.show(spot, window, cx)),
            unfold: |it, spot, window, cx| page::<T>(it).update(cx, |page, cx| page.unfold(spot, window, cx)),
            more: |it, cx| page::<T>(it).update(cx, |page, cx| page.more(cx)),
            load_next: |it, cx| page::<T>(it).update(cx, |page, cx| page.load_next(cx)),
        };
        Self { page: entity.clone().into_any(), calls }
    }

    pub(super) fn texts(&self, texts: &mut Texts, cx: &mut App) {
        (self.calls.texts)(&self.page, texts, cx);
    }

    pub(super) fn scrollers(&self, spot: TextSpot, cx: &mut App) -> Vec<Scroller> {
        (self.calls.scrollers)(&self.page, spot, cx)
    }

    pub(super) fn show(&self, spot: TextSpot, window: &mut Window, cx: &mut App) -> Option<Pixels> {
        (self.calls.show)(&self.page, spot, window, cx)
    }

    pub(super) fn unfold(&self, spot: TextSpot, window: &mut Window, cx: &mut App) {
        (self.calls.unfold)(&self.page, spot, window, cx);
    }

    pub(super) fn more(&self, cx: &mut App) -> More {
        (self.calls.more)(&self.page, cx)
    }

    pub(super) fn load_next(&self, cx: &mut App) {
        (self.calls.load_next)(&self.page, cx);
    }
}
