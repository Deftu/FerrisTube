use ferristube_innertube::{ChatAuthor, ChatPeople};
use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, div, px};

use super::ChatPanel;
use super::line::{Line, LineBuilder};
use super::paint::Paint;
use super::row::{add_author, avatar, name_style};
use crate::theme::Theme;

const AVATAR: f32 = 24.0;

// Who takes part, ready to be drawn.
pub struct People {
    sent: ChatPeople,
    pub title: SharedString,
    rows: Vec<(Option<SharedString>, Line)>,
}

impl People {
    pub fn new(sent: ChatPeople, paint: &Paint) -> Self {
        let title = sent.title.clone().map_or("Participants".into(), Into::into);
        let rows = sent.people.iter().map(|person| Self::row(person, paint)).collect();
        Self { sent, title, rows }
    }

    pub fn repaint(&mut self, paint: &Paint) {
        self.rows = self.sent.people.iter().map(|person| Self::row(person, paint)).collect();
    }

    fn row(person: &ChatAuthor, paint: &Paint) -> (Option<SharedString>, Line) {
        let person = paint.disguise_author(person);
        let mut line = LineBuilder::default();
        add_author(&mut line, &person, name_style(&person, &paint.theme), &paint.theme);
        (person.avatar.map(Into::into), line.build())
    }
}

impl ChatPanel {
    pub(super) fn render_people(&self, people: &People, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let on_open = self.on_open(cx);
        let rows = people.rows.iter().enumerate().map(|(index, (picture, line))| {
            div()
                .w_full()
                .px_4()
                .py(px(6.0))
                .flex()
                .items_center()
                .gap_3()
                .child(avatar(picture.clone(), AVATAR, theme.chip.into()))
                .child(div().flex_1().min_w_0().child(line.view(("chat-person", index), &on_open)))
        });
        div().id("chat-people").flex_1().min_h_0().w_full().py_2().overflow_y_scroll().children(rows)
    }
}
