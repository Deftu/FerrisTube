use ferristube_link::{Device, DeviceId, Playback, Status, VideoId};

// The other device that the person follows from here, and what this one has told the others.
#[derive(Default)]
pub struct Choice {
    // Where the person moved their video, or what they control.
    chosen: Option<DeviceId>,
    // What they didn't want to see.
    dismissed: Option<(DeviceId, VideoId)>,
    told: Option<Playback>,
}

impl Choice {
    pub fn choose(&mut self, device: Option<DeviceId>) {
        self.chosen = device;
        self.dismissed = None;
    }

    // While it has a video open.
    pub fn chosen<'a>(&self, all: &'a [Device]) -> Option<&'a Device> {
        let chosen = self.chosen?;
        all.iter().find(|device| device.id == chosen).filter(|device| device.playback.is_some())
    }

    // The one to show. One that plays by itself only gets there while nothing is open here.
    pub fn shown<'a>(&self, all: &'a [Device], has_own_video: bool) -> Option<&'a Device> {
        let is_playing = |device: &&Device| {
            device.playback.as_ref().is_some_and(|playback| {
                playback.phase.is_active() && self.dismissed != Some((device.id, playback.video.id))
            })
        };
        self.chosen(all).or_else(|| all.iter().find(is_playing).filter(|_| !has_own_video))
    }

    // Until it plays another video.
    pub fn dismiss(&mut self, all: &[Device], id: DeviceId) {
        self.chosen = None;
        let playback = all.iter().find(|device| device.id == id).and_then(|device| device.playback.as_ref());
        self.dismissed = playback.map(|playback| (id, playback.video.id));
    }

    // Returns nothing if the others know it already. Otherwise it says whether the person is done with the other device,
    // as whoever starts a video here is.
    pub fn tell(&mut self, playback: Option<&Playback>) -> Option<bool> {
        if Playback::is_expected(self.told.as_ref(), playback) {
            return None;
        }
        let playing = |playback: Option<&Playback>| {
            playback.filter(|playback| playback.phase.is_active()).map(|playback| playback.video.id)
        };
        let now = playing(playback);
        let has_started = now.is_some() && now != playing(self.told.as_ref());
        self.told = playback.cloned();
        Some(has_started && self.chosen.is_some())
    }
}

pub fn can_play(device: &Device) -> bool {
    device.abilities.unwrap_or_default().plays
}

// A phone's volume belongs to its buttons.
pub fn has_volume(device: &Device) -> bool {
    device.abilities.unwrap_or_default().has_volume
}

pub fn is_connected(device: &Device) -> bool {
    device.status == Status::Connected
}
