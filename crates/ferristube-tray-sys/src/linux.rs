use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc::channel;
use std::thread::Builder;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem, OfflineReason, ToolTip, Tray as Item};
use png::{ColorType, Decoder, Transformations};

use crate::{Labels, Pick, TrayIcon};

const ID: &str = "dev.deftu.FerrisTube";
// A desktop that hangs must not take the window with it.
const PATIENCE: Duration = Duration::from_secs(2);
// Flatpak puts it into every program's file system.
const SANDBOX: &str = "/.flatpak-info";

// Goes away with this. Only desktops with a place for such icons have one: KDE, Cinnamon, XFCE and others, and GNOME with
// an extension.
pub struct Tray {
    handle: Handle<Shown>,
}

struct Shown {
    name: String,
    open: String,
    quit: String,
    icon: Icon,
    picks: UnboundedSender<Pick>,
}

impl Tray {
    pub const IS_SUPPORTED: bool = true;

    // Fails where nobody would show the icon, so that no window is hidden without a way back.
    pub fn show(labels: &Labels, picture: TrayIcon) -> Result<(Self, UnboundedReceiver<Pick>)> {
        let (picks, picked) = unbounded();
        let shown = Shown {
            name: labels.name.to_owned(),
            open: labels.open.to_owned(),
            quit: labels.quit.to_owned(),
            icon: icon(picture)?,
            picks,
        };
        let (sender, receiver) = channel();
        Builder::new().name("tray".into()).spawn(move || {
            // A sandbox doesn't let programs take the usual name on the bus.
            let handle = shown.disable_dbus_name(Path::new(SANDBOX).exists()).spawn();
            if let Err(late) = sender.send(handle)
                && let Ok(handle) = late.0
            {
                handle.shutdown();
            }
        })?;
        match receiver.recv_timeout(PATIENCE).context("the desktop doesn't answer")? {
            Ok(handle) => Ok((Self { handle }, picked)),
            Err(error) => bail!("this desktop has no place for icons: {error}"),
        }
    }

    pub fn set_icon(&self, picture: TrayIcon) -> Result<()> {
        let icon = icon(picture)?;
        self.handle.update(|shown| shown.icon = icon).context("the icon is gone")
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.handle.shutdown();
    }
}

impl Item for Shown {
    fn id(&self) -> String {
        ID.to_owned()
    }

    fn title(&self) -> String {
        self.name.clone()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![self.icon.clone()]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: self.name.clone(), ..ToolTip::default() }
    }

    fn activate(&mut self, _: i32, _: i32) {
        self.pick(Pick::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, pick: Pick| -> MenuItem<Self> {
            let activate = Box::new(move |shown: &mut Self| shown.pick(pick));
            StandardItem { label: label.to_owned(), activate, ..StandardItem::default() }.into()
        };
        vec![item(&self.open, Pick::Open), item(&self.quit, Pick::Quit)]
    }

    // The place for icons has gone, like when the person switches off the extension that made it. The window has to come
    // back then. The icon does by itself, if the place does.
    fn watcher_offline(&self, _: OfflineReason) -> bool {
        self.pick(Pick::Open);
        true
    }
}

impl Shown {
    fn pick(&self, pick: Pick) {
        let _ = self.picks.unbounded_send(pick);
    }
}

fn icon(icon: TrayIcon) -> Result<Icon> {
    let mut decoder = Decoder::new(Cursor::new(icon.picture));
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
    let mut picture = decoder.read_info().context("reading the icon")?;
    let mut data = vec![0; picture.output_buffer_size().context("the icon is too large")?];
    let info = picture.next_frame(&mut data).context("reading the icon")?;
    ensure!(info.color_type == ColorType::Rgba, "the icon has no colors");
    data.truncate(info.buffer_size());
    // They want the alpha first.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    Ok(Icon { width: info.width as i32, height: info.height as i32, data })
}
