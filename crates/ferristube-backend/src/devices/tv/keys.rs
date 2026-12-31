use ferristube_cast::Command;
use ferristube_link::Command as LinkCommand;

const AUDIBLE: u8 = 20;

// What the buttons for another device mean on a TV.
#[derive(Default)]
pub struct Keys {
    // Before it was muted from here. TVs only take a volume.
    loudness: u8,
}

impl Keys {
    // Nothing for what a TV can't do, and for new videos, which have to be public. `volume` is the TV's own.
    pub fn translate(&mut self, command: &LinkCommand, volume: u8) -> Option<Command> {
        Some(match command {
            LinkCommand::Play => Command::Play,
            LinkCommand::Pause => Command::Pause,
            LinkCommand::Seek { position, .. } => Command::Seek(*position),
            LinkCommand::Next { .. } => Command::Next,
            LinkCommand::Previous { .. } => Command::Previous,
            LinkCommand::Volume { percent } => Command::Volume(*percent),
            LinkCommand::Mute { is_muted: true } => {
                self.loudness = volume;
                Command::Volume(0)
            }
            LinkCommand::Mute { is_muted: false } => {
                // Only its own remote control can take back its own mute, but setting a volume often does.
                Command::Volume([volume, self.loudness].into_iter().find(|&volume| volume > 0).unwrap_or(AUDIBLE))
            }
            LinkCommand::RemoveFromQueue { video } => Command::RemoveFromQueue(*video),
            LinkCommand::ClearQueue => Command::ClearQueue,
            _ => return None,
        })
    }
}
