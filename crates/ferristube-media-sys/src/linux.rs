mod player;
mod program;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use anyhow::{Context, Result};
use futures::channel::mpsc::UnboundedSender;
use raw_window_handle::HasWindowHandle;
use zbus::block_on;
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;

use self::player::{Changes, Player};
use self::program::Program;
use crate::Press;
use crate::pictures::Pictures;
use crate::worker::Order;

// Flatpak lets a program take this one, because it ends with the program's own ID.
const NAME: &str = "org.mpris.MediaPlayer2.dev.deftu.FerrisTube";
const PATH: &str = "/org/mpris/MediaPlayer2";

pub struct Session {
    pictures: Pictures,
}

impl Session {
    pub fn new(_: Option<&dyn HasWindowHandle>, folder: PathBuf) -> Result<Self> {
        Ok(Self { pictures: Pictures::new(folder) })
    }

    // The desktop forgets the player when the connection ends.
    pub fn run(mut self, orders: &Receiver<Order>, presses: &UnboundedSender<Press>) -> Result<()> {
        let mut connection = None;
        for order in orders {
            let Some(open) = &connection else {
                // Nobody would know what to show without a title.
                if let Order::Show(media) = order {
                    connection = Some(connect(Player::new(media, presses.clone()))?);
                }
                continue;
            };
            let told = match order {
                Order::Show(media) => change(open, |player| player.show(media)),
                Order::ShowPicture(picture) => {
                    let address = self.pictures.keep(picture.as_ref()).and_then(address);
                    change(open, |player| player.show_picture(address))
                }
                Order::Clear => {
                    connection = None;
                    self.pictures.clear();
                    Ok(())
                }
            };
            if let Err(error) = told {
                log::warn!("the media controls stayed as they were: {error}");
            }
        }
        Ok(())
    }
}

fn connect(player: Player) -> Result<Connection> {
    let builder = Builder::session()?.serve_at(PATH, Program)?.serve_at(PATH, player)?.name(NAME)?;
    builder.build().context("reaching the desktop")
}

fn change(connection: &Connection, change: impl FnOnce(&mut Player) -> Changes) -> zbus::Result<()> {
    let shown = connection.object_server().interface::<_, Player>(PATH)?;
    let mut player = shown.get_mut();
    let changes = change(&mut player);
    block_on(player.tell(changes, shown.signal_emitter()))
}

fn address(path: &Path) -> Option<String> {
    let mut address = String::from("file://");
    for &byte in path.to_str()?.as_bytes() {
        match byte {
            b'/' | b'-' | b'.' | b'_' | b'~' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => address.push(byte.into()),
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    Some(address)
}
