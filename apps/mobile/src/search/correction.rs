use ferristube_innertube::Correction;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, EventEmitter, FontWeight, Role, SharedString, Window, div, px};

// "Showing results for", or "Did you mean", above what was found.
#[derive(Default)]
pub struct Corrections(Option<Shown>);

struct Shown {
    label: SharedString,
    query: SharedString,
    // "Search instead for" what was typed.
    original: Option<Original>,
}

struct Original {
    label: SharedString,
    query: SharedString,
    params: Option<String>,
}

// The person wants this search in place of the one that is there.
pub struct Corrected {
    pub query: SharedString,
    pub params: Option<String>,
}

impl EventEmitter<Corrected> for Corrections {}

impl Corrections {
    pub fn set(&mut self, correction: Option<Correction>, cx: &mut Context<Self>) {
        self.0 = correction.map(|correction| Shown {
            label: correction.label.into(),
            query: correction.query.into(),
            original: correction.original.map(|original| Original {
                label: original.label.into(),
                query: original.query.into(),
                params: original.params,
            }),
        });
        cx.notify();
    }
}

impl Render for Corrections {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let line = |id: &'static str, label: &SharedString, query: &SharedString, params: Option<String>| {
            let wanted = query.clone();
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(query.clone())
                .min_h(px(32.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(Corrected { query: wanted.clone(), params: params.clone() });
                }))
                .child(label.clone())
                .child(div().text_color(theme.link).font_weight(FontWeight::MEDIUM).child(query.clone()))
        };
        let lines = self.0.as_ref().map(|shown| {
            let original = shown.original.as_ref();
            div().px_3().py_2().child(line("corrected", &shown.label, &shown.query, None).text_size(px(16.0))).children(
                original.map(|original| {
                    let line = line("original", &original.label, &original.query, original.params.clone());
                    line.text_size(px(14.0)).text_color(theme.text_secondary)
                }),
            )
        });
        div().w_full().children(lines)
    }
}
