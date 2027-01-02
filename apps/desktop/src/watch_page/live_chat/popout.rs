use std::time::Duration;

use anyhow::Result;
use ferristube_gpui_sys::{Showing, show_window};
use ferristube_innertube::ReportForm;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, SharedString, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, div, px, size,
};

use super::{ChatPanel, ChatPanelEvent};
use crate::backend::Backend;
use crate::report_dialog::ReportDialog;
use crate::saved_windows::{PlaceKeeper, keep_chat};
use crate::settings::Settings;
use crate::theme::Theme;

const SIZE: (f32, f32) = (400.0, 680.0);
const SMALLEST: (f32, f32) = (300.0, 360.0);
const MARGIN: f32 = 8.0;
const NOTICE_TIME: Duration = Duration::from_secs(4);

// A chat in a window of its own, which stays while other videos play.
pub struct ChatWindow {
    panel: Entity<ChatPanel>,
    report: Entity<ReportDialog>,
    notice: Option<SharedString>,
    notice_timer: Option<Task<()>>,
    _place: PlaceKeeper,
    _subscriptions: [Subscription; 2],
}

impl ChatWindow {
    pub fn open(panel: Entity<ChatPanel>, cx: &mut App) -> Task<Result<WindowHandle<Self>>> {
        let bounds = Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
        let place = cx.global::<Settings>().windows.chat;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
            titlebar: Some(TitlebarOptions { title: Some("Live chat".into()), ..TitlebarOptions::default() }),
            inactive_frame_interval: None,
            // It gets its place before it shows. Without one, it has to show at once to get the size above.
            show: place.is_none(),
            ..WindowOptions::default()
        };
        cx.open_window(options, move |window, cx| {
            if place.is_some() {
                show_window(window, place, false, Showing::Usual, cx);
            }
            cx.new(|cx| Self::new(panel, window, cx))
        })
    }

    fn new(panel: Entity<ChatPanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let events = cx.subscribe(&panel, |this, _, event, cx| match event {
            ChatPanelEvent::Notice(text) => this.show_notice(text.clone(), cx),
            ChatPanelEvent::Report(form) => this.report(form.clone(), cx),
            // The page that opened this window does these.
            ChatPanelEvent::Open(_) | ChatPanelEvent::SignIn | ChatPanelEvent::PopOut => {}
        });
        let themes = cx.observe_global::<Theme>(|_, cx| cx.notify());
        Self {
            panel,
            report: cx.new(ReportDialog::new),
            notice: None,
            notice_timer: None,
            _place: PlaceKeeper::start(window, cx, keep_chat),
            _subscriptions: [events, themes],
        }
    }

    fn report(&mut self, form: ReportForm, cx: &mut Context<Self>) {
        if let Some(who) = cx.global::<Backend>().youtube.account().identity() {
            self.report.update(cx, |dialog, cx| dialog.open(who, form, cx));
        }
    }

    fn show_notice(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.notice = Some(text);
        self.notice_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE_TIME).await;
            let _ = this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for ChatWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        self.panel.update(cx, |panel, _| {
            panel.width = f32::from(view.width) - 2.0 * MARGIN;
            panel.height = f32::from(view.height) - 2.0 * MARGIN;
        });
        let theme = cx.global::<Theme>();
        let notice = self.notice.clone().map(|notice| {
            div().absolute().left_0().right_0().bottom(px(72.0)).px_4().flex().justify_center().child(
                div()
                    .px_4()
                    .py_3()
                    .rounded(px(8.0))
                    .bg(theme.inverse)
                    .text_color(theme.inverse_text)
                    .text_size(px(14.0))
                    .shadow_lg()
                    .child(notice),
            )
        });
        div()
            .relative()
            .size_full()
            .p(px(MARGIN))
            .bg(theme.background)
            .text_color(theme.text)
            .font_family(theme.font.clone())
            .child(self.panel.clone())
            .children(notice)
            .child(div().absolute().top_0().left_0().child(self.report.clone()))
    }
}
