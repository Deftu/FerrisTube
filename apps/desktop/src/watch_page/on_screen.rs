use gpui::{Context, EntityId, Subscription, Window};

struct Marker;

// Tells a view when it isn't drawn any more. GPUI has no event for that, but it drops the state of what is gone.
#[derive(Default)]
pub struct OnScreen(Option<(EntityId, Subscription)>);

impl OnScreen {
    // To call in every render.
    pub fn mark<T: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<T>,
        part: fn(&mut T) -> &mut Self,
        on_gone: fn(&mut T, &mut Context<T>),
    ) {
        let marker = window.use_keyed_state("on-screen", cx, |_, _| Marker);
        let id = marker.entity_id();
        if self.0.as_ref().is_some_and(|(known, _)| *known == id) {
            return;
        }
        let gone = cx.observe_release(&marker, move |this, _, cx| {
            // A view that moved elsewhere on the page has a new marker already.
            let part = part(this);
            if part.0.as_ref().is_some_and(|(known, _)| *known == id) {
                part.0 = None;
                on_gone(this, cx);
            }
        });
        self.0 = Some((id, gone));
    }
}
