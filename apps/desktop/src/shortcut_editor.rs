use ferristube_backend::{Word, word};
use ferristube_gpui_sys::SYSTEM;
use gpui::prelude::*;
use gpui::{
    Context, Div, ElementId, FocusHandle, FontWeight, KeyDownEvent, Keystroke, KeystrokeEvent, SharedString, Stateful,
    Subscription, Window, div, px, relative,
};

use crate::form::focusable;
use crate::icons::Icon;
use crate::key_press::{DIGITS, KeyPress};
use crate::keymap::Keymap;
use crate::settings::Settings;
use crate::shortcuts::{Entry, GROUPS, Shortcut};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const KEY_HEIGHT: f32 = 32.0;
const HELD_KEYS: &str = if SYSTEM.has_command_key {
    "Press a key, with Command, Option or Shift if you like. Escape cancels."
} else {
    "Press a key, with Ctrl, Alt or Shift if you like. Escape cancels."
};

// Every action with its keys, to change them.
pub struct ShortcutEditor {
    rows: Vec<Row>,
    reset_all: FocusHandle,
    task: Option<Task>,
    // Tells one recording from the next.
    recordings: usize,
}

struct Row {
    entry: &'static Entry,
    // Always there, unlike the keys.
    add: FocusHandle,
}

struct Task {
    row: usize,
    step: Step,
}

enum Step {
    // Waits for a key, instead of the one at that place.
    Record { replaced: Option<usize>, problem: Option<&'static str> },
    // Something else has the key.
    Confirm { keys: Vec<KeyPress>, question: SharedString, confirm: FocusHandle },
}

// Exists as long as the row that waits for a key is on screen.
struct Recorder(#[expect(dead_code, reason = "dropping it stops listening")] Subscription);

impl ShortcutEditor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let row = |entry| Row { entry, add: cx.focus_handle().tab_index(0).tab_stop(true) };
        Self {
            rows: Entry::all().map(row).collect(),
            reset_all: cx.focus_handle().tab_index(0),
            task: None,
            recordings: 0,
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.task.take().is_some() {
            cx.notify();
        }
    }

    fn record(&mut self, row: usize, replaced: Option<usize>, cx: &mut Context<Self>) {
        self.recordings += 1;
        self.task = Some(Task { row, step: Step::Record { replaced, problem: None } });
        cx.notify();
    }

    fn on_keystroke(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Task { row, step: Step::Record { replaced, problem } }) = &mut self.task else { return };
        let Keystroke { key, modifiers, .. } = &event.keystroke;
        let is_for_windows = modifiers.alt && matches!(key.as_str(), "f4" | "space");
        if key == "tab" || is_for_windows {
            return self.cancel(cx);
        }
        cx.stop_propagation();
        if key == "escape" {
            return self.cancel(cx);
        }
        let (row, replaced) = (*row, *replaced);
        let entry = self.rows[row].entry;
        let press = KeyPress::from_keystroke(&event.keystroke).and_then(|press| match entry.shortcut {
            Shortcut::Part if press.is_digit() => Ok(KeyPress { key: DIGITS.into(), ..press }),
            Shortcut::Part => Err("This one only works with the number keys. Press any of them."),
            _ => Ok(press),
        });
        match press {
            Err(reason) => {
                *problem = Some(reason);
                cx.notify();
            }
            Ok(press) => {
                let mut keys = Keymap::active().keys(entry.shortcut).to_vec();
                match replaced.and_then(|place| keys.get_mut(place)) {
                    Some(key) => *key = press,
                    None => keys.push(press),
                }
                let mut seen = Vec::with_capacity(keys.len());
                for key in keys {
                    if !seen.contains(&key) {
                        seen.push(key);
                    }
                }
                self.propose(row, seen, window, cx);
            }
        }
    }

    // Asks first when another action would lose a key.
    fn propose(&mut self, row: usize, keys: Vec<KeyPress>, window: &mut Window, cx: &mut Context<Self>) {
        let (entry, keymap) = (self.rows[row].entry, Keymap::active());
        let clash = keys.iter().find_map(|press| {
            let user = keymap.users(entry, press).next()?;
            Some(format!("{} is already used for “{}”.", press.name(), user.entry.name))
        });
        let Some(question) = clash else { return self.change(row, &keys, window, cx) };
        let confirm = cx.focus_handle().tab_index(0).tab_stop(true);
        window.focus(&confirm, cx);
        self.task = Some(Task { row, step: Step::Confirm { keys, question: question.into(), confirm } });
        cx.notify();
    }

    fn change(&mut self, row: usize, keys: &[KeyPress], window: &mut Window, cx: &mut Context<Self>) {
        let (entry, keymap) = (self.rows[row].entry, Keymap::active());
        let shortcuts = &mut cx.global_mut::<Settings>().shortcuts;
        for row in &self.rows {
            let used = keymap.keys(row.entry.shortcut);
            if row.entry.is_used_with(entry) && used.iter().any(|press| keys.contains(press)) {
                let left: Vec<_> = used.iter().filter(|press| !keys.contains(press)).cloned().collect();
                shortcuts.set(row.entry, &left);
            }
        }
        shortcuts.set(entry, keys);
        self.finish(row, window, cx);
    }

    fn finish(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.global::<Settings>().save(cx);
        self.task = None;
        window.focus(&self.rows[row].add, cx);
        // The tooltips name the keys.
        cx.refresh_windows();
    }

    fn remove(&mut self, row: usize, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut keys = Keymap::active().keys(self.rows[row].entry.shortcut).to_vec();
        if place < keys.len() {
            keys.remove(place);
            self.change(row, &keys, window, cx);
        }
    }

    fn reset_all(&mut self, cx: &mut Context<Self>) {
        cx.global_mut::<Settings>().shortcuts.clear();
        cx.global::<Settings>().save(cx);
        self.task = None;
        cx.refresh_windows();
    }

    fn render_row(&self, index: usize, keymap: &Keymap, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let Row { entry, add } = &self.rows[index];
        let keys = keymap.keys(entry.shortcut);
        let step = self.task.as_ref().filter(|task| task.row == index).map(|task| &task.step);
        let recorded = match step {
            Some(Step::Record { replaced, .. }) => Some(*replaced),
            _ => None,
        };
        let is_holding = entry.shortcut == Shortcut::PlayFast;
        let chips = keys.iter().enumerate().map(|(place, press)| {
            let name = if is_holding { format!("HOLD {}", press.name()) } else { press.name() };
            if entry.is_fixed() {
                return key_frame(("key", place), theme).cursor_default().tab_stop(false).child(name);
            }
            if recorded == Some(Some(place)) {
                return waiting(("key", place), theme, cx);
            }
            self.render_key(index, place, name.into(), theme, cx)
        });
        let hover = theme.chip;
        let can_add = !entry.is_fixed() && (entry.shortcut != Shortcut::Part || keys.is_empty());
        let adder = (can_add || recorded == Some(None)).then(|| {
            if recorded == Some(None) {
                return waiting("add", theme, cx).track_focus(add);
            }
            focusable("add", theme)
                .track_focus(add)
                .aria_label(SharedString::from(format!("Add a key for “{}”", entry.name)))
                .size(px(KEY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .hover(move |style| style.bg(hover))
                .tooltip(tooltip("Add a key"))
                .child(Icon::Add.view(20.0, theme.text))
                .on_click(cx.listener(move |this, _, _, cx| this.record(index, None, cx)))
        });
        let usual = entry.usual_keys();
        let reset = (!entry.is_fixed() && keys != usual).then(|| {
            text_button("reset", "Reset", theme)
                .aria_label(SharedString::from(format!("Reset “{}”", entry.name)))
                .on_click(cx.listener(move |this, _, window, cx| this.propose(index, usual.clone(), window, cx)))
        });
        let keys = div()
            .max_w(relative(0.6))
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap_1()
            .children(reset)
            .children(chips)
            .children(adder);
        let line = div()
            .min_h(px(KEY_HEIGHT))
            .flex()
            .items_center()
            .gap_4()
            .child(div().flex_1().min_w_0().child(entry.name))
            .child(keys);
        div()
            .id(("shortcut", index))
            .py_2()
            .border_b_1()
            .border_color(theme.outline)
            .child(line)
            .children(step.and_then(|step| self.render_step(index, step, theme, cx)))
    }

    fn render_key(
        &self,
        index: usize,
        place: usize,
        name: SharedString,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let hover = theme.chip;
        let strong = theme.chip_hover;
        let remove = div()
            .id("remove")
            .size(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(strong))
            .tooltip(tooltip("Remove"))
            .child(Icon::Close.view(14.0, theme.text_secondary))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.remove(index, place, window, cx);
            }));
        key_frame(("key", place), theme)
            .pr_1()
            .hover(move |style| style.bg(hover))
            .aria_label(SharedString::from(format!("{name}. Press Enter to change it, or Delete to remove it")))
            .child(name)
            .child(remove)
            .on_click(cx.listener(move |this, _, _, cx| this.record(index, Some(place), cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "delete" | "backspace") && !event.is_held {
                    cx.stop_propagation();
                    this.remove(index, place, window, cx);
                }
            }))
    }

    fn render_step(&self, index: usize, step: &Step, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let line = div().pt_1().flex().flex_wrap().items_center().justify_end().gap_2().text_size(px(12.0));
        let (keys, question, confirm) = match step {
            Step::Record { problem, .. } => {
                let text = problem.unwrap_or(HELD_KEYS);
                return Some(line.text_color(theme.text_secondary).child(text));
            }
            Step::Confirm { keys, question, confirm } => (keys.clone(), question.clone(), confirm),
        };
        let confirm = text_button("confirm", "Use it here", theme)
            .track_focus(confirm)
            .on_click(cx.listener(move |this, _, window, cx| this.change(index, &keys, window, cx)));
        let cancel =
            text_button("cancel", word(Word::Cancel, cx), theme).on_click(cx.listener(move |this, _, window, cx| {
                this.cancel(cx);
                window.focus(&this.rows[index].add, cx);
            }));
        Some(line.child(div().min_w_0().child(question)).child(confirm).child(cancel))
    }

    fn listen(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(&self.task, Some(Task { step: Step::Record { .. }, .. })) {
            return;
        }
        let this = cx.weak_entity();
        window.use_keyed_state(("shortcut-recorder", self.recordings), cx, move |_, cx| {
            Recorder(cx.intercept_keystrokes(move |event, window, cx| {
                let _ = this.update(cx, |this, cx| this.on_keystroke(event, window, cx));
            }))
        });
    }
}

fn key_frame(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    focusable(id, theme)
        .h(px(KEY_HEIGHT))
        .px_2()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(8.0))
        .bg(theme.chip)
        .whitespace_nowrap()
}

fn waiting(id: impl Into<ElementId>, theme: &Theme, cx: &Context<ShortcutEditor>) -> Stateful<Div> {
    key_frame(id, theme)
        .border_color(theme.link)
        .focus_visible({
            let ring = theme.link;
            move |style| style.border_color(ring)
        })
        .child("Press a key")
        .on_mouse_down_out(cx.listener(|this, _, _, cx| this.cancel(cx)))
}

fn text_button(id: &'static str, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    focusable(id, theme)
        .h(px(KEY_HEIGHT))
        .px_2()
        .flex()
        .items_center()
        .rounded(px(8.0))
        .text_color(theme.link)
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .hover(move |style| style.bg(hover))
        .child(label.into())
}

impl Render for ShortcutEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.listen(window, cx);
        let (theme, keymap) = (cx.global::<Theme>(), Keymap::active());
        let is_changed = !cx.global::<Settings>().shortcuts.is_empty();
        let mut first = 0;
        let groups = GROUPS.iter().filter_map(|group| {
            let rows = first..first + group.entries.len();
            first = rows.end;
            let offered = rows.filter(|index| self.rows[*index].entry.is_offered());
            let rows: Vec<_> = offered.map(|index| self.render_row(index, &keymap, theme, cx)).collect();
            let name = div().pb_1().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).child(group.name);
            (!rows.is_empty()).then(|| div().pt_4().child(name).children(rows))
        });
        let groups: Vec<_> = groups.collect();
        let reset_all = text_button("reset-all", "Reset all", theme)
            .track_focus(&self.reset_all.clone().tab_stop(is_changed))
            .when(!is_changed, |button| button.opacity(0.4).cursor_default())
            .on_click(cx.listener(|this, _, _, cx| this.reset_all(cx)));
        div()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .text_color(theme.text_secondary)
                    .child(div().flex_1().min_w_0().child(
                        "Click a key to change it, or + to add another one. Shortcuts don't work while you type.",
                    ))
                    .child(reset_all),
            )
            .children(groups)
    }
}
