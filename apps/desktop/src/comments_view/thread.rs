use ferristube_backend::ReplyCount;
use ferristube_innertube::Comment;
use ferristube_tidy::{Part, Parts};
use gpui::{App, Entity, Pixels, SharedString, Subscription, Task, Window, px};

use super::branches::{Branches, MAX_LEVEL, avatar_size};
use super::composer::Composer;
use super::entry::Entry;
use super::glide::{Glide, step};

const REPLY_TOP: f32 = 12.0;
const BUTTON_ROW: f32 = 52.0;
const TO_AVATAR: f32 = 24.0;
const TO_BUTTON: f32 = 30.0;
const GUESSED_BOX: f32 = 72.0;
// Below the last row of a thread.
const GAP: f32 = 16.0;

// A comment, then its replies and theirs, in the order they are drawn.
pub struct Thread {
    items: Vec<Item>,
    replies: ReplyCount,
    pub is_open: bool,
    // The height of everything below the comment and its box, while it changes.
    fold: Option<Glide>,
    hidden: Parts,
}

pub struct Item {
    pub key: u64,
    pub level: usize,
    below: u8,
    pub kind: Kind,
}

pub enum Kind {
    Comment(Box<CommentItem>),
    // More replies that can be loaded here.
    More { token: String, load: Option<Task<()>> },
}

pub struct CommentItem {
    pub entry: Entry,
    pub reply: Option<OpenBox>,
    pub edit: Option<OpenBox>,
}

pub struct OpenBox {
    pub composer: Entity<Composer>,
    height: Pixels,
    glide: Option<Glide>,
    pub is_leaving: bool,
    _events: Subscription,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Comment(usize),
    // The box for a reply to that comment.
    Reply(usize),
    More(usize),
    Show,
    Hide,
}

impl Row {
    pub fn is_below(self) -> bool {
        !matches!(self, Self::Comment(0) | Self::Reply(0))
    }
}

// Numbers for everything in the list, so it's still found after others came or went.
#[derive(Default)]
pub struct Keys(u64);

impl Keys {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

impl OpenBox {
    pub fn new(composer: Entity<Composer>, events: Subscription) -> Self {
        Self { composer, height: px(GUESSED_BOX), glide: None, is_leaving: false, _events: events }
    }

    pub fn appear(&mut self, cx: &App) {
        self.glide = Glide::from(self.glide.as_ref().map_or(px(0.0), Glide::height), cx);
        self.is_leaving = false;
    }

    // Without motion it's gone in the next step.
    pub fn leave(&mut self, cx: &App) {
        self.glide = Glide::from(self.height(), cx);
        self.is_leaving = true;
        if let Some(glide) = &mut self.glide {
            glide.go(px(0.0));
        }
    }

    fn height(&self) -> Pixels {
        self.glide.as_ref().map_or(self.height, Glide::height)
    }

    pub fn set_height(&mut self, height: Pixels) {
        self.height = height;
        if let Some(glide) = self.glide.as_mut().filter(|_| !self.is_leaving) {
            glide.go(height);
        }
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.composer.read(cx).is_in_use(window, cx)
    }
}

impl CommentItem {
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|edit| edit.is_focused(window, cx))
    }
}

impl Item {
    pub fn comment(&self) -> Option<&CommentItem> {
        match &self.kind {
            Kind::Comment(comment) => Some(comment),
            Kind::More { .. } => None,
        }
    }

    pub fn comment_mut(&mut self) -> Option<&mut CommentItem> {
        match &mut self.kind {
            Kind::Comment(comment) => Some(comment),
            Kind::More { .. } => None,
        }
    }
}

fn flatten(mut comment: Comment, level: usize, keys: &mut Keys, items: &mut Vec<Item>) {
    let replies = comment.replies.take();
    let entry = Entry::new(comment, level);
    let kind = Kind::Comment(Box::new(CommentItem { entry, reply: None, edit: None }));
    items.push(Item { key: keys.next(), level, below: 0, kind });
    let Some(replies) = replies else { return };
    let level = (level + 1).min(MAX_LEVEL);
    for reply in replies.threads {
        flatten(reply, level, keys, items);
    }
    items.extend(replies.next.map(|token| more(token, level, keys)));
}

fn more(token: String, level: usize, keys: &mut Keys) -> Item {
    Item { key: keys.next(), level, below: 0, kind: Kind::More { token, load: None } }
}

impl Thread {
    pub fn new(mut comment: Comment, hidden: Parts, keys: &mut Keys) -> Self {
        let replies = ReplyCount::new(comment.reply_count, comment.replies_label.take());
        let mut items = Vec::new();
        flatten(comment, 0, keys, &mut items);
        let mut thread = Self { items, replies, is_open: false, fold: None, hidden };
        thread.connect();
        thread
    }

    pub fn set_hidden(&mut self, hidden: Parts) {
        self.hidden = hidden;
        self.fold = None;
        self.connect();
    }

    pub fn has_pictures(&self) -> bool {
        !self.hidden.has(Part::CommentPictures)
    }

    // Goes right before the replies change.
    pub fn glide(&mut self, cx: &App) {
        self.fold = Glide::from(self.replies_height(), cx);
    }

    // Where the replies have to go is only known once they are measured.
    pub fn aim(&mut self) {
        let height = if self.is_open { self.all_replies_height() } else { px(BUTTON_ROW) };
        if let Some(fold) = &mut self.fold {
            fold.go(height);
        }
    }

    pub fn step(&mut self) {
        step(&mut self.fold);
        for comment in self.items.iter_mut().filter_map(Item::comment_mut) {
            comment.entry.step();
            if let Some(reply) = &mut comment.reply {
                step(&mut reply.glide);
                if reply.is_leaving && reply.glide.is_none() {
                    comment.reply = None;
                }
            }
        }
    }

    pub fn is_moving(&self) -> bool {
        let is_moving = |comment: &CommentItem| {
            comment.entry.is_moving() || comment.reply.as_ref().is_some_and(|reply| reply.glide.is_some())
        };
        self.fold.is_some() || self.items.iter().filter_map(Item::comment).any(is_moving)
    }

    // For a row that nobody sees move.
    pub fn settle(&mut self, row: Row) {
        match row {
            Row::Comment(index) => {
                if let Some(comment) = self.items.get_mut(index).and_then(Item::comment_mut) {
                    comment.entry.settle();
                }
            }
            Row::Reply(index) => {
                if let Some(comment) = self.items.get_mut(index).and_then(Item::comment_mut)
                    && let Some(reply) = &mut comment.reply
                    && !reply.is_leaving
                {
                    reply.glide = None;
                }
            }
            Row::More(_) | Row::Show | Row::Hide => {}
        }
    }

    // What shows of the replies while they open or close.
    pub fn fold(&self) -> Option<Pixels> {
        self.fold.as_ref().map(Glide::height)
    }

    fn all_replies_height(&self) -> Pixels {
        self.rows().filter(|row| row.is_below()).map(|row| self.height(row)).sum()
    }

    fn replies_height(&self) -> Pixels {
        self.fold().unwrap_or_else(|| self.all_replies_height())
    }

    pub fn total_height(&self) -> Pixels {
        let above = self.rows().take_while(|row| !row.is_below()).map(|row| self.height(row)).sum::<Pixels>();
        above + self.replies_height() + self.gap()
    }

    pub fn gap(&self) -> Pixels {
        px(GAP) * self.shown(self.first())
    }

    pub fn shown(&self, row: Row) -> f32 {
        match row {
            Row::Comment(index) => self.items[index].comment().map_or(1.0, |comment| comment.entry.shown()),
            Row::Reply(index) => self.open_reply(index).map_or(1.0, |reply| (reply.height() / reply.height).min(1.0)),
            Row::More(_) | Row::Show | Row::Hide => 1.0,
        }
    }

    pub fn is_leaving(&self, row: Row) -> bool {
        matches!(row, Row::Reply(index) if self.open_reply(index).is_some_and(|reply| reply.is_leaving))
    }

    pub fn key(&self) -> u64 {
        self.items[0].key
    }

    pub fn item(&self, index: usize) -> Option<&Item> {
        self.items.get(index)
    }

    pub fn item_mut(&mut self, index: usize) -> Option<&mut Item> {
        self.items.get_mut(index)
    }

    // Also those that are folded away, but not the ones that the person hides.
    pub fn readable_items(&mut self) -> impl Iterator<Item = &mut Item> {
        let count = if self.hidden.has(Part::Replies) { 1 } else { self.items.len() };
        self.items.iter_mut().take(count)
    }

    pub fn find(&self, key: u64) -> Option<usize> {
        self.items.iter().position(|item| item.key == key)
    }

    pub fn label(&self, cx: &App) -> SharedString {
        self.replies.label(cx)
    }

    // The first place to load replies from, while there are none yet.
    pub fn first_load(&self) -> Option<u64> {
        let first = self.items.get(1).filter(|_| self.items.len() == 2)?;
        matches!(first.kind, Kind::More { load: None, .. }).then_some(first.key)
    }

    pub fn has_replies(&self) -> bool {
        self.items.iter().skip(1).any(|item| item.comment().is_some())
    }

    // Puts loaded replies where the button for them was.
    pub fn replace_more(&mut self, index: usize, replies: Vec<Comment>, next: Option<String>, keys: &mut Keys) {
        let Some(level) = self.items.get(index).map(|item| item.level) else { return };
        let mut items = Vec::new();
        for reply in replies {
            flatten(reply, level, keys, &mut items);
        }
        items.extend(next.map(|token| more(token, level, keys)));
        self.items.splice(index..=index, items);
        self.connect();
    }

    pub fn add_reply(&mut self, index: usize, reply: Comment, keys: &mut Keys, cx: &App) {
        let Some(level) = self.items.get(index).map(|item| item.level + 1) else { return };
        let mut items = Vec::new();
        flatten(reply, level.min(MAX_LEVEL), keys, &mut items);
        if !self.is_open {
            self.glide(cx);
        } else if let Some(comment) = items.first_mut().and_then(Item::comment_mut) {
            comment.entry.appear(cx);
        }
        self.items.splice(index + 1..index + 1, items);
        self.replies.change(true);
        self.is_open = true;
        self.connect();
    }

    // Takes the replies to it away too.
    pub fn remove(&mut self, index: usize) {
        let Some(level) = self.items.get(index).map(|item| item.level) else { return };
        let count = self.items[index + 1..].iter().take_while(|item| item.level > level).count();
        self.items.drain(index..=index + count);
        self.replies.change(false);
        self.is_open &= self.has_replies();
        self.connect();
    }

    fn connect(&mut self) {
        // Below everything is the button that hides the replies.
        let mut below = u8::from(self.is_complete());
        let has_pictures = self.has_pictures();
        for item in self.items.iter_mut().rev() {
            if let Some(comment) = item.comment_mut() {
                comment.entry.show_picture(has_pictures);
            }
            item.below = below;
            below = match item.level.checked_sub(1) {
                Some(parent) => (below | 1 << parent) & ((1 << item.level) - 1),
                None => 0,
            };
        }
    }

    fn is_complete(&self) -> bool {
        self.items.len() > 1 && self.items.iter().all(|item| item.comment().is_some())
    }

    pub fn first(&self) -> Row {
        Row::Comment(0)
    }

    pub fn after(&self, row: Row) -> Option<Row> {
        let index = match row {
            Row::Comment(index) if self.open_reply(index).is_some() => return Some(Row::Reply(index)),
            Row::Comment(index) | Row::Reply(index) | Row::More(index) => index,
            Row::Show | Row::Hide => return None,
        };
        let next = self.items.get(index + 1);
        if self.hidden.has(Part::Replies) {
            return None;
        }
        if index == 0 && next.is_some() && !self.is_open && self.fold.is_none() {
            return Some(Row::Show);
        }
        match next.map(|item| &item.kind) {
            Some(Kind::Comment(_)) => Some(Row::Comment(index + 1)),
            Some(Kind::More { .. }) => Some(Row::More(index + 1)),
            None => self.is_complete().then_some(Row::Hide),
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = Row> {
        std::iter::successors(Some(self.first()), |row| self.after(*row))
    }

    pub fn comments(&self) -> impl Iterator<Item = &CommentItem> {
        self.items.iter().filter_map(Item::comment)
    }

    fn open_reply(&self, index: usize) -> Option<&OpenBox> {
        self.items.get(index)?.comment()?.reply.as_ref()
    }

    pub fn height(&self, row: Row) -> Pixels {
        match row {
            Row::Comment(index) => self.items[index].comment().map_or(px(0.0), |comment| comment.entry.height()),
            Row::Reply(index) => self.open_reply(index).map_or(px(0.0), OpenBox::height),
            Row::More(_) | Row::Show | Row::Hide => px(BUTTON_ROW),
        }
    }

    // Whether someone types in this row right now.
    pub fn has_focus(&self, row: Row, window: &Window, cx: &App) -> bool {
        match row {
            Row::Comment(index) => self.items[index].comment().is_some_and(|comment| comment.has_focus(window, cx)),
            Row::Reply(index) => self.open_reply(index).is_some_and(|reply| reply.is_focused(window, cx)),
            Row::More(_) | Row::Show | Row::Hide => false,
        }
    }

    pub fn is_measured(&self, row: Row, width: Pixels) -> bool {
        match row {
            Row::Comment(index) => self.items[index].comment().is_none_or(|comment| comment.entry.is_measured(width)),
            _ => true,
        }
    }

    pub fn level(&self, row: Row) -> usize {
        match row {
            Row::Comment(index) | Row::Reply(index) | Row::More(index) => self.items[index].level,
            Row::Show | Row::Hide => 1,
        }
    }

    pub fn top(&self, row: Row) -> f32 {
        match row {
            Row::Comment(index) if self.items[index].level > 0 => REPLY_TOP,
            Row::More(_) | Row::Show | Row::Hide => REPLY_TOP,
            _ => 0.0,
        }
    }

    pub fn branches(&self, row: Row) -> Branches {
        // They start at the pictures.
        if self.hidden.has(Part::Replies) || !self.has_pictures() {
            return Branches::default();
        }
        let level = self.level(row);
        match row {
            Row::Comment(index) => Branches {
                below: self.items[index].below,
                branch: (level > 0).then_some((level, TO_AVATAR)),
                avatar: Some((level, self.top(row) + avatar_size(level))),
            },
            Row::Reply(index) => Branches { below: self.items[index].below, ..Branches::default() },
            Row::More(index) => {
                Branches { below: self.items[index].below, branch: Some((level, TO_BUTTON)), avatar: None }
            }
            Row::Show | Row::Hide => Branches { branch: Some((1, TO_BUTTON)), ..Branches::default() },
        }
    }
}
