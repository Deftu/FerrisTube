use std::time::Duration;

use ferristube_extension::Info;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Context, Div, FocusHandle, Stateful, Styled, Task, Window, canvas, div, point, px,
};

use super::SettingsPage;
use super::extension_page::{ADDRESS, STREAMER_NOW};
use crate::extensions::{Choices, Extensions, is_on};
use crate::motion::{VANISH, paced};
use crate::settings::Settings;
use crate::theme::Theme;

const MARK_TIME: Duration = Duration::from_millis(1200);
const FADE_TIME: Duration = Duration::from_millis(250);

// The setting that the search led to.
pub struct Target {
    page: usize,
    id: &'static str,
    // Lets the search focus a control that isn't drawn yet.
    focus: FocusHandle,
    // Its place is only known once it's laid out.
    is_out_of_view: bool,
    mark: Mark,
    _timer: Task<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Shown,
    Fading,
    Gone,
}

impl SettingsPage {
    pub(super) fn jump(&mut self, setting: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setting) = self.search.setting(setting) else { return };
        let (page, id) = (setting.page, setting.id);
        let extension = self.pages.get(page).and_then(|entry| entry.page.extension());
        let is_active = extension.is_none_or(|info| {
            let saved = &cx.global::<Settings>().extensions;
            let is_available = |choices: &Choices| cx.global::<Extensions>().is_available(info, id, &choices.options);
            let needs_extension = [STREAMER_NOW.0, ADDRESS.0].contains(&id);
            (!needs_extension || is_on(info, saved)) && saved.get(info.id).is_none_or(is_available)
        });
        let can_focus = setting.has_control && is_active;

        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let has_field = |info: &Info| {
            let id = (info.id, id);
            can_focus
                && (self.focus_secret(id, window, cx)
                    || self.focus_list(id, window, cx)
                    || self.focus_text(id, window, cx))
        };
        if !extension.is_some_and(has_field) && can_focus {
            window.focus(&focus, cx);
        }
        let timer = cx.spawn(async move |this, cx| {
            for (time, mark) in [(MARK_TIME, Mark::Fading), (paced(FADE_TIME), Mark::Gone)] {
                cx.background_executor().timer(time).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(target) = &mut this.target {
                        target.mark = mark;
                        cx.notify();
                    }
                });
            }
        });
        self.target = Some(Target { page, id, focus, is_out_of_view: true, mark: Mark::Shown, _timer: timer });
        self.show(page, cx);
        if self.is_narrow && !can_focus {
            window.focus(&self.back_focus, cx);
        }
    }

    fn target(&self, id: &str) -> Option<&Target> {
        self.target.as_ref().filter(|target| target.page == self.open && target.id == id)
    }

    pub(super) fn reachable(&self, control: Stateful<Div>, id: &str, is_active: bool) -> Stateful<Div> {
        match self.target(id) {
            Some(target) => control.track_focus(&target.focus.clone().tab_stop(is_active)),
            None => control.tab_stop(is_active),
        }
    }

    pub(super) fn marked<T: ParentElement>(&self, mut row: T, id: &str, theme: &Theme, cx: &Context<Self>) -> T {
        let Some(target) = self.target(id) else { return row };
        if target.is_out_of_view {
            let this = cx.weak_entity();
            row = row.child(
                canvas(
                    move |bounds, window, cx| {
                        let _ = this.update(cx, |this, _| {
                            let scroll = &this.pages[this.open].scroll;
                            let view = scroll.bounds();
                            if bounds.top() < view.top() || bounds.bottom() > view.bottom() {
                                let y = scroll.offset().y + view.center().y - bounds.center().y;
                                scroll.set_offset(point(px(0.0), y.clamp(-scroll.max_offset().y, px(0.0))));
                            }
                            if let Some(target) = &mut this.target {
                                target.is_out_of_view = false;
                            }
                        });
                        window.request_animation_frame();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        let shade = div().absolute().inset_0().rounded(px(8.0)).bg(theme.link.opacity(0.2));
        match target.mark {
            Mark::Shown => row.child(shade),
            Mark::Fading => {
                let fade = Animation::new(FADE_TIME).with_easing(|time| VANISH.at(time));
                row.child(shade.with_animation("mark", fade, |shade, progress| shade.opacity(1.0 - progress)))
            }
            Mark::Gone => row,
        }
    }
}
