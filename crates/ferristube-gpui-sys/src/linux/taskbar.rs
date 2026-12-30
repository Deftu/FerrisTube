use std::cell::Cell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::Builder;

use anyhow::{Context, Result};
use gpui::{App, Window};
use zbus::blocking::Connection;
use zbus::zvariant::Value;

use crate::{ProgramIcon, Progress};

// From Unity. KDE's taskbar and the docks for GNOME know it too, and the others ignore it.
const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
const PATH: &str = "/dev/deftu/FerrisTube/Launcher";
const APP: &str = "application://dev.deftu.FerrisTube.desktop";

// Shows on the app's icon in the dock or the taskbar, where the desktop has one that can.
pub struct Taskbar {
    changes: Sender<Progress>,
    shown: Cell<Progress>,
}

impl Taskbar {
    pub fn of(_: &Window) -> Result<Self> {
        let (changes, received) = channel();
        Builder::new().name("launcher".into()).spawn(move || run(&received)).context("the launcher's thread")?;
        Ok(Self { changes, shown: Cell::new(Progress::None) })
    }

    pub fn show(&self, progress: Progress, _: &App) {
        if self.shown.replace(progress) != progress && self.changes.send(progress).is_err() {
            log::debug!("nobody shows the progress");
        }
    }
}

fn run(changes: &Receiver<Progress>) {
    let mut connection = None;
    for progress in changes {
        if let Err(error) = tell(&mut connection, progress) {
            // There is no bus, so there is nobody to show it.
            log::info!("no progress on the app's icon: {error:#}");
            return;
        }
    }
}

fn tell(connection: &mut Option<Connection>, progress: Progress) -> Result<()> {
    let connection = match connection {
        Some(connection) => connection,
        none => none.insert(Connection::session()?),
    };
    let (part, is_visible, is_urgent) = match progress {
        // It can't show that something runs without saying how far it is.
        Progress::None | Progress::Unknown => (0, false, false),
        Progress::Running(part) | Progress::Paused(part) => (part, true, false),
        Progress::Failed(part) => (part, true, true),
    };
    let properties = HashMap::from([
        ("progress", Value::from(f64::from(part.min(100)) / 100.0)),
        ("progress-visible", Value::from(is_visible)),
        ("urgent", Value::from(is_urgent)),
    ]);
    Ok(connection.emit_signal(None::<&str>, PATH, INTERFACE, "Update", &(APP, properties))?)
}

pub fn set_window_icon(_: &Window, _: ProgramIcon) -> Result<()> {
    Ok(())
}
