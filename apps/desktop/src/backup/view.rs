use std::mem::take;
use std::ops::Range;

use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Empty, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Role, SharedString, Stateful, Toggled, Window, div, px, relative, uniform_list,
};

use super::wanted::{Load, Row, Wanted, Work};
use super::{Backups, RestoreStep, RestoredStep, SaveStep, Step};
use crate::autoscroll::Scroller;
use crate::cleanup_page::{ListName, grouped, subscription_time};
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::scrollbar::scrollbar;
use crate::streamer::{covers, small_cover};
use crate::theme::Theme;

const WIDTH: f32 = 460.0;
const LIST_WIDTH: f32 = 560.0;
const ROW: f32 = 40.0;
const LIST: f32 = 320.0;
const SHORTEST_LIST: f32 = 120.0;
// What the dialog needs besides the list.
const AROUND_LIST: f32 = 330.0;
const PAGE_ROWS: isize = 7;

const STAYS: &str = "These stay as they are, whatever the file says: sharing your likes and dislikes, your Discord \
                     status, what extensions hear about private videos, opening YouTube links from other apps, the notice before your first download, and your \
                     downloads folder.";

// What the button on the right does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Save,
    Restore,
    ShowChannels,
    Subscribe,
    Check,
    SignIn,
}

impl SaveStep {
    fn is_ready(&self) -> bool {
        self.work.is_none() && (self.has_settings || self.has_subscriptions)
    }
}

impl RestoreStep {
    fn is_ready(&self) -> bool {
        self.work.is_none() && (self.has_settings || self.has_subscriptions)
    }

    fn channels(&self) -> usize {
        self.opened.channels.as_ref().map_or(0, Vec::len)
    }
}

impl Backups {
    // Its name, what it does, and whether it can be pressed.
    fn answer(&self) -> Option<(SharedString, Answer, bool)> {
        match &self.step {
            Step::None | Step::Problem(_) => None,
            Step::Save(step) => Some(("Save".into(), Answer::Save, step.is_ready())),
            Step::Restore(step) => Some(("Restore".into(), Answer::Restore, step.is_ready())),
            Step::Restored(step) => {
                step.channels.as_ref().map(|_| ("Choose channels".into(), Answer::ShowChannels, true))
            }
            Step::Channels => {
                let wanted = self.wanted.as_ref()?;
                if wanted.work.is_some() || wanted.is_over() {
                    return None;
                }
                if !self.is_signed_in() {
                    return Some(("Sign in".into(), Answer::SignIn, true));
                }
                if !self.is_right_account() {
                    return Some(("Check again".into(), Answer::Check, true));
                }
                match wanted.load {
                    Load::Failed => Some(("Try again".into(), Answer::Check, true)),
                    Load::Waiting | Load::Running(_) => Some(("Subscribe".into(), Answer::Subscribe, false)),
                    Load::Done => {
                        let count = ListName::Subscriptions.count(wanted.ticked());
                        Some((format!("Subscribe to {count}").into(), Answer::Subscribe, wanted.ticked() > 0))
                    }
                }
            }
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, answer, true)) = self.answer().filter(|_| self.is_open()) else { return };
        match answer {
            Answer::Save => self.choose_place(cx),
            Answer::Restore => self.restore(window, cx),
            Answer::ShowChannels => {
                if let Step::Restored(RestoredStep { channels, .. }) = &mut self.step
                    && let Some((channels, left_out)) = channels.take()
                {
                    self.want(channels, left_out, cx);
                }
            }
            Answer::Subscribe => {
                self.subscribe(cx);
                window.focus(&self.stops.second, cx);
            }
            Answer::Check => {
                self.check(cx);
                window.focus(&self.stops.close, cx);
            }
            Answer::SignIn => {
                self.close(window, cx);
                cx.emit(PageEvent::SignIn);
            }
        }
    }

    // The button beside "Close" in the list of channels.
    fn second(&self) -> Option<&'static str> {
        let wanted = self.wanted.as_ref().filter(|_| matches!(self.step, Step::Channels))?;
        if let Some(work) = &wanted.work {
            return (!work.is_stopping).then_some("Cancel");
        }
        let is_settled = matches!(wanted.load, Load::Done) && self.is_signed_in() && self.is_right_account();
        (is_settled && !wanted.report.is_empty() && !wanted.is_over()).then_some("Check again")
    }

    fn press_second(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_subscribing() {
            self.cancel(cx);
        } else {
            self.check(cx);
        }
        window.focus(&self.stops.close, cx);
    }

    // The list that can be ticked, if it's on screen.
    fn list(&self) -> Option<&Wanted> {
        let wanted = self.wanted.as_ref().filter(|_| matches!(self.step, Step::Channels))?;
        let is_there = matches!(wanted.load, Load::Done) && !wanted.rows.is_empty();
        (is_there && self.is_signed_in() && self.is_right_account()).then_some(wanted)
    }

    fn can_tick(&self) -> bool {
        self.list().is_some_and(|wanted| wanted.work.is_none())
    }

    fn can_have_subscriptions(&self) -> bool {
        match &self.step {
            Step::Restore(step) => step.channels() > 0 && self.is_signed_in() && !self.is_subscribing(),
            _ => self.is_signed_in(),
        }
    }

    fn all_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let stops = &self.stops;
        let mut all = Vec::new();
        if matches!(self.step, Step::Save(_) | Step::Restore(_)) {
            all.push(stops.settings.clone());
            all.extend(self.can_have_subscriptions().then(|| stops.subscriptions.clone()));
        }
        if self.list().is_some() {
            all.push(self.filter.focus_handle(cx));
            all.extend(self.can_tick().then(|| stops.tick.clone()));
            all.push(stops.list.clone());
        }
        all.extend(self.second().map(|_| stops.second.clone()));
        all.push(stops.close.clone());
        all.extend(self.answer().filter(|(.., is_ready)| *is_ready).map(|_| stops.confirm.clone()));
        all
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.all_stops(cx);
        match frame_key(event, &stops.iter().collect::<Vec<_>>(), window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => cx.notify(),
            None if self.stops.list.is_focused(window) => {
                if !self.on_list_key(event.keystroke.key.as_str()) {
                    return;
                }
                cx.notify();
            }
            None if event.keystroke.key == "down" && self.filter.focus_handle(cx).is_focused(window) => {
                window.focus(&self.stops.list, cx);
            }
            None => return,
        }
        cx.stop_propagation();
    }

    fn on_list_key(&mut self, key: &str) -> bool {
        let can_tick = self.can_tick();
        let Some(wanted) = &mut self.wanted else { return false };
        match key {
            "up" => wanted.move_by(-1),
            "down" => wanted.move_by(1),
            "pageup" => wanted.move_by(-PAGE_ROWS),
            "pagedown" => wanted.move_by(PAGE_ROWS),
            "home" => wanted.move_by(isize::MIN),
            "end" => wanted.move_by(isize::MAX),
            "space" if can_tick => wanted.toggle(wanted.cursor),
            _ => return false,
        }
        true
    }

    fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        match &mut self.step {
            Step::Save(step) => step.has_settings = !step.has_settings,
            Step::Restore(step) => step.has_settings = !step.has_settings,
            _ => {}
        }
        cx.notify();
    }

    fn toggle_subscriptions(&mut self, cx: &mut Context<Self>) {
        match &mut self.step {
            Step::Save(step) => step.has_subscriptions = !step.has_subscriptions,
            Step::Restore(step) => step.has_subscriptions = !step.has_subscriptions,
            _ => {}
        }
        cx.notify();
    }

    fn render_parts(&self, parts: [(bool, SharedString); 2], theme: &Theme, cx: &Context<Self>) -> Div {
        let [(has_settings, settings), (has_subscriptions, subscriptions)] = parts;
        let can_have = self.can_have_subscriptions();
        let settings = check_row("settings", "Settings", settings, has_settings, true, theme)
            .track_focus(&self.stops.settings)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_settings(cx)));
        let row =
            check_row("subscriptions", "Subscriptions", subscriptions, has_subscriptions && can_have, can_have, theme);
        let row = match can_have {
            true => row
                .track_focus(&self.stops.subscriptions)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_subscriptions(cx))),
            false => row,
        };
        div().pt_3().flex().flex_col().gap_1().child(settings).child(row)
    }

    fn render_save(&self, step: &SaveStep, theme: &Theme, cx: &Context<Self>) -> Div {
        let subscriptions = match self.is_signed_in() {
            true => "The channels you're subscribed to.",
            false => "You're signed out, so there are none to save.",
        };
        let settings = "Yours, those of every extension, and a list of the extensions you installed. You have to install \
                        those again yourself.";
        let parts = [(step.has_settings, settings.into()), (step.has_subscriptions, subscriptions.into())];
        let status = match (&step.work, step.problem) {
            (Some(_), _) if step.has_subscriptions => Some("Loading your subscriptions…"),
            (Some(_), _) => Some("Saving…"),
            (None, problem) => problem,
        };
        div()
            .child(self.render_parts(parts, theme, cx))
            .child(quiet(
                "Your sign-in and your keys are never in the file. Neither are your history and downloads.",
                theme,
            ))
            .children(status.map(|status| div().pt_3().child(status)))
    }

    fn render_restore(&self, step: &RestoreStep, theme: &Theme, cx: &Context<Self>) -> Div {
        let opened = &step.opened;
        let settings = match step.changed {
            0 => "All the same as yours now.".into(),
            1 => "1 is different from yours now.".into(),
            changed => format!("{} are different from yours now.", grouped(changed)),
        };
        let count = ListName::Subscriptions.count(step.channels());
        let subscriptions = match step.channels() {
            0 => "There are none in this file.".into(),
            _ if !self.is_signed_in() => format!("{count}. Sign in first to subscribe to them."),
            _ if self.is_subscribing() => format!("{count}. FerrisTube is still busy with those from another file."),
            _ => format!("{count}. You choose which ones next."),
        };
        let parts = [(step.has_settings, settings.into()), (step.has_subscriptions, subscriptions.into())];
        let saved_on = opened.saved_on.map(|day| format!("Saved on {}.", day.strftime("%-d %b %Y")));
        let left_out = (step.left_out > 0).then(|| match step.left_out {
            1 => "1 setting in the file can't be used here, so it's left out.".into(),
            count => format!("{} settings in the file can't be used here, so they're left out.", grouped(count)),
        });
        let newer = "This file is from a newer version of FerrisTube. What this version doesn't know is left out.";
        div()
            .children(saved_on.map(|text| quiet(text, theme)))
            .when(opened.is_newer, |body| body.child(div().pt_3().child(newer)))
            .child(self.render_parts(parts, theme, cx))
            .children(left_out.map(|text| quiet(text, theme)))
            .child(quiet(STAYS, theme))
            .child(quiet(
                "Your settings of today are kept in settings-before-restore.json, beside the settings file.",
                theme,
            ))
            .children(step.problem.map(|problem| div().pt_3().child(problem)))
    }

    fn render_channels(&self, wanted: &Wanted, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let body = div().pt_3().flex().flex_col().gap_3();
        let count = ListName::Subscriptions.count(wanted.count());
        let report = (!wanted.report.is_empty()).then(|| div().child(wanted.report.clone()));
        if !self.is_signed_in() {
            return body
                .children(report)
                .child(format!("There are {count} in this file. Sign in to subscribe to them."));
        }
        if wanted.work.is_none() && !self.is_right_account() {
            let text = "You're using another account now. Check again to see which channels it isn't subscribed to.";
            return body.children(report).child(text);
        }
        match wanted.load {
            Load::Waiting | Load::Running(_) => {
                return body.children(report).child("Looking up which channels you're subscribed to…");
            }
            Load::Failed => {
                return body.child("Your subscriptions didn't load. Check your internet connection and try again.");
            }
            Load::Done if wanted.rows.is_empty() => {
                return body.child(match report {
                    Some(report) => report,
                    None => div().child(format!("You're subscribed to every channel in this file ({count}).")),
                });
            }
            Load::Done => {}
        }
        let known = wanted.count() - wanted.rows.len();
        let is_untouched = wanted.report.is_empty() && wanted.work.is_none();
        let left_out = (wanted.left_out > 0 && is_untouched).then(|| match wanted.left_out {
            1 => quiet("1 line of the file isn't a channel on YouTube, so it's left out.", theme),
            count => quiet(
                format!("{} lines of the file aren't channels on YouTube, so they're left out.", grouped(count)),
                theme,
            ),
        });
        let intro = (is_untouched && known > 0).then(|| {
            div()
                .text_color(theme.text_secondary)
                .child(format!("{count} in the file. You're already subscribed to {}.", grouped(known)))
        });
        let time = subscription_time(wanted.ticked()).filter(|_| wanted.work.is_none()).map(|time| {
            quiet(format!("They go out one by one, which takes {time}. You can use FerrisTube meanwhile."), theme)
        });
        body.children(intro)
            .children(report)
            .children(wanted.work.as_ref().map(|work| render_work(work, theme)))
            .child(self.render_controls(wanted, theme, window, cx))
            .child(self.render_visible_list(wanted, theme, window, cx))
            .child(div().children(time).children(left_out))
    }

    fn render_controls(&self, wanted: &Wanted, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let focus = self.filter.focus_handle(cx);
        let border = if focus.is_focused(window) { theme.link } else { theme.outline };
        let filter = div()
            .h(px(36.0))
            .flex_1()
            .min_w_0()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .border_1()
            .border_color(border)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.filter.clone()));
        let (are_ticked, is_filtered) = (wanted.are_shown_ticked(), wanted.shown() < wanted.rows.len());
        let label = match (are_ticked, is_filtered) {
            (true, false) => "Untick all",
            (false, false) => "Tick all",
            (true, true) => "Untick these",
            (false, true) => "Tick these",
        };
        let tick = (wanted.work.is_none() && wanted.shown() > 0).then(|| {
            focusable("tick", theme)
                .track_focus(&self.stops.tick)
                .px_2()
                .rounded(px(4.0))
                .text_color(theme.link)
                .font_weight(FontWeight::MEDIUM)
                .hover(|style| style.underline())
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(wanted) = &mut this.wanted {
                        wanted.tick_shown(!are_ticked);
                    }
                    cx.notify();
                }))
        });
        let count = format!("{} of {} ticked", grouped(wanted.ticked()), grouped(wanted.rows.len()));
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(filter)
            .children(tick)
            .child(div().flex_none().text_color(theme.text_secondary).child(count))
    }

    fn render_visible_list(
        &self,
        wanted: &Wanted,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if !covers(Cover::Pages, cx) || wanted.is_uncovered {
            return self.render_list(wanted, theme, window, cx);
        }
        let text = "Streamer mode is on, so the channels are covered.";
        let on_show = cx.listener(|this, _: &ClickEvent, _, cx| {
            if let Some(wanted) = &mut this.wanted {
                wanted.is_uncovered = true;
            }
            cx.notify();
        });
        div().id("covered-channels").child(small_cover("show-channels", text, theme, on_show))
    }

    fn render_list(&self, wanted: &Wanted, theme: &Theme, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let room = (f32::from(window.viewport_size().height) - AROUND_LIST).clamp(SHORTEST_LIST, LIST);
        // The window doesn't shrink with every channel that is done.
        let done = wanted.work.as_ref().map_or(0, |work| work.done);
        let height = room.min((wanted.rows.len() + done) as f32 * ROW);
        let frame = focusable("channels", theme)
            .track_focus(&self.stops.list)
            .role(Role::List)
            .relative()
            .cursor_default()
            .h(px(height))
            .rounded(px(8.0));
        if wanted.shown() == 0 {
            return frame
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.text_secondary)
                .child("No channels match your filter");
        }
        let rows = cx.processor(|this, range: Range<usize>, window, cx| {
            range.filter_map(|at| this.render_row(at, window, cx)).collect::<Vec<_>>()
        });
        let scroll = wanted.scroll.0.borrow().base_handle.clone();
        frame
            .child(uniform_list("rows", wanted.shown(), rows).track_scroll(&wanted.scroll).size_full())
            .when(wanted.shown() as f32 * ROW > height, |frame| frame.child(scrollbar(&Scroller::Page(scroll))))
    }

    fn render_row(&self, at: usize, window: &Window, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let theme = cx.global::<Theme>();
        let wanted = self.wanted.as_ref()?;
        let Row { name, is_ticked, note, .. } = wanted.get(at)?;
        let has_cursor = wanted.cursor == at && self.stops.list.is_focused(window) && window.last_input_was_keyboard();
        let hover = theme.chip;
        let can_tick = wanted.work.is_none();
        let row = div()
            .id(("channel", at))
            .role(Role::CheckBox)
            .aria_label(name.clone())
            .aria_toggled(if *is_ticked { Toggled::True } else { Toggled::False })
            .w_full()
            .h(px(ROW))
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .when(has_cursor, |row| row.bg(theme.chip))
            .child(tick_mark(*is_ticked, theme).when(!can_tick, |mark| mark.opacity(0.5)))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .children(note.map(|note| {
                div().flex_none().pr_3().text_size(px(12.0)).text_color(theme.text_secondary).child(note.text())
            }));
        Some(if can_tick {
            row.cursor_pointer().hover(move |style| style.bg(hover)).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(wanted) = &mut this.wanted {
                    wanted.toggle(at);
                }
                cx.notify();
            }))
        } else {
            row
        })
    }
}

fn render_work(work: &Work, theme: &Theme) -> Div {
    let share = work.done as f32 / work.total.max(1) as f32;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(work.text())
        .child(
            div()
                .h(px(4.0))
                .rounded_full()
                .bg(theme.chip_hover)
                .child(div().h_full().w(relative(share)).rounded_full().bg(theme.link)),
        )
        .child(quiet("It goes on if you close this window, but not if you quit FerrisTube.", theme).pt_0())
}

fn quiet(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().pt_3().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text.into())
}

fn tick_mark(is_on: bool, theme: &Theme) -> Div {
    let mark = div().size(px(18.0)).flex_none().flex().items_center().justify_center().rounded(px(3.0)).border_2();
    if is_on {
        mark.bg(theme.link).border_color(theme.link).child(Icon::Check.view(16.0, theme.background))
    } else {
        mark.border_color(theme.text_secondary)
    }
}

fn check_row(
    id: &'static str,
    name: &'static str,
    detail: SharedString,
    is_on: bool,
    is_active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.chip;
    let text = div().flex_1().min_w_0().child(name).child(quiet(detail, theme).pt_0());
    focusable(id, theme)
        .role(Role::CheckBox)
        .aria_label(name)
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        .px_2()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(8.0))
        .child(tick_mark(is_on, theme))
        .child(text)
        .map(|row| match is_active {
            true => row.hover(move |style| style.bg(hover)),
            false => row.opacity(0.6).cursor_default(),
        })
}

impl Render for Backups {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open()
            && let Some(back) = self.back.take()
        {
            window.focus(&back, cx);
        }
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        if take(&mut self.is_new) {
            if self.back.is_none() {
                self.back = window.focused(cx);
            }
            let first = self.all_stops(cx).into_iter().next();
            window.focus(&first.unwrap_or(self.stops.close.clone()), cx);
        } else if self.is_open() && !self.all_stops(cx).iter().any(|stop| stop.is_focused(window)) {
            // The button that had the keys is gone, for example "Cancel" at the end.
            window.focus(&self.stops.close, cx);
        }
        let theme = cx.global::<Theme>();
        let (title, body): (_, AnyElement) = match &self.step {
            Step::None => return Empty.into_any_element(),
            Step::Save(step) => ("Save a backup", self.render_save(step, theme, cx).into_any_element()),
            Step::Problem(text) => ("Restore a backup", div().pt_3().child(*text).into_any_element()),
            Step::Restore(step) => ("Restore a backup", self.render_restore(step, theme, cx).into_any_element()),
            Step::Restored(step) => {
                ("Your settings are restored", div().pt_3().child(step.missing.clone()).into_any_element())
            }
            Step::Channels => {
                let body = self.wanted.as_ref().map(|wanted| self.render_channels(wanted, theme, window, cx));
                ("Channels to subscribe to", body.unwrap_or_else(div).into_any_element())
            }
        };
        let answer = self.answer();
        let has_work = !matches!(self.step, Step::Problem(_) | Step::Restored(_) | Step::Channels);
        let close = dialog_button("close", if has_work { "Cancel" } else { "Close" }, theme)
            .track_focus(&self.stops.close)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let second = self.second().map(|label| {
            dialog_button("second", label, theme)
                .track_focus(&self.stops.second)
                .on_click(cx.listener(|this, _, window, cx| this.press_second(window, cx)))
        });
        let confirm = answer.map(|(label, _, is_ready)| {
            let button = dialog_button("confirm", label, theme).track_focus(&self.stops.confirm).text_color(theme.link);
            match is_ready {
                true => button.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                false => button.opacity(0.5).cursor_default(),
            }
        });
        let buttons = second.into_iter().chain([close]).chain(confirm).collect();
        let width = if matches!(self.step, Step::Channels) { LIST_WIDTH } else { WIDTH };
        let this = cx.weak_entity();
        let dialog = Dialog { look, width, title: title.into(), body, buttons };
        let dialog = dialog.view_scrolled(Some(&self.scroll), theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
