use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Empty, Entity, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle, SharedString, Window,
    div, point, px,
};

use crate::autoscroll::Scroller;
use crate::dialog::{Dialog, dialog_button};
use crate::key_press::KeyPress;
use crate::keymap::Keymap;
use crate::motion::Presence;
use crate::scrollbar::scrollbar;
use crate::shortcut_editor::ShortcutEditor;
use crate::shortcuts::{Entry, GROUPS, Group, Shortcut};
use crate::theme::Theme;

const WIDTH: f32 = 880.0;
const TWO_COLUMNS_FROM: f32 = 760.0;
// The dialog without its body, and the space around it.
const FRAME: f32 = 184.0;
// More than there are places to stop at in the whole window.
const MAX_STOPS: usize = 2000;

pub struct ShortcutsDialog {
    presence: Presence,
    // One group after the other, like the website's two columns.
    groups: Vec<(&'static Group, Vec<SharedString>)>,
    scroll: ScrollHandle,
    // Only while the keys are being changed.
    editor: Option<Entity<ShortcutEditor>>,
    frame: FocusHandle,
    dismiss: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
}

impl ShortcutsDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            groups: Vec::new(),
            scroll: ScrollHandle::new(),
            editor: None,
            frame: cx.focus_handle(),
            dismiss: cx.focus_handle().tab_index(0).tab_stop(true),
            back: None,
        }
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_shown() {
            return self.close(window, cx);
        }
        self.editor = None;
        self.list_keys();
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.back = window.focused(cx);
        self.presence.set(true);
        cx.defer_in(window, |this, window, cx| window.focus(&this.dismiss, cx));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn list_keys(&mut self) {
        let keymap = Keymap::active();
        let names = |group: &Group| group.entries.iter().map(|entry| key_names(entry, &keymap)).collect();
        let groups = GROUPS.iter().filter(|group| group.entries.iter().any(Entry::is_offered));
        self.groups = groups.map(|group| (group, names(group))).collect();
    }

    fn toggle_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = match self.editor.take() {
            Some(_) => None,
            None => Some(cx.new(ShortcutEditor::new)),
        };
        self.list_keys();
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    // There is nowhere else to go with Tab while the dialog is open.
    fn move_focus(&self, is_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        for _ in 0..MAX_STOPS {
            if is_back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            if self.frame.contains_focused(window, cx) {
                return;
            }
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "tab" => self.move_focus(event.keystroke.modifiers.shift, window, cx),
            // Space presses the button.
            "space" => return,
            _ if Scroller::Page(self.scroll.clone()).scroll_by_key(&event.keystroke, window, cx) => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_groups(&self, is_wide: bool, theme: &Theme) -> AnyElement {
        let mut groups = self.groups.iter().map(|(group, keys)| render_group(group, keys, theme));
        let columns = div().when(is_wide, |columns| columns.flex().gap_8());
        let column = || div().when(is_wide, |column| column.flex_1().min_w_0());
        columns.child(column().children(groups.next())).child(column().children(groups)).into_any_element()
    }
}

fn key_names(entry: &Entry, keymap: &Keymap) -> SharedString {
    if !entry.is_offered() {
        return SharedString::default();
    }
    let names: Vec<_> = keymap.keys(entry.shortcut).iter().map(KeyPress::name).collect();
    let names = names.join(" or ");
    if entry.shortcut == Shortcut::PlayFast && !names.is_empty() { format!("HOLD {names}") } else { names }.into()
}

fn render_group(group: &Group, keys: &[SharedString], theme: &Theme) -> Div {
    // What has no key can only be found where the keys are changed.
    let rows = group.entries.iter().zip(keys).filter(|(_, keys)| !keys.is_empty()).map(|(entry, keys)| {
        div()
            .py_2()
            .flex()
            .gap_4()
            .border_b_1()
            .border_color(theme.outline)
            .child(div().flex_1().min_w_0().child(entry.name))
            .child(div().flex_none().text_color(theme.text_secondary).child(keys.clone()))
    });
    div()
        .pt_4()
        .child(div().pb_1().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).child(group.name))
        .children(rows)
}

impl Render for ShortcutsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let view = window.viewport_size();
        let content = match &self.editor {
            Some(editor) => editor.clone().into_any_element(),
            None => self.render_groups(view.width >= px(TWO_COLUMNS_FROM), theme),
        };
        let body = div()
            .relative()
            .flex()
            .max_h(view.height - px(FRAME))
            .child(
                div()
                    .id("shortcuts")
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().pr_5().child(content)),
            )
            .child(scrollbar(&Scroller::Page(self.scroll.clone())));
        let dismiss = dialog_button("dismiss", "Dismiss", theme)
            .track_focus(&self.dismiss)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let change = dialog_button("change-keys", if self.editor.is_some() { "Done" } else { "Change keys" }, theme)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_editor(cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: "Keyboard shortcuts".into(),
            body: body.into_any_element(),
            buttons: vec![change, dismiss],
        };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().track_focus(&self.frame).on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
