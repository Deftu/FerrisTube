use std::sync::{Arc, Mutex, Once, PoisonError};

use anyhow::Result;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon as Shown, TrayIconBuilder, TrayIconEvent};

use crate::icon::icon;
use crate::{Labels, Pick, TrayIcon};

const OPEN: &str = "open";
const QUIT: &str = "quit";

// The crate takes its handlers once and for all, but the icon comes and goes.
static PICKS: Mutex<Option<UnboundedSender<Pick>>> = Mutex::new(None);
static HANDLERS: Once = Once::new();

// Goes away with this. Belongs to the thread that made it, which has to handle messages.
pub struct Tray {
    icon: Shown,
}

impl Tray {
    pub const IS_SUPPORTED: bool = true;

    // Only one can show at a time.
    pub fn show(labels: &Labels, picture: TrayIcon) -> Result<(Self, UnboundedReceiver<Pick>)> {
        HANDLERS.call_once(|| {
            MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| match event.id.as_ref() {
                OPEN => send(Pick::Open),
                QUIT => send(Pick::Quit),
                _ => {}
            })));
            TrayIconEvent::set_event_handler(Some(|event| {
                let TrayIconEvent::Click { button, button_state, .. } = event else { return };
                if (button, button_state) == (MouseButton::Left, MouseButtonState::Up) {
                    send(Pick::Open);
                }
            }));
        });
        let menu = Menu::with_items(&[
            &MenuItem::with_id(OPEN, labels.open, true, None),
            &MenuItem::with_id(QUIT, labels.quit, true, None),
        ])?;
        let icon = TrayIconBuilder::new()
            .with_tooltip(labels.name)
            .with_icon(icon(picture)?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        let (picks, picked) = unbounded();
        *PICKS.lock().unwrap_or_else(PoisonError::into_inner) = Some(picks);
        Ok((Self { icon }, picked))
    }

    pub fn set_icon(&self, picture: TrayIcon) -> Result<()> {
        Ok(self.icon.set_icon(Some(icon(picture)?))?)
    }
}

fn send(pick: Pick) {
    if let Some(picks) = &*PICKS.lock().unwrap_or_else(PoisonError::into_inner) {
        let _ = picks.unbounded_send(pick);
    }
}
