use std::rc::Rc;

use ferristube_extension::{Entry as Listed, Info, Kind, OptionInfo, Options, Value};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, KeyDownEvent, SharedString, Stateful, Window, div, px, unread};

use super::SettingsPage;
use super::rows::{OFF, SIDE, heading, row, switch_row, value};
use super::words::{Words, note, steps};
use crate::letters::{are_large, around};
use crate::sheet::{Entry, Menu};
use crate::soon::wide_button;
use crate::tools::Tools;
use crate::top_bar::icon_button;

impl SettingsPage {
    pub(super) fn set_option(info: &'static Info, id: &'static str, value: Value, cx: &mut App) {
        Tools::change(info, |choices| choices.options.set(id, value), cx);
        cx.refresh_windows();
    }

    // `has` says which options there are on a phone.
    pub(super) fn render_options(
        &self,
        info: &'static Info,
        has: fn(&str) -> Option<Words>,
        is_active: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let options = Tools::options(info, cx);
        let groups = info.options.chunk_by(|_, next| !matches!(next.kind, Kind::Heading)).filter_map(|group| {
            let rows = group.iter().filter(|option| !matches!(option.kind, Kind::Heading)).filter_map(|option| {
                let words = has(option.id)?;
                let is_available = cx.global::<Tools>().is_available(info, option.id, options);
                is_available.then(|| self.render_option(info, option, words, options, theme, cx))
            });
            let rows: Vec<_> = rows.collect();
            let title = group.first().filter(|first| matches!(first.kind, Kind::Heading));
            let title = title.and_then(|title| has(title.id)).map(|words| heading(words.name));
            (!rows.is_empty()).then(|| div().children(title).children(rows))
        });
        let groups = div().relative().children(groups.collect::<Vec<_>>());
        if is_active {
            return groups;
        }
        // Whatever was chosen stays to be seen, but only counts once the tool is on.
        div()
            .relative()
            .child(unread(groups.opacity(OFF), true))
            .child(div().id("off").absolute().inset_0().block_mouse_except_scroll())
    }

    fn render_option(
        &self,
        info: &'static Info,
        option: &'static OptionInfo,
        words: Words,
        options: &Options,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = option.id;
        let name = SharedString::from(words.name);
        match option.kind {
            Kind::Switch { .. } => {
                let is_on = options.is_on(info, id);
                switch_row(id, name, note(info, id), is_on, theme)
                    .on_click(move |_, _, cx| Self::set_option(info, id, Value::Switch(!is_on), cx))
                    .into_any_element()
            }
            Kind::Choice { choices, .. } => {
                let chosen = choices.iter().find(|choice| choice.id == options.choice(info, id));
                let shown = chosen.map_or("", |choice| choice.name);
                let offer = cx.listener(move |_, _, _, cx| {
                    let options = Tools::options(info, cx);
                    let entries = choices.iter().map(|choice| {
                        let is_chosen = options.choice(info, id) == choice.id;
                        let pick = move |_: &mut Window, cx: &mut App| {
                            Self::set_option(info, id, Value::Choice(choice.id.to_owned()), cx);
                        };
                        Entry::choice(choice.name, is_chosen, Rc::new(pick))
                    });
                    Self::offer(words.name, entries.collect(), cx);
                });
                row(id, name, note(info, id), theme).child(value(shown, theme)).on_click(offer).into_any_element()
            }
            Kind::Number { unit, .. } => {
                let label = move |number: f64| SharedString::from(format!("{number} {unit}"));
                let now = options.number(info, id);
                let offer = cx.listener(move |_, _, _, cx| {
                    let entries = steps(id).iter().map(|step| {
                        let pick = move |_: &mut Window, cx: &mut App| {
                            Self::set_option(info, id, Value::Number(*step), cx);
                        };
                        Entry::choice(label(*step), (now - step).abs() < f64::EPSILON, Rc::new(pick))
                    });
                    Self::offer(words.name, entries.collect(), cx);
                });
                row(id, name, note(info, id), theme).child(value(label(now), theme)).on_click(offer).into_any_element()
            }
            Kind::List { .. } => self.render_list(info, id, words.name, options, theme, cx).into_any_element(),
            Kind::Heading | Kind::Secret { .. } | Kind::Text { .. } => div().into_any_element(),
        }
    }

    pub(super) fn offer(title: &'static str, entries: Vec<Entry>, cx: &mut Context<Self>) {
        Self::offer_with(title, None, entries, cx);
    }

    pub(super) fn offer_with(
        title: &'static str,
        note: Option<&'static str>,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) {
        let menu = Menu { title: Some(title.into()), note: note.map(Into::into), entries, ..Menu::default() };
        cx.emit(crate::destination::PageEvent::Menu(menu));
    }

    fn render_list(
        &self,
        info: &'static Info,
        id: &'static str,
        name: &'static str,
        options: &Options,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let entries = options.list(info, id).cloned().enumerate().map(|(index, entry): (usize, Listed)| {
            let shown = SharedString::from(entry.name.as_ref().unwrap_or(&entry.text));
            let remove = icon_button("remove", Icon::Close, "Remove", 20.0, theme).on_click(move |_, _, cx| {
                Tools::change(info, |choices| choices.options.remove(info, id, &entry), cx);
                cx.refresh_windows();
            });
            div()
                .id((id, index))
                .pl(px(SIDE))
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_size(px(16.0)).child(shown))
                .child(remove)
        });
        let field = self.field(id).map(|field| {
            div()
                .px(px(SIDE))
                .py_2()
                .flex()
                .items_center()
                .gap_2()
                // What the field asks for needs the whole width then.
                .when(are_large(), |row| row.flex_wrap().justify_end())
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" {
                        cx.stop_propagation();
                        this.submit(id, window, cx);
                    }
                }))
                .child(
                    div()
                        .map(|field| if are_large() { field.w_full() } else { field.flex_1() })
                        .h(px(around(40.0, 16.0)))
                        .px_4()
                        .rounded_full()
                        .bg(theme.chip)
                        .text_size(px(16.0))
                        .child(field),
                )
                .child(
                    wide_button("add", "Add", theme)
                        .on_click(cx.listener(move |this, _, window, cx| this.submit(id, window, cx))),
                )
        });
        div()
            .id(id)
            .child(div().px(px(SIDE)).pt_3().text_size(px(16.0)).line_height(px(22.0)).child(name))
            .children(entries.collect::<Vec<_>>())
            .children(field)
            .children(self.problem(id).map(|problem| {
                div().px(px(SIDE)).pb_2().text_size(px(13.0)).text_color(theme.text_secondary).child(problem)
            }))
    }
}
