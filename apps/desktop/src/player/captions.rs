use std::cell::RefCell;
use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_innertube::{CaptionAlign, CaptionLine, CaptionPlace, CaptionSpan, CaptionStyle, Captions, Cue};
use gpui::prelude::*;
use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, DispatchPhase, Hitbox, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Size, WeakEntity, Window, canvas, fill, point, px,
    size,
};

use super::ambient::Place;
use super::caption_look::CaptionLook;
use super::caption_text::{Fonts, Row, Shaper};
use super::layout::Layout;
use super::view::{PlayerView, Shape, Stage};
use crate::motion::{APPEAR, progress};

// Letters are 16 pixels tall in a player with 360 rows.
const ROWS_PER_SIZE: f32 = 360.0 / 16.0;
const MAX_WIDTH: f32 = 0.96;
const LOWEST: f32 = 0.98;
const ROLL_TIME: Duration = Duration::from_millis(433);
// Lines that are due later than this were jumped to, so they don't roll in.
const LATEST: f64 = 0.5;
const ABOVE_CONTROLS: f32 = 14.0;
const ABOVE_MINI_CONTROLS: f32 = 24.0;
// The miniplayer always shows its progress.
const ABOVE_PROGRESS: f32 = 8.0;
const MAX_MOVED: usize = 16;
const SMALLEST: f32 = 13.0;

// The cues with the same one share a window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Key {
    window: Option<u32>,
    place: Option<CaptionPlace>,
}

struct Block {
    key: Key,
    size: Size<Pixels>,
    rows: Vec<Row>,
    is_rolling: bool,
    roll: Option<Roll>,
    bounds: Bounds<Pixels>,
    hitbox: Option<Hitbox>,
}

struct Roll {
    since: Instant,
    distance: Pixels,
    // Already over, but still on their way out.
    leaving: Vec<Row>,
}

struct Drag {
    key: Key,
    grip: Point<Pixels>,
    size: Size<Pixels>,
}

// What is drawn over the picture. Text is only shaped again when it changes.
#[derive(Default)]
pub struct Overlay {
    captions: Option<Arc<Captions>>,
    // Shown while there is no caption.
    note: Option<CaptionLine>,
    look: CaptionLook,
    fonts: Option<Fonts>,
    moved: Vec<(Key, CaptionPlace)>,
    drag: Option<Drag>,
    blocks: Vec<Block>,
    // The blocks are right from the first time until the second one.
    from: f64,
    until: f64,
    is_stale: bool,
    is_continuous: bool,
    picture: Size<Pixels>,
    scale: f32,
    // How tall its letters are at least.
    smallest: f32,
}

impl Overlay {
    pub fn new(look: CaptionLook) -> Self {
        Self { look, ..Self::default() }
    }

    // For a picture so small that letters in proportion to it couldn't be read.
    pub fn small(look: CaptionLook) -> Self {
        Self { smallest: SMALLEST, ..Self::new(look) }
    }

    // For another video.
    pub fn clear(&mut self) {
        self.moved.clear();
        self.drag = None;
        self.note = None;
        self.set_captions(None);
    }

    pub fn set_captions(&mut self, captions: Option<Arc<Captions>>) {
        self.captions = captions;
        (self.from, self.until) = (0.0, 0.0);
        self.forget_blocks();
    }

    pub fn set_look(&mut self, look: CaptionLook) {
        self.look = look;
        self.forget_blocks();
    }

    pub fn set_note(&mut self, text: Option<&str>) {
        let span = |text: &str| CaptionSpan { text: text.into(), start: 0.0, style: CaptionStyle::default() };
        self.note = text.map(|text| CaptionLine { spans: vec![span(text)] });
        self.forget_blocks();
    }

    fn forget_blocks(&mut self) {
        self.is_stale = true;
        self.is_continuous = false;
    }

    fn is_empty(&self) -> bool {
        self.captions.is_none() && self.note.is_none()
    }

    // Whether a cue or a word has started or ended since the last time.
    pub fn advance(&mut self, position: f64) -> bool {
        let Some(captions) = &self.captions else { return false };
        if (self.from..self.until).contains(&position) {
            return false;
        }
        self.is_continuous = !self.is_stale && (self.until..self.until + LATEST).contains(&position);
        self.until = next_change(captions, position);
        self.from = position;
        self.is_stale = true;
        true
    }

    // Where they are in this frame.
    pub fn areas(&self) -> impl Iterator<Item = Bounds<Pixels>> {
        self.blocks.iter().map(|block| block.bounds)
    }

    fn arrange(&mut self, position: f64, picture: Size<Pixels>, window: &Window, cx: &App) {
        self.advance(position);
        let scale = window.scale_factor();
        if self.picture != picture || self.scale != scale {
            (self.picture, self.scale) = (picture, scale);
            self.forget_blocks();
        }
        if !self.is_stale {
            return;
        }
        self.is_stale = false;
        let shaper = Shaper {
            fonts: self.fonts.get_or_insert_with(|| Fonts::find(cx)),
            look: &self.look,
            size: letter_size(picture).max(self.smallest),
            max_width: picture.width * MAX_WIDTH,
            window,
        };
        let mut old = take(&mut self.blocks);
        let mut align = Vec::new();
        for cue in self.captions.iter().flat_map(|captions| captions.at(self.from)) {
            let key = Key { window: cue.window, place: cue.place };
            // Captions with a place of their own are drawn over each other on purpose, to add shadows.
            let is_shared = key.window.is_some() || key.place.is_none();
            let index = self.blocks.iter().position(|block| is_shared && block.key == key).unwrap_or_else(|| {
                self.blocks.push(Block::new(key, cue.is_rolling));
                align.push(cue.align.unwrap_or(CaptionAlign::Center));
                self.blocks.len() - 1
            });
            shaper.cue(cue, self.from, &mut self.blocks[index].rows);
        }
        if let Some(note) = self.note.as_ref().filter(|_| self.blocks.is_empty()) {
            let mut block = Block::new(Key::default(), false);
            shaper.line(note, 0.0, 0.0, &mut block.rows);
            self.blocks.push(block);
            align.push(CaptionAlign::Center);
        }
        let rolls = self.is_continuous && !cx.reduce_motion();
        for (block, align) in self.blocks.iter_mut().zip(align) {
            block.fit(align);
            let before = old.iter_mut().find(|old| rolls && block.is_rolling && old.key == block.key);
            if let Some(before) = before {
                block.roll = roll(before, block);
            }
        }
    }

    fn place(&self, key: Key) -> CaptionPlace {
        let moved = self.moved.iter().find(|(known, _)| *known == key).map(|(_, place)| *place);
        moved.or(key.place).unwrap_or(CaptionPlace { x: 0.5, y: LOWEST, anchor_x: 0.5, anchor_y: 1.0 })
    }

    fn move_to(&mut self, mouse: Point<Pixels>, picture: Bounds<Pixels>, lift: Pixels) {
        let Some(drag) = &self.drag else { return };
        let (key, area) = (drag.key, drag.size);
        let room =
            point((picture.size.width - area.width).max(px(0.0)), (picture.size.height - area.height).max(px(0.0)));
        let corner = mouse - drag.grip - picture.origin;
        let corner = point(corner.x.clamp(px(0.0), room.x), corner.y.clamp(px(0.0), room.y));
        // The nearest edge holds it, so that longer captions grow away from there.
        let anchor = |middle: f32| {
            if middle < 1.0 / 3.0 {
                0.0
            } else if middle > 2.0 / 3.0 {
                1.0
            } else {
                0.5
            }
        };
        let share = |start: Pixels, length: Pixels, whole: Pixels, at: f32| (start + length * at) / whole;
        let anchor_x = anchor(share(corner.x, area.width, picture.size.width, 0.5));
        let anchor_y = anchor(share(corner.y, area.height, picture.size.height, 0.5));
        let lift = if anchor_y == 1.0 { lift } else { px(0.0) };
        let place = CaptionPlace {
            x: share(corner.x, area.width, picture.size.width, anchor_x),
            y: share(corner.y + lift, area.height, picture.size.height, anchor_y).min(1.0),
            anchor_x,
            anchor_y,
        };
        self.moved.retain(|(known, _)| *known != key);
        if self.moved.len() >= MAX_MOVED {
            self.moved.remove(0);
        }
        self.moved.push((key, place));
    }

    fn prepaint(&mut self, frame: &Frame, window: &mut Window, cx: &App) {
        let picture = frame.picture;
        self.arrange(frame.position, picture.size, window, cx);
        for index in 0..self.blocks.len() {
            let place = self.place(self.blocks[index].key);
            let block = &mut self.blocks[index];
            let lift = if place.anchor_y == 1.0 { frame.lift } else { px(0.0) };
            let snap = |length: Pixels| px((f32::from(length) * self.scale).round() / self.scale);
            let origin = picture.origin
                + point(
                    picture.size.width * place.x - block.size.width * place.anchor_x,
                    picture.size.height * place.y - block.size.height * place.anchor_y - lift,
                );
            block.bounds = Bounds::new(point(snap(origin.x), snap(origin.y)), block.size);
            block.hitbox = frame.can_drag.then(|| window.insert_hitbox(block.bounds, HitboxBehavior::Normal));
        }
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let background = self.look.window();
        let mut is_rolling = false;
        for block in &self.blocks {
            is_rolling |= block.paint(background, window, cx);
        }
        if is_rolling {
            window.request_animation_frame();
        }
    }
}

impl Block {
    fn new(key: Key, is_rolling: bool) -> Self {
        Self {
            key,
            size: Size::default(),
            rows: Vec::new(),
            is_rolling,
            roll: None,
            bounds: Bounds::default(),
            hitbox: None,
        }
    }

    fn fit(&mut self, align: CaptionAlign) {
        let width = self.rows.iter().map(|row| row.width).fold(px(0.0), Pixels::max);
        for row in &mut self.rows {
            row.align(align, width);
        }
        self.size = size(width, self.rows.iter().map(|row| row.height).fold(px(0.0), |sum, height| sum + height));
    }

    fn paint(&self, background: Hsla, window: &mut Window, cx: &mut App) -> bool {
        if background.a > 0.0 {
            window.paint_quad(fill(self.bounds, background));
        }
        let Some(roll) = self.roll.as_ref().filter(|roll| roll.since.elapsed() < ROLL_TIME) else {
            self.paint_rows(px(0.0), &[], window, cx);
            return false;
        };
        let offset = roll.distance * (1.0 - APPEAR.at(progress(roll.since, ROLL_TIME)));
        // Wider, because a line that leaves can be longer than the ones that stay.
        let room =
            Bounds::new(point(px(0.0), self.bounds.top()), size(window.viewport_size().width, self.bounds.size.height));
        window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
            self.paint_rows(offset, &roll.leaving, window, cx);
        });
        true
    }

    fn paint_rows(&self, offset: Pixels, leaving: &[Row], window: &mut Window, cx: &mut App) {
        let above = leaving.iter().map(|row| row.height).fold(px(0.0), |sum, height| sum + height);
        let start = self.bounds.origin + point(px(0.0), offset - above);
        let rows = || leaving.iter().chain(&self.rows);
        let mut origin = start;
        for row in rows() {
            row.paint_background(origin, window);
            origin.y += row.height;
        }
        origin = start;
        for row in rows() {
            row.paint_text(origin, window, cx);
            origin.y += row.height;
        }
    }
}

fn roll(before: &mut Block, now: &Block) -> Option<Roll> {
    let (first, last) = (now.rows.first()?.start, before.rows.last()?.start);
    let distance = now.rows.iter().filter(|row| row.start > last).map(|row| row.height);
    let distance = distance.fold(px(0.0), |sum, height| sum + height);
    if distance == px(0.0) {
        // One more word on the same line.
        return before.roll.take().filter(|roll| roll.since.elapsed() < ROLL_TIME);
    }
    let staying = before.rows.iter().position(|row| row.start >= first).unwrap_or(before.rows.len());
    let leaving = before.rows.drain(..staying).collect();
    Some(Roll { since: Instant::now(), distance, leaving })
}

fn next_change(captions: &Captions, position: f64) -> f64 {
    let cues = captions.cues();
    let next = cues.get(cues.partition_point(|cue| cue.start <= position)).map_or(f64::INFINITY, |cue| cue.start);
    let words = |cue: &Cue| {
        let starts = cue.lines.iter().flat_map(|line| &line.spans).map(|span| span.start);
        starts.filter(|&start| start > position).fold(cue.end, f64::min)
    };
    captions.at(position).map(words).fold(next, f64::min)
}

fn letter_size(picture: Size<Pixels>) -> f32 {
    let (width, height) = (f32::from(picture.width), f32::from(picture.height));
    // A wide picture leaves black bars in the player, whose height counts.
    let rows = if width >= height { height.max(width * 9.0 / 16.0) } else { width };
    rows / ROWS_PER_SIZE
}

struct Frame {
    picture: Bounds<Pixels>,
    position: f64,
    lift: Pixels,
    can_drag: bool,
}

impl PlayerView {
    pub(super) fn render_captions(&self, layout: &Layout, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let overlay = self.captions.overlay.clone();
        if !matches!(self.stage, Stage::Video) || overlay.borrow().is_empty() {
            return None;
        }
        let position = self.screen()?.playback.position();
        let (rest, above) = if self.is_small() { (ABOVE_PROGRESS, ABOVE_MINI_CONTROLS) } else { (0.0, ABOVE_CONTROLS) };
        let lift = ((self.row_height(layout) + above) * self.controls.value()).max(rest);
        let lift = px(self.clear_preview(lift, layout));
        let can_drag = self.shape == Shape::Page;
        let (place, player) = (self.glow.place.clone(), cx.weak_entity());
        let painted = overlay.clone();
        Some(
            canvas(
                move |_, window, cx| {
                    let Place { player, picture } = place.get()?;
                    // Black bars below the picture have room for the controls.
                    let lift = (lift - (player.bottom() - picture.bottom())).max(px(0.0));
                    let frame = Frame { picture, position, lift, can_drag };
                    overlay.borrow_mut().prepaint(&frame, window, cx);
                    Some(frame)
                },
                move |_, frame, window, cx| {
                    let Some(frame) = frame else { return };
                    painted.borrow().paint(window, cx);
                    if frame.can_drag {
                        listen(&painted, &frame, &player, window);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

// Over a picture that isn't in the player. `lift` is how far they stay above its lower edge.
pub fn captions_over(
    overlay: Rc<RefCell<Overlay>>,
    position: f64,
    lift: impl FnOnce(Bounds<Pixels>) -> Pixels + 'static,
) -> impl IntoElement {
    let painted = overlay.clone();
    canvas(
        move |picture, window, cx| {
            let frame = Frame { picture, position, lift: lift(picture), can_drag: false };
            overlay.borrow_mut().prepaint(&frame, window, cx);
        },
        move |_, (), window, cx| painted.borrow().paint(window, cx),
    )
    .absolute()
    .inset_0()
}

fn listen(overlay: &Rc<RefCell<Overlay>>, frame: &Frame, player: &WeakEntity<PlayerView>, window: &mut Window) {
    let view = window.current_view();
    let is_dragged = overlay.borrow().drag.is_some();
    for block in &overlay.borrow().blocks {
        let Some(hitbox) = block.hitbox.clone() else { continue };
        let cursor = if is_dragged { CursorStyle::ClosedHand } else { CursorStyle::OpenHand };
        window.set_cursor_style(cursor, &hitbox);
        let (key, bounds, overlay, player) = (block.key, block.bounds, overlay.clone(), player.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                return;
            }
            // It isn't a click on the video.
            cx.stop_propagation();
            overlay.borrow_mut().drag = Some(Drag { key, grip: event.position - bounds.origin, size: bounds.size });
            let _ = player.update(cx, |player, cx| {
                player.menu = None;
                window.focus(&player.focus, cx);
                cx.notify();
            });
        });
    }
    let (picture, lift, moved) = (frame.picture, frame.lift, overlay.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        let mut overlay = moved.borrow_mut();
        if phase != DispatchPhase::Capture || overlay.drag.is_none() {
            return;
        }
        if event.pressed_button == Some(MouseButton::Left) {
            overlay.move_to(event.position, picture, lift);
        } else {
            overlay.drag = None;
        }
        cx.notify(view);
    });
    let released = overlay.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture
            && event.button == MouseButton::Left
            && released.borrow_mut().drag.take().is_some()
        {
            cx.notify(view);
        }
    });
}
