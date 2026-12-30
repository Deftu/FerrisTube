use super::{host::Host, input_settings, text_edits};
use gpui::{FocusId, PlatformInputHandler, TextInputConfiguration, TextInputStateChange};
use std::cell::{Cell, RefCell};

/// The field with the focus and the keyboard's connection to it.
///
/// GPUI hands its handler over again with each frame, and takes it away while it draws.
#[derive(Default)]
pub(crate) struct TextSession {
    handler: RefCell<Option<PlatformInputHandler>>,
    field: Cell<Option<FocusId>>,
    configuration: RefCell<TextInputConfiguration>,
    is_keyboard_editing: Cell<bool>,
}

impl TextSession {
    pub(crate) fn set_handler(&self, handler: PlatformInputHandler, host: Option<&Host>) {
        let field = handler.focus_id();
        *self.handler.borrow_mut() = Some(handler);
        let Some(host) = host else { return };
        if self.field.replace(field) != field {
            host.restart_input();
            if field.is_some() {
                host.show_keyboard();
            }
        } else {
            host.sync_input();
        }
    }

    pub(crate) fn take_handler(&self) -> Option<PlatformInputHandler> {
        self.handler.borrow_mut().take()
    }

    pub(crate) fn set_configuration(&self, configuration: TextInputConfiguration, host: Option<&Host>) {
        *self.configuration.borrow_mut() = configuration;
        if let Some(host) = host {
            host.restart_input();
        }
    }

    pub(crate) fn state_changed(&self, change: TextInputStateChange, host: Option<&Host>) {
        if change == TextInputStateChange::FocusLost {
            self.field.set(None);
        }
        let Some(host) = host else { return };
        match change {
            TextInputStateChange::FocusGained => {
                host.restart_input();
                host.show_keyboard();
            }
            TextInputStateChange::FocusLost => {
                host.hide_keyboard();
                host.restart_input();
            }
            // The keyboard knows about its own edits, and would lose its composition.
            _ if self.is_keyboard_editing.get() => {}
            TextInputStateChange::SelectionChanged => host.sync_input(),
            TextInputStateChange::ContentChanged => host.restart_input(),
        }
    }

    /// Input type and IME options, or nothing if no field has the focus.
    pub(crate) fn settings_for_keyboard(&self) -> Option<[i32; 2]> {
        self.with_field(|_| ())?;
        Some(input_settings::for_keyboard(&self.configuration.borrow()))
    }

    pub(crate) fn state(&self) -> Option<[i32; 5]> {
        self.with_field(text_edits::state)?
    }

    pub(crate) fn with_field<R>(&self, use_field: impl FnOnce(&mut PlatformInputHandler) -> R) -> Option<R> {
        // The handler runs code of the app, which may come back here.
        let mut handler = self.handler.borrow_mut().take()?;
        let result = handler.query_accepts_focused_text_input().then(|| use_field(&mut handler));
        self.handler.borrow_mut().get_or_insert(handler);
        result
    }

    /// Runs an edit of the keyboard.
    pub(crate) fn edit(&self, edit: impl FnOnce(&mut PlatformInputHandler)) {
        self.while_editing(|| self.with_field(edit));
    }

    /// Runs something that edits the field for the keyboard, which then isn't started again for it.
    pub(crate) fn while_editing<R>(&self, edit: impl FnOnce() -> R) -> R {
        let before = self.is_keyboard_editing.replace(true);
        let result = edit();
        self.is_keyboard_editing.set(before);
        result
    }
}
