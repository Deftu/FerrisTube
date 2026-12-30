use ferristube_innertube::Question;
use gpui::prelude::*;
use gpui::{App, ClipboardItem, Context, Div, Stateful, Window, div, px};

use super::super::SettingsPage;
use super::super::buttons::button;
use super::super::rows::{card, heading, row};
use crate::extensions::Extensions;
use crate::navigation::PageEvent;
use crate::overlay::{Overlay, Status, preview};
use crate::theme::Theme;

pub const ADDRESS: (&str, &str) = ("overlay-address", "Address for OBS");
const NEW_ADDRESS: &str = "overlay-new-address";
const HOW: &str = "Start FerrisTube before OBS. In OBS, add a \u{201c}Browser\u{201d} source and paste the address.";

impl SettingsPage {
    pub(super) fn render_overlay_preview(theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let look = cx.global::<Extensions>().overlay()?.look;
        Some(div().mt_4().child(preview(look, theme)))
    }

    pub(super) fn render_overlay_address(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let overlay = cx.global::<Overlay>();
        let choices = overlay.choices()?;
        let (width, height) = choices.look.style.size();
        let has_address = overlay.address().is_some();
        let (id, name) = ADDRESS;
        let copy = self.reachable(button(id, "Copy address", theme), id, has_address).when(has_address, |copy| {
            copy.on_click(cx.listener(|_, _, _, cx| {
                if let Some(address) = cx.global::<Overlay>().address() {
                    cx.write_to_clipboard(ClipboardItem::new_string(address));
                    cx.emit(PageEvent::Notice("Address copied. Paste it into OBS.".into()));
                }
            }))
        });
        let renew = button(NEW_ADDRESS, "New address", theme)
            .on_click(cx.listener(|this, _, window, cx| this.ask_for_new_address(window, cx)));
        let address = row("overlay-address-row", name, Some(HOW), theme)
            .flex_wrap()
            .child(div().flex().flex_none().gap_2().child(renew).child(copy));
        let small = || div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary);
        let size = small().child(format!(
            "Set the source to {width} \u{d7} {height}. Other sizes work too. Keep the address to yourself: any \
             program on this computer that has it can see what you watch."
        ));
        let status = self.render_overlay_status(overlay.status(), choices.port, theme, cx);
        let writes_title = choices.writes_title;
        let file = writes_title.then(|| Self::render_title_file(theme, cx));
        Some(
            div()
                .child(heading("In OBS", None, theme))
                .child(
                    card(theme)
                        .child(self.marked(address, id, theme, cx))
                        .child(div().px(px(16.0)).pb_3().flex().flex_col().gap_2().child(size).children(status)),
                )
                .children(file),
        )
    }

    fn render_overlay_status(&self, status: Status, port: u16, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let line = || div().flex().flex_wrap().items_center().gap_3().text_color(theme.text);
        let again = || {
            button("overlay-again", "Try again", theme).on_click(cx.listener(|_, _, _, cx| {
                Overlay::open(cx);
                cx.notify();
            }))
        };
        Some(match status {
            Status::Off | Status::Starting | Status::Ready => return None,
            Status::Taken(free) => {
                let other = free.map(|free| {
                    button("overlay-other-port", format!("Use port {free}"), theme)
                        .on_click(cx.listener(move |_, _, _, cx| Overlay::take_port(free, cx)))
                });
                line()
                    .child(format!("Another program uses port {port}, so OBS can't get anything."))
                    .children(other)
                    .child(again())
            }
            Status::Failed => {
                line().child("The overlay didn't start. Try again, or make a new address.").child(again())
            }
        })
    }

    fn render_title_file(theme: &Theme, cx: &Context<Self>) -> Div {
        let path = cx.global::<Overlay>().title_file().path().to_owned();
        let shown = path.clone();
        // The path itself has the person's name in it, so it's never on screen.
        let copy = button("copy-title-file", "Copy path", theme).on_click(cx.listener(move |_, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
            cx.emit(PageEvent::Notice("Path copied.".into()));
        }));
        let show = button("show-title-file", "Show", theme).on_click(move |_, _, cx| cx.reveal_path(&shown));
        let buttons = div().flex().flex_none().gap_2().child(show).child(copy);
        let about = "In OBS, use a \u{201c}Text\u{201d} source that reads from this file.";
        let row: Stateful<Div> = row("title-file-row", "Text file", Some(about), theme).flex_wrap().child(buttons);
        div().mt_4().child(card(theme).child(row))
    }

    fn ask_for_new_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: "Make a new address?".into(),
            lines: vec!["The old one stops working. Copy the new one into OBS afterwards.".into()],
            answer: "Make a new one".into(),
        };
        let renew = |_: &mut Window, cx: &mut App| Overlay::renew(cx);
        self.confirm.update(cx, |confirm, cx| confirm.ask(question, renew, window, cx));
    }
}
