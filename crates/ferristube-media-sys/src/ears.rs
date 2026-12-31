use anyhow::Result;
#[cfg(target_os = "android")]
use ferristube_android_sys::Argument::Bool;
#[cfg(target_os = "android")]
use ferristube_android_sys::{Topic, call_static, listen};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

// What somebody listens with, on a phone: headphones that come and go, and the volume of videos. Nothing is watched until
// it's asked for, and nothing any more once this is dropped.
pub struct Ears(());

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watched {
    pub headphones: bool,
    pub volume: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    // Whether there are any now, and whether one of them has just come. Also hearing aids, cars and Bluetooth speakers, as
    // these can't always be told apart. It comes once at the start.
    Headphones { are_there: bool, has_come: bool },
    // They went away while something played, which has to be quiet at once. While anything is watched, this and the next
    // one come in place of `Press::Pause` and `Press::Play`.
    HeadphonesLost,
    // Another app wants to be heard, or has let go again after a moment, as with a call.
    Interrupted(bool),
    // The volume has gone to zero, or up from there.
    Silent(bool),
}

#[cfg(target_os = "android")]
impl Ears {
    pub const IS_SUPPORTED: bool = true;

    pub fn open() -> (Self, UnboundedReceiver<Heard>) {
        let (tell, heard) = unbounded();
        listen(Topic::Listening, move |event| {
            let heard = match event.text.as_str() {
                "headphones" => Heard::Headphones { are_there: event.number & 1 != 0, has_come: event.number & 2 != 0 },
                "lost" => Heard::HeadphonesLost,
                "interrupted" => Heard::Interrupted(event.number != 0),
                "silent" => Heard::Silent(event.number != 0),
                _ => return,
            };
            let _ = tell.unbounded_send(heard);
        });
        (Self(()), heard)
    }

    pub fn watch(&self, what: Watched) -> Result<()> {
        call_static("Ears", "watch", &[Bool(what.headphones), Bool(what.volume)])
    }
}

#[cfg(target_os = "android")]
impl Drop for Ears {
    fn drop(&mut self) {
        if let Err(error) = self.watch(Watched::default()) {
            log::warn!("Android still tells about headphones: {error:#}");
        }
    }
}

#[cfg(not(target_os = "android"))]
impl Ears {
    pub const IS_SUPPORTED: bool = false;

    pub fn open() -> (Self, UnboundedReceiver<Heard>) {
        (Self(()), unbounded().1)
    }

    pub fn watch(&self, _what: Watched) -> Result<()> {
        Ok(())
    }
}
