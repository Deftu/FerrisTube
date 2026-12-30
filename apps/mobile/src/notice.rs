use std::time::Duration;

use ferristube_ui::motion::Presence;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, SharedString, Task, Window, div, px};

use crate::tabs::TABS;

const STAYS: Duration = Duration::from_secs(4);

// A line that shows for a moment above the tabs.
pub struct Notice {
    text: SharedString,
    presence: Presence,
    end: Option<Task<()>>,
}

impl Notice {
    pub fn new() -> Self {
        Self { text: SharedString::default(), presence: Presence::hidden(), end: None }
    }

    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.presence.set(true);
        self.end = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| {
                this.presence.set(false);
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = self.presence.look(cx).map(|look| {
            look.follow(window);
            let theme = cx.global::<Theme>();
            div()
                .absolute()
                .left(px(12.0))
                .right(px(12.0))
                .bottom(window.insets().safe_area.bottom + px(TABS + 12.0))
                .px_4()
                .py_3()
                .rounded(px(8.0))
                .bg(theme.inverse)
                .text_color(theme.inverse_text)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .opacity(look.value)
                .child(self.text.clone())
        });
        div().absolute().inset_0().children(line)
    }
}
