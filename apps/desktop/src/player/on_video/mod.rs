mod layer;
mod menu;
mod obstacles;

use std::cell::RefCell;
use std::rc::Rc;

use ferristube_wasm::Area;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, EventEmitter, FontWeight, MouseButton,
    MouseDownEvent, Pixels, Point, SharedString, Stateful, div, img, point, px,
};

use self::layer::{Layer, Panel, Spot};
use super::layout::Layout;
use super::view::{PlayerView, Shape, Stage};
use super::zoom::Zoom;
use crate::context_menu::ContextMenu;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::theme::{black, white};
use crate::tooltip::tooltip;
use crate::user_extensions::{
    CardPlace, CardView, Corner, PartStyle, Parts, Preference, Source, SpotView, UserExtension, UserExtensions,
    render_parts,
};

const HEADER: f32 = 30.0;
const HEADER_BUTTON: f32 = 24.0;
const FOLDED: f32 = 36.0;
// Of the player's width, for a card in a corner.
const PANEL_SHARE: f32 = 0.3;
const PANEL_WIDTHS: (f32, f32) = (170.0, 260.0);
// Of the player's height.
const PANEL_HEIGHT: f32 = 0.45;
const POPUP: f32 = 230.0;
const POPUP_HEIGHTS: (f32, f32) = (90.0, 260.0);
// Between a spot and what it says. It belongs to both, so the pointer can cross it.
const POPUP_GAP: f32 = 6.0;
// Less isn't a drag.
const DRAG_FROM: f32 = 4.0;

// In full screen, the cards that go beside the video open in a panel of the page.
pub struct OpenExtensionCards;

impl EventEmitter<OpenExtensionCards> for PlayerView {}

// What the person does with the things that extensions show on the video.
#[derive(Default)]
pub struct OnVideo {
    hover: Option<SpotHover>,
    // Stays open without the pointer.
    pinned: Option<SpotId>,
    drag: Option<PanelDrag>,
    // Was unfolded last. If there isn't room for all, the others fold.
    first: Option<SharedString>,
    // Where each panel was in the last frame.
    placed: Placed,
}

type Placed = Rc<RefCell<Vec<(SharedString, Bounds<Pixels>)>>>;

#[derive(Clone, PartialEq)]
struct SpotId {
    extension: SharedString,
    spot: SharedString,
}

struct SpotHover {
    id: SpotId,
    is_on_spot: bool,
    is_on_popup: bool,
}

struct PanelDrag {
    extension: SharedString,
    from: Point<Pixels>,
    grip: Point<Pixels>,
    // The panel's corner, once it has moved.
    at: Option<Point<Pixels>>,
}

impl OnVideo {
    fn is_open(&self, id: &SpotId) -> bool {
        self.pinned.as_ref() == Some(id)
            || self.hover.as_ref().is_some_and(|hover| hover.id == *id && (hover.is_on_spot || hover.is_on_popup))
    }

    fn has_popup(&self) -> bool {
        self.pinned.is_some() || self.hover.as_ref().is_some_and(|hover| hover.is_on_spot || hover.is_on_popup)
    }

    pub fn unpin(&mut self) {
        self.pinned = None;
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
}

impl PlayerView {
    // Never during an ad, in a small player, or while the video grows or shrinks.
    fn shows_on_video(&self, cx: &App) -> bool {
        self.shape == Shape::Page
            && matches!(self.stage, Stage::Video)
            && !self.has_ended()
            && UserExtensions::is_on_video(cx)
            && UserExtensions::get(cx).has_anything()
            && Zoom::look(cx).is_none()
    }

    // The captions go through here, because everything else makes room for them.
    pub(super) fn render_on_video(
        &self,
        captions: Option<AnyElement>,
        layout: &Layout,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        // Its size is known from the second frame on.
        let place = self.glow.place.get().filter(|_| self.shows_on_video(cx));
        let Some((place, position)) = place.zip(self.screen().map(|screen| screen.playback.position())) else {
            return captions;
        };
        let extensions = UserExtensions::get(cx);
        let spots = self.render_spots(extensions, position, place.picture, cx);
        let panels = self.render_panels(extensions, layout, cx);
        if spots.is_empty() && panels.is_empty() {
            return captions;
        }
        let layer = Layer {
            place: self.glow.place.clone(),
            overlay: self.captions.overlay.clone(),
            obstacles: self.obstacles(layout, cx),
            controls: self.controls_height(layout),
            captions,
            spots,
            panels,
            placed: self.on_video.placed.clone(),
        };
        Some(layer.into_any_element())
    }

    fn render_spots(
        &self,
        extensions: &UserExtensions,
        position: f64,
        picture: Bounds<Pixels>,
        cx: &Context<Self>,
    ) -> Vec<Spot> {
        let shown = extensions.all().iter().filter(|extension| !extension.spots().is_empty());
        let shown = shown.filter(|extension| !UserExtensions::preference(&extension.id, cx).hides_spots);
        let spots = shown.flat_map(|extension| extension.spots().iter().map(move |spot| (extension, spot)));
        // Counted before some are left out, so that the pointer stays on the same one while others come and go.
        let there = spots.enumerate().filter_map(|(index, (extension, spot))| {
            Some(self.render_spot(index, (extension, spot, spot.at(position)?), picture, cx))
        });
        there.collect()
    }

    fn render_spot(
        &self,
        index: usize,
        (extension, spot, area): (&UserExtension, &SpotView, Area),
        picture: Bounds<Pixels>,
        cx: &Context<Self>,
    ) -> Spot {
        let id = SpotId { extension: extension.id.clone(), spot: spot.id.clone() };
        let is_open = self.on_video.is_open(&id);
        // Nobody who only watches sees them.
        let opacity = if is_open { 0.9 } else { 0.55 * self.controls.value() };
        let (hovered, clicked) = (id.clone(), id.clone());
        let view = over_video(("extension-spot", index))
            .size_full()
            .cursor_pointer()
            .rounded(px(8.0))
            .border_1()
            .border_color(white(opacity))
            .when(is_open, |spot| spot.bg(white(0.08)))
            .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                this.hover_spot(&hovered, |hover| hover.is_on_spot = *is_hovered, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                let is_pinned = this.on_video.pinned.as_ref() == Some(&clicked);
                this.on_video.pinned = (!is_pinned).then(|| clicked.clone());
                cx.notify();
            }));
        let popup = is_open.then(|| {
            let share = f32::from(picture.size.width) * f32::from(picture.size.height) * layer::POPUP_SHARE;
            let height = (share / POPUP).clamp(POPUP_HEIGHTS.0, POPUP_HEIGHTS.1);
            let source = Source { extension: extension.id.clone(), id: spot.id.clone() };
            let style = PartStyle { theme: &self.dark, is_small: true };
            let body = div()
                .id("extension-popup-body")
                .max_h(px(height))
                .overflow_y_scroll()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(render_owner(extension, 12.0).child(div().flex_1()))
                .child(div().font_weight(FontWeight::MEDIUM).child(spot.title.clone()))
                .child(render_parts(&source, &spot.parts, style));
            let popup = over_video("extension-popup")
                .w(px(POPUP + 2.0 * POPUP_GAP))
                .p(px(POPUP_GAP))
                .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                    this.hover_spot(&id, |hover| hover.is_on_popup = *is_hovered, cx);
                }))
                .child(small_text(div()).rounded(px(10.0)).overflow_hidden().bg(black(0.85)).child(body));
            popup.into_any_element()
        });
        Spot { area, view: view.into_any_element(), popup }
    }

    fn hover_spot(&mut self, id: &SpotId, change: impl FnOnce(&mut SpotHover), cx: &mut Context<Self>) {
        let hover = self.on_video.hover.take().filter(|hover| hover.id == *id);
        let mut hover = hover.unwrap_or(SpotHover { id: id.clone(), is_on_spot: false, is_on_popup: false });
        change(&mut hover);
        self.on_video.hover = Some(hover);
        cx.notify();
    }

    fn render_panels(&self, extensions: &UserExtensions, layout: &Layout, cx: &Context<Self>) -> Vec<Panel> {
        let mut panels: Vec<_> = extensions
            .all()
            .iter()
            .filter_map(|extension| {
                let preference = UserExtensions::preference(&extension.id, cx);
                let cards: Vec<_> = extension.cards_in(CardPlace::Video, cx).collect();
                let is_there = !cards.is_empty() && (!preference.fades || self.controls.value() > 0.0);
                is_there.then_some((extension, preference, cards))
            })
            .collect();
        // Whoever was put somewhere by hand goes first. The others fill what is left.
        panels.sort_by_key(|(_, preference, _)| preference.corner.is_none());
        let mut free = Corner::ALL.to_vec();
        let panels = panels.into_iter().filter_map(|(extension, preference, cards)| {
            let wanted = preference.corner.and_then(|corner| free.iter().position(|known| *known == corner));
            let corner = (!free.is_empty()).then(|| free.remove(wanted.unwrap_or(0)))?;
            Some(self.render_extension_panel(corner, extension, preference, &cards, layout, cx))
        });
        let mut panels: Vec<_> = panels.collect();
        panels.sort_by_key(|panel| self.on_video.first.as_ref() != Some(&panel.id));
        panels
    }

    fn render_extension_panel(
        &self,
        corner: Corner,
        extension: &UserExtension,
        preference: Preference,
        cards: &[(&CardView, &Parts)],
        layout: &Layout,
        cx: &Context<Self>,
    ) -> Panel {
        let id = extension.id.clone();
        // There is one at most in each.
        let index = corner as usize;
        let opacity = if preference.fades { self.controls.value() } else { 1.0 };
        let held = self.on_video.drag.as_ref().filter(|drag| drag.extension == id).and_then(|drag| drag.at);
        let fold = |is_folded: bool| {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.on_video.first = (!is_folded).then(|| id.clone());
                UserExtensions::of(cx).update(cx, |extensions, cx| {
                    extensions.prefer(&id, |preference| preference.is_folded_on_video = is_folded, cx);
                });
                cx.notify();
            })
        };
        let folded = over_video(("extension-folded", index))
            .size(px(FOLDED))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .opacity(opacity)
            .bg(black(0.6))
            .hover(|style| style.bg(black(0.8)))
            .tooltip(tooltip(extension.name.clone()))
            .aria_label(extension.name.clone())
            .child(img(extension.icon.clone()).size(px(20.0)).rounded(px(4.0)))
            .on_click(fold(false))
            .into_any_element();
        let open = (!preference.is_folded_on_video).then(|| {
            let width = (layout.width * PANEL_SHARE).clamp(PANEL_WIDTHS.0, PANEL_WIDTHS.1);
            let button = |id: &'static str, icon: Icon, label: &'static str| {
                focusable(id, &self.dark)
                    .size(px(HEADER_BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .hover(|style| style.bg(white(0.15)))
                    .tooltip(tooltip(label))
                    .aria_label(label)
                    .child(icon.view(16.0, white(0.9)))
            };
            let (dragged, about) = (id.clone(), id.clone());
            let header = render_owner(extension, 14.0)
                .id("extension-header")
                .h(px(HEADER))
                .pl_2()
                .pr_1()
                .cursor_grab()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.start_panel_drag(&dragged, event.position);
                    }),
                )
                .child(button("extension-more", Icon::More, "More").on_click(cx.listener(
                    move |_, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        let menu = ContextMenu::extension(event.position(), &about, true, cx);
                        cx.emit(PageEvent::Menu(menu));
                    },
                )))
                .child(button("extension-fold", Icon::ExpandLess, "Fold").on_click(fold(true)));
            let sections = cards.iter().enumerate().map(|(index, (card, parts))| {
                let source = Source { extension: id.clone(), id: card.id.clone() };
                let style = PartStyle { theme: &self.dark, is_small: true };
                div()
                    .id(("extension-card", index))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(card.title.clone()))
                    .child(render_parts(&source, parts, style))
            });
            let body = div()
                .id("extension-body")
                .max_h(self.area.height * PANEL_HEIGHT - px(HEADER))
                .overflow_y_scroll()
                .px_2()
                .pb_2()
                .flex()
                .flex_col()
                .gap_2()
                .children(sections);
            small_text(over_video(("extension-panel", index)))
                .w(px(width))
                .rounded(px(10.0))
                .overflow_hidden()
                .opacity(opacity)
                .bg(black(0.75))
                .child(header)
                .child(body)
                .into_any_element()
        });
        Panel { id: extension.id.clone(), corner, open, folded, held }
    }

    fn start_panel_drag(&mut self, id: &SharedString, from: Point<Pixels>) {
        let placed = self.on_video.placed.borrow();
        let Some((_, bounds)) = placed.iter().find(|(known, _)| known == id) else { return };
        let grip = from - bounds.origin;
        drop(placed);
        self.on_video.drag = Some(PanelDrag { extension: id.clone(), from, grip, at: None });
    }

    // Returns whether a panel follows the pointer.
    pub(super) fn drag_panel(&mut self, to: Point<Pixels>, is_pressed: bool, cx: &mut Context<Self>) -> bool {
        let Some(drag) = &mut self.on_video.drag else { return false };
        if !is_pressed {
            self.on_video.drag = None;
            cx.notify();
            return false;
        }
        let way = to - drag.from;
        if drag.at.is_some() || way.x.abs().max(way.y.abs()) >= px(DRAG_FROM) {
            drag.at = Some(to - drag.grip);
            cx.notify();
        }
        true
    }

    // It lands in the nearest corner. Whoever is there takes the one that it came from.
    pub(super) fn drop_panel(&mut self, cx: &mut Context<Self>) {
        let Some(PanelDrag { extension, at, .. }) = self.on_video.drag.take() else { return };
        cx.notify();
        let Some((at, place)) = at.zip(self.glow.place.get()) else { return };
        let placed = self.on_video.placed.borrow().clone();
        let Some((_, bounds)) = placed.iter().find(|(id, _)| *id == extension) else { return };
        let middle = at + point(bounds.size.width / 2.0, bounds.size.height / 2.0);
        let corner_of = |middle: Point<Pixels>| {
            let center = place.player.center();
            Corner::nearest(middle.y < center.y, middle.x < center.x)
        };
        let corner = corner_of(middle);
        let old = UserExtensions::preference(&extension, cx).corner;
        let other = placed.iter().find(|(id, bounds)| *id != extension && corner_of(bounds.center()) == corner);
        let other = other.map(|(id, _)| id.clone());
        UserExtensions::of(cx).update(cx, |extensions, cx| {
            extensions.prefer(&extension, |preference| preference.corner = Some(corner), cx);
            if let Some(other) = other {
                extensions.prefer(&other, |preference| preference.corner = old, cx);
            }
        });
    }

    // Whether the next picture needs the spots elsewhere. Without anyone looking for them, nothing is drawn again.
    pub(super) fn moves_on_video(&self, cx: &App) -> bool {
        let has_popup = self.on_video.has_popup();
        if (self.controls.value() == 0.0 && !has_popup) || !self.shows_on_video(cx) {
            return false;
        }
        let Some(position) = self.screen().map(|screen| screen.playback.position()) else { return false };
        let mut spots = UserExtensions::get(cx).all().iter().flat_map(|extension| extension.spots().iter());
        spots.any(|spot| spot.is_moving(position))
    }
}

// The small mark that says whose it is, so that nobody takes it for a part of the video or of YouTube.
fn render_owner(extension: &UserExtension, icon: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(img(extension.icon.clone()).flex_none().size(px(icon)).rounded(px(3.0)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.0))
                .text_color(white(0.7))
                .child(extension.name.clone()),
        )
}

fn small_text<T: Styled>(view: T) -> T {
    view.text_size(px(12.0)).line_height(px(16.0)).text_color(white(1.0))
}

// Clicks on it don't reach the video.
fn over_video(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
}
