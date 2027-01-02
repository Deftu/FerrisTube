mod order;

use std::rc::Rc;

use ferristube_backend::devices::Listed;
use ferristube_backend::{KnownWords, Word, word_or};
use ferristube_link::{Command, Video as SharedVideo, VideoId};
use ferristube_text as text;
use ferristube_ui::RowDrag;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FontWeight, Role, ScrollHandle, SharedString, Stateful,
    Window, div, px,
};

use self::order::Put;
use crate::computers::{Computers, Target};
use crate::letters::{Grows, grown_row};
use crate::motion::Spring;
use crate::notice::Notice;
use crate::player::Player;
use crate::press::Touchable;
use crate::queue::Queue;
use crate::sheet::{Entry, Menu};
use crate::slide_up::{SlideUp, is_up};
use crate::video::Video;
use crate::video_row::{ASPECT, thumbnail, waiting_bar};

const PICTURE: f32 = 112.0;
const ABOVE: f32 = 6.0;
const ROW: f32 = PICTURE / ASPECT + 2.0 * ABOVE;
const SIDE: f32 = 12.0;
const RADIUS: f32 = 8.0;
const MORE: f32 = 44.0;
const BAR: f32 = 44.0;
// YouTube is only asked about the titles that somebody is likely to see.
const MOST_TITLES: usize = 40;

pub enum QueueEvent {
    Open(Rc<Video>),
    Menu(Menu),
}

impl EventEmitter<QueueEvent> for QueueView {}

// What plays next, on this phone, on a computer or on a TV.
pub struct QueueView {
    computers: Entity<Computers>,
    player: Entity<Player>,
    of: Option<Target>,
    panel: SlideUp,
    scroll: ScrollHandle,
    drag: Option<RowDrag>,
    // How far each row is from its place.
    shifts: Vec<Spring>,
    put: Option<Put>,
    title: SharedString,
    // How many videos the text speaks of.
    counted: (usize, SharedString),
}

struct Row {
    video: Rc<Video>,
    is_current: bool,
    is_broken: bool,
}

impl QueueView {
    pub fn new(computers: Entity<Computers>, player: Entity<Player>, cx: &mut Context<Self>) -> Self {
        let queue = player.read(cx).queue().clone();
        cx.observe(&queue, |this, _, cx| this.follow(cx)).detach();
        cx.observe(&computers, |this, _, cx| this.follow(cx)).detach();
        cx.observe_global::<KnownWords>(|this, cx| {
            this.counted = Default::default();
            this.follow(cx);
        })
        .detach();
        Self {
            computers,
            player,
            of: None,
            panel: SlideUp::new(),
            scroll: ScrollHandle::new(),
            drag: None,
            shifts: Vec::new(),
            put: None,
            title: SharedString::default(),
            counted: Default::default(),
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        if self.panel.is_there() {
            self.look_up(cx);
            self.name(cx);
            cx.notify();
        }
    }

    fn name(&mut self, cx: &App) {
        self.title = match self.of {
            Some(computer) => text::queue::on_device(&self.computers.read(cx).name_of(computer)).into(),
            None => text::queue::TITLE.get().into(),
        };
    }

    // Nothing for the phone's own.
    pub fn open(&mut self, of: Option<Target>, cx: &mut Context<Self>) {
        self.of = of;
        self.scroll = ScrollHandle::new();
        self.drag = None;
        self.shifts.clear();
        self.put = None;
        self.panel.open(cx);
        self.look_up(cx);
        self.name(cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.panel.close(cx);
        cx.notify();
    }

    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.panel.lean(share);
        cx.notify();
    }

    fn look_up(&self, cx: &mut Context<Self>) {
        if let Some(computer) = self.of {
            self.computers.update(cx, |computers, cx| computers.look_up_queue(computer, MOST_TITLES, cx));
        }
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let mut rows = self.known_rows(cx);
        if let Some(put) = &self.put {
            put.arrange(&mut rows);
        }
        rows
    }

    // In the order that the other device has said last.
    fn known_rows(&self, cx: &App) -> Vec<Row> {
        if let Some(computer) = self.of {
            let rows = self.computers.read(cx).queue_of(computer).into_iter();
            return rows.map(|(video, is_current)| Row { video, is_current, is_broken: false }).collect();
        }
        let queue = self.player.read(cx).queue().read(cx);
        let current = queue.current();
        let rows = queue.entries().iter().enumerate().map(|(index, entry)| Row {
            video: entry.video.clone(),
            is_current: current == Some(index),
            is_broken: entry.is_broken(),
        });
        rows.collect()
    }

    fn tell(&self, computer: Target, command: Command, cx: &mut Context<Self>) {
        self.computers.update(cx, |computers, cx| computers.command(computer, command, cx));
    }

    fn play(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        match (self.of, shared(video)) {
            (Some(computer), Some(video)) => {
                self.computers.update(cx, |computers, cx| computers.play_on(computer, video, cx));
            }
            (Some(_), None) => {}
            (None, _) => cx.emit(QueueEvent::Open(video.clone())),
        }
    }

    fn play_next(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        match (self.of, shared(video)) {
            (Some(computer), Some(video)) => self.tell(computer, Command::AddToQueue { video, is_next: true }, cx),
            (Some(_), None) => {}
            (None, _) => {
                let playing = self.player.read(cx).video().cloned();
                self.queue(cx).update(cx, |queue, cx| queue.add(video.clone(), true, playing, cx));
            }
        }
    }

    fn remove(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        match (self.of, shared(video)) {
            (Some(computer), Some(video)) => {
                self.tell(computer, Command::RemoveFromQueue { video: video.id }, cx);
            }
            (Some(_), None) => {}
            (None, _) => {
                self.queue(cx).update(cx, |queue, cx| queue.remove(&video.id, cx));
                self.offer_undo(text::queue::REMOVED.get(), cx);
            }
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        match self.of {
            Some(computer) => self.tell(computer, Command::ClearQueue, cx),
            None => {
                self.queue(cx).update(cx, Queue::clear);
                self.offer_undo(text::queue::CLEARED.get(), cx);
            }
        }
        self.close(cx);
    }

    fn queue(&self, cx: &App) -> Entity<Queue> {
        self.player.read(cx).queue().clone()
    }

    fn offer_undo(&self, text: &'static str, cx: &mut Context<Self>) {
        let (queue, player) = (self.queue(cx).downgrade(), self.player.downgrade());
        let undo = move |_: &mut Window, cx: &mut App| {
            let playing = player.read_with(cx, |player, _| player.video().map(|video| video.id.clone()));
            let playing = playing.ok().flatten();
            let _ = queue.update(cx, |queue, cx| queue.undo(playing.as_deref(), cx));
        };
        Notice::offer(text, text::common::UNDO.get(), Rc::new(undo), cx);
    }

    fn offer(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        let entry = |icon, name, act: fn(&mut Self, &Rc<Video>, &mut Context<Self>)| {
            let (this, video) = (cx.weak_entity(), video.clone());
            let act = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| act(this, &video, cx));
            };
            Entry::new(icon, name, Rc::new(act))
        };
        let mut entries = Vec::with_capacity(2);
        // Nobody knows whether a TV moves a video that is in its queue already, or has it twice then.
        if !matches!(self.of, Some(Target::Tv(_))) {
            entries.push(entry(Icon::Next, text::queue::PLAY_NEXT.get(), Self::play_next));
        }
        entries.push(entry(Icon::Delete, text::queue::REMOVE.get(), Self::remove));
        cx.emit(QueueEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    fn render_row(index: usize, row: &Row, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let Row { video, is_current, is_broken } = row;
        let (title, picture) = video.look(cx);
        let known = Some(title).filter(|title| !title.is_empty());
        let title = known.clone().unwrap_or_else(|| text::queue::UNNAMED_VIDEO.get().into());
        let waiting = known.is_none().then(|| div().py(px(4.0)).child(waiting_bar(0.6, theme)));
        let playing = is_current.then(|| {
            let shade = div().absolute().inset_0().rounded(px(RADIUS)).bg(black(0.6));
            shade.flex().items_center().justify_center().child(Icon::Play.view(24.0, white(1.0)))
        });
        // Its sign takes the place of the length, which can reach the middle with large letters.
        let badge = video.badge.clone().filter(|_| !is_current);
        let shown = Video { badge, ..video.as_ref().clone() };
        let line = if *is_broken { Some(text::queue::CANNOT_PLAY.get().into()) } else { video.channel.clone() };
        let (opened, asked) = (video.clone(), video.clone());
        div()
            .id(("queued", index))
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_selected(*is_current)
            .flex_none()
            .w_full()
            .h(px(row_height()))
            .pl(px(SIDE))
            .py(px(ABOVE))
            .flex()
            .gap(px(SIDE))
            .when(*is_current, |row| row.bg(theme.chip))
            .ripples(theme)
            .on_click(cx.listener(move |this, _, _, cx| this.play(&opened, cx)))
            .child(thumbnail(&shown, picture, PICTURE, PICTURE / ASPECT, RADIUS, theme).children(playing))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_ellipsis()
                            .text_size(px(14.0))
                            .line_height(px(20.0))
                            .font_weight(FontWeight::MEDIUM)
                            .children(known)
                            .children(waiting),
                    )
                    .children(line.map(|line| {
                        let words = div().mt(px(2.0)).truncate().text_size(px(12.0)).line_height(px(16.0));
                        words.text_color(theme.text_secondary).child(line)
                    })),
            )
            .child(
                div()
                    .id("queued-more")
                    .role(Role::Button)
                    .aria_label(word_or(Word::MoreActions, text::common::MORE.get(), cx))
                    .flex_none()
                    .size(px(MORE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .lights_up(theme)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.offer(&asked, cx);
                    }))
                    .child(Icon::MoreHorizontal.view(22.0, theme.text)),
            )
    }

    fn render_body(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(cx);
        self.follow_count(rows.len(), cx);
        self.scroll_by_drag(window, cx);
        if self.counted.0 != rows.len() {
            self.counted = (rows.len(), text::queue::videos(rows.len()).into());
        }
        let theme = cx.global::<Theme>();
        if rows.is_empty() {
            let words = div().p(px(24.0)).text_center().text_color(theme.text_secondary);
            return words.child(text::queue::EMPTY.get()).into_any_element();
        }
        let bar = div()
            .flex_none()
            .tall(BAR)
            .px(px(SIDE))
            .flex()
            .items_center()
            .justify_between()
            .text_color(theme.text_secondary)
            .child(self.counted.1.clone())
            .child(
                div()
                    .id("clear-queue")
                    .role(Role::Button)
                    .aria_label(text::queue::CLEAR_LABEL.get())
                    .occlude()
                    .tall(BAR)
                    .px(px(SIDE))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .lights_up(theme)
                    .on_click(cx.listener(|this, _, _, cx| this.clear(cx)))
                    .child(text::queue::CLEAR_BUTTON.get()),
            );
        let list = div()
            .id("queue")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .pb(window.insets().safe_area.bottom + px(SIDE))
            .children(rows.iter().enumerate().map(|(index, row)| self.render_place(index, row, window, cx)));
        let list = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(list)
            .child(Self::drag_area(cx))
            .children(self.render_dragged(&rows, cx));
        div().size_full().flex().flex_col().child(bar).child(list).into_any_element()
    }
}

// All rows are as high as this, so that one can be dragged past the others.
fn row_height() -> f32 {
    grown_row(ROW, 2.0 * ABOVE, &[(14.0, 20.0), (14.0, 20.0), (12.0, 18.0)])
}

fn shared(video: &Video) -> Option<SharedVideo> {
    VideoId::new(&video.id).map(|id| SharedVideo { id, is_short: false })
}

impl Render for QueueView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layer = div().absolute().inset_0();
        if !self.panel.is_there() {
            return layer;
        }
        let title = self.title.clone();
        let body = self.render_body(window, cx);
        let panel = self.panel.view(title, body, is_up(&self.scroll), |this: &mut Self| &mut this.panel, window, cx);
        let top = window.insets().safe_area.top;
        layer.children(panel.map(|panel| div().absolute().inset_0().top(top).child(panel)))
    }
}
