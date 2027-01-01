use anyhow::Result;
use ferristube_innertube::{Comment, CommentBox, Comments, Order};
use gpui::{App, SharedString};

use crate::words::{Word, known};

pub struct CommentOrder {
    pub name: SharedString,
    pub description: Option<SharedString>,
    token: String,
    pub is_current: bool,
}

impl CommentOrder {
    // For `YouTube::comments`.
    pub fn token(&self) -> &str {
        &self.token
    }
}

// The comments below something, as they come in page by page.
pub struct CommentPages {
    // Reads like "56,674 Comments", once it is known.
    pub title: Option<SharedString>,
    pub orders: Vec<CommentOrder>,
    pub is_turned_off: bool,
    // Why, in YouTube's words.
    reason: Option<SharedString>,
    pub is_loaded: bool,
    pub has_failed: bool,
    next: Option<String>,
}

impl Default for CommentPages {
    fn default() -> Self {
        Self::new(None)
    }
}

impl CommentPages {
    // Without a token, comments are turned off.
    pub fn new(token: Option<String>) -> Self {
        Self {
            title: None,
            orders: Vec::new(),
            is_turned_off: token.is_none(),
            reason: None,
            is_loaded: false,
            has_failed: false,
            next: token,
        }
    }

    // Why there are none.
    pub fn explain(&mut self, message: Option<String>) {
        self.reason = message.map(Into::into);
    }

    // The comments in this order replace the ones that came before.
    pub fn choose_order(&mut self, chosen: usize) {
        for (index, order) in self.orders.iter_mut().enumerate() {
            order.is_current = index == chosen;
        }
        self.next = self.orders.get(chosen).map(|order| order.token.clone());
        self.has_failed = false;
    }

    // For a new try too.
    pub fn next_token(&mut self) -> Option<String> {
        let token = self.next.clone()?;
        self.has_failed = false;
        Some(token)
    }

    pub fn has_more(&self) -> bool {
        self.next.is_some() && !self.has_failed
    }

    pub fn receive(&mut self, page: Result<Comments>) -> Option<(Vec<Comment>, Option<CommentBox>)> {
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                log::error!("comments didn't load: {error:#}");
                self.has_failed = true;
                return None;
            }
        };
        if !self.is_loaded {
            self.title = page.count.map(SharedString::from);
        }
        if !page.orders.is_empty() {
            let order = |order: Order| CommentOrder {
                name: order.name.into(),
                description: order.description.map(Into::into),
                token: order.token,
                is_current: order.is_current,
            };
            self.orders = page.orders.into_iter().map(order).collect();
        }
        self.is_loaded = true;
        // A page without comments that still points to another one would load forever.
        self.next = page.next.filter(|_| !page.threads.is_empty());
        Some((page.threads, page.comment_box))
    }

    // What to say where there are no comments.
    pub fn message(&self, is_empty: bool) -> Option<SharedString> {
        if self.is_turned_off {
            Some(self.reason.clone().unwrap_or("Comments are turned off.".into()))
        } else if self.has_failed {
            Some("Comments didn't load.".into())
        } else if self.is_loaded && self.next.is_none() && is_empty {
            Some("No comments yet.".into())
        } else {
            None
        }
    }
}

// On the button that opens them.
#[derive(Clone, Debug, Default)]
pub struct ReplyCount {
    count: u32,
    // How many YouTube counted, and how it says that.
    theirs: Option<(u32, SharedString)>,
}

impl ReplyCount {
    pub fn new(count: u32, label: Option<String>) -> Self {
        Self { count, theirs: label.map(|label| (count, label.into())) }
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    // One that was just written or deleted counts at once.
    pub fn change(&mut self, is_there: bool) {
        self.count = if is_there { self.count + 1 } else { self.count.saturating_sub(1) };
    }

    pub fn label(&self, cx: &App) -> SharedString {
        match &self.theirs {
            Some((count, label)) if *count == self.count => label.clone(),
            _ => known(Word::ViewReplies, cx).unwrap_or_else(|| reply_label(self.count)),
        }
    }
}

fn reply_label(count: u32) -> SharedString {
    match count {
        0 => "View replies".into(),
        1 => "1 reply".into(),
        count @ 2..1000 => format!("{count} replies").into(),
        count => format!("{}K replies", f64::from(count / 100) / 10.0).into(),
    }
}
