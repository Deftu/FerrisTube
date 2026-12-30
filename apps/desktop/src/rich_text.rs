use std::rc::Rc;

use ferristube_innertube::{Link, RichText, Target};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, Context, CursorStyle, Direction, DispatchPhase, ElementId,
    EventEmitter, HighlightStyle, HitboxBehavior, MouseButton, MouseMoveEvent, Pixels, Point, Rgba, SharedString,
    StyledText, TextLayout, Window, canvas, div, is_right_to_left, point, px, size,
};

use crate::browser::open_in_browser;
use crate::context_menu::ContextMenu;
use crate::navigation::{PageEvent, Place};
use crate::streamer::{Streamer, without_me};
use crate::theme::Theme;

// The widest thing that follows a text that was cut.
const ROOM_FOR_END: Pixels = px(90.0);

pub type OnOpen = Rc<dyn Fn(&Target, &mut Window, &mut App)>;
pub type OnMenu = Rc<dyn Fn(&Target, Point<Pixels>, &mut Window, &mut App)>;

pub fn rich_text(id: ElementId, text: &RichText, on_open: OnOpen) -> LinkedText {
    LinkedText { id, text: text.clone(), on_open, on_menu: None, color: None, cut: None }
}

#[derive(IntoElement)]
pub struct LinkedText {
    id: ElementId,
    text: RichText,
    on_open: OnOpen,
    on_menu: Option<OnMenu>,
    color: Option<Rgba>,
    cut: Option<Cut>,
}

struct Cut {
    height: Pixels,
    // Leaves a text alone that fits.
    is_for_long: bool,
    overlap: Pixels,
    end: AnyElement,
}

impl LinkedText {
    // For a right-click on a link, with the mouse's position in the window.
    pub fn on_menu(mut self, on_menu: OnMenu) -> Self {
        self.on_menu = Some(on_menu);
        self
    }

    pub fn link_color(mut self, color: Rgba) -> Self {
        self.color = Some(color);
        self
    }

    // `end` follows the last word that fits into `height`, or covers what is in its way. Its first `overlap` pixels
    // are always over the text.
    pub fn cut(mut self, height: Pixels, overlap: Pixels, end: impl IntoElement) -> Self {
        self.cut = Some(Cut { height, is_for_long: false, overlap, end: end.into_any_element() });
        self
    }

    // Shows what fits into `height`, with dots if that isn't everything. `background` is what the text is on.
    pub fn shortened(mut self, height: Pixels, background: Rgba) -> Self {
        let end = div().bg(background).pr_1().child("…").into_any_element();
        self.cut = Some(Cut { height, is_for_long: true, overlap: Pixels::ZERO, end });
        self
    }
}

// Opens what a link leads to, in the app if it has a page for it.
pub fn follow<T: EventEmitter<PageEvent>>(target: &Target, cx: &mut Context<T>) {
    match (Place::of(target), target) {
        (Some(place), _) => cx.emit(PageEvent::Go(place)),
        (None, Target::Web(url)) => open_in_browser(url, cx),
        (None, _) => {}
    }
}

// For the links in a view that tells its page about them.
pub fn page_links<T: EventEmitter<PageEvent>>(cx: &Context<T>) -> (OnOpen, OnMenu) {
    let (opened, asked) = (cx.weak_entity(), cx.weak_entity());
    let on_open = move |target: &Target, _: &mut Window, cx: &mut App| {
        let _ = opened.update(cx, |_, cx| follow(target, cx));
    };
    let on_menu = move |target: &Target, position: Point<Pixels>, _: &mut Window, cx: &mut App| {
        let _ = asked.update(cx, |_, cx| cx.emit(PageEvent::Menu(link_menu(target, position))));
    };
    (Rc::new(on_open), Rc::new(on_menu))
}

pub fn link_menu(target: &Target, position: Point<Pixels>) -> ContextMenu {
    match target {
        Target::Web(url) => match Place::at(url) {
            Some(Place::Video { video_id, start, playlist, comment }) => {
                let place = Place::Video { video_id: video_id.clone(), start, playlist, comment };
                ContextMenu::video(position, place, &video_id, None)
            }
            _ => ContextMenu::link(position, url.clone()),
        },
        Target::Video { video_id, start } => {
            let place = Place::Video { video_id: video_id.clone(), start: *start, playlist: None, comment: None };
            ContextMenu::video(position, place, video_id, None)
        }
        Target::Short(link) => ContextMenu::video(position, Place::Short(Some(link.clone())), &link.video_id, None),
        Target::Channel(id) => ContextMenu::channel(position, id),
        Target::Post(link) => ContextMenu::link(position, link.url()),
        Target::Search(query) => {
            let tag = query.trim_start_matches('#');
            ContextMenu::link(position, format!("https://www.youtube.com/hashtag/{tag}"))
        }
    }
}

impl RenderOnce for LinkedText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, text, on_open, on_menu, color, cut } = self;
        let hidden = cx.global::<Streamer>().hidden().and_then(|me| without_me(&text, me));
        let RichText { text, links } = hidden.unwrap_or(text);
        let text = SharedString::from(text);
        let is_rtl = is_right_to_left(&text);
        if links.is_empty() && cut.is_none() {
            return div().id(id).child(text);
        }

        let style = HighlightStyle::color(color.unwrap_or(cx.global::<Theme>().link).into());
        let text = StyledText::new(text).with_highlights(links.iter().map(|link| (link.range.clone(), style)));
        let layout = text.layout().clone();
        let cursor = canvas(|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal), {
            let (links, layout) = (links.clone(), layout.clone());
            move |_, hitbox, window, _| {
                let is_on_link = link_at(&links, &layout, window.mouse_position()).is_some();
                if is_on_link {
                    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                }
                let view = window.current_view();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && hitbox.is_hovered(window)
                        && link_at(&links, &layout, event.position).is_some() != is_on_link
                    {
                        cx.notify(view);
                    }
                });
            }
        });

        let on_click = {
            let (links, layout) = (links.clone(), layout.clone());
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                let Some(link) = link_at(&links, &layout, event.position()) else { return };
                let is_drag = match event {
                    ClickEvent::Mouse(click) => link_at(&links, &layout, click.down.position) != Some(link),
                    _ => false,
                };
                if !is_drag {
                    cx.stop_propagation();
                    on_open(&link.target, window, cx);
                }
            }
        };
        let end = cut.map(|cut| (cut.height, end_of(layout.clone(), cut, is_rtl)));
        div()
            .id(id)
            .selectable(true)
            .child(text)
            .child(cursor.absolute().inset_0())
            .on_click(on_click)
            .when_some(on_menu, |text, on_menu| {
                text.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    if let Some(link) = link_at(&links, &layout, event.position) {
                        cx.stop_propagation();
                        on_menu(&link.target, event.position, window, cx);
                    }
                })
            })
            .when_some(end, |text, (height, end)| text.relative().max_h(height).overflow_hidden().child(end))
    }
}

fn end_of(layout: TextLayout, cut: Cut, is_rtl: bool) -> impl IntoElement {
    let Cut { height, is_for_long, overlap, mut end } = cut;
    let place = move |area: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        if is_for_long && layout.bounds().size.height <= height {
            return None;
        }
        let line = layout.line_height();
        let top = area.bottom() - line;
        if window.is_rtl() {
            let row = Bounds::new(point(area.left(), top), size(area.size.width, line));
            return end_from_right(&layout, (!is_for_long).then_some(overlap), end, is_rtl, row, window, cx);
        }
        let edge = if is_rtl { area.left() } else { area.right() };
        let index = layout.index_for_position(point(edge, top + line / 2.0)).unwrap_or_else(|last| last);
        // Where a line wraps, the next one begins at the same index.
        let last = layout.position_for_index(index).filter(|at| (at.y - top).abs() < line / 2.0);
        let size = end.layout_as_root(AvailableSpace::min_size(), window, cx);
        let left = if is_rtl {
            last.map_or(area.left(), |at| (at.x - overlap / 4.0 - size.width).max(area.left()))
        } else {
            let furthest = area.right() - size.width;
            last.map_or(furthest, |at| (at.x - overlap).min(furthest))
        };
        end.prepaint_at(point(left, top), window, cx);
        Some(end)
    };
    canvas(place, |_, end: Option<AnyElement>, window, cx| {
        if let Some(mut end) = end {
            end.paint(window, cx);
        }
    })
    .absolute()
    .inset_0()
}

// The same on a page that starts on the right. `row` is the last one that shows. Without an `overlap`, the end belongs
// to the text and not beside it.
fn end_from_right(
    layout: &TextLayout,
    overlap: Option<Pixels>,
    end: AnyElement,
    is_rtl: bool,
    row: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let text = layout.row_at(row.top() + layout.line_height() / 2.0)?;
    let lay_out = |end: AnyElement, direction, window: &mut Window, cx: &mut App| {
        let mut end = div().direction(direction).child(end).into_any_element();
        let size = end.layout_as_root(AvailableSpace::min_size(), window, cx);
        (end, size.width)
    };
    let (mut end, left) = if is_rtl {
        let (end, width) = lay_out(end, Direction::RightToLeft, window, cx);
        (end, (text.start + overlap.unwrap_or_default() - width).max(row.left()))
    } else {
        // It stands to the left of a short row, and over the last words of a full one.
        let has_room = overlap.is_some() && text.start - row.left() >= ROOM_FOR_END;
        let direction = if has_room { Direction::RightToLeft } else { Direction::LeftToRight };
        let (end, width) = lay_out(end, direction, window, cx);
        let left = if has_room { text.start - width } else { text.end - width };
        (end, left)
    };
    end.prepaint_at(point(left, row.top()), window, cx);
    Some(end)
}

fn link_at<'a>(links: &'a [Link], layout: &TextLayout, position: Point<Pixels>) -> Option<&'a Link> {
    let index = layout.index_for_position(position).ok()?;
    let after = links.partition_point(|link| link.range.start <= index);
    links.get(after.checked_sub(1)?).filter(|link| index < link.range.end)
}
