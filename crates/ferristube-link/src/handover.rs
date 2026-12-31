use std::time::Duration;

use iroh::EndpointId;
use tokio::time::Instant;

use crate::device::DeviceId;
use crate::link::Event;
use crate::message::Message;
use crate::playback::{Playback, Queue};

// The taking side waits longest, so that it hears of it when the other side gave up.
const STOPPING: Duration = Duration::from_secs(5);
const ANSWERING: Duration = Duration::from_secs(8);
// Has to end before the device that offered it gives up.
const PREPARING: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoverProblem {
    NotConnected,
    // It has nothing open, or is busy with another device.
    Refused,
    TimedOut,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    // The app gets the video ready here, while it still plays over there.
    Preparing,
    // This device plays and offered it.
    Offered,
    // This device asked the other one to stop.
    Asked,
    // The app was told to stop.
    Stopping,
    // The other device was told where to go on. From here on it may be playing.
    Given,
}

struct Handover {
    id: u64,
    peer: EndpointId,
    stage: Stage,
    deadline: Instant,
}

impl Handover {
    fn is_taking(&self) -> bool {
        matches!(self.stage, Stage::Preparing | Stage::Asked)
    }
}

// What has to happen next.
pub enum Step {
    Send(EndpointId, Message),
    Tell(Event),
}

// Moves playing from one device to another, one at a time. If anything breaks on the way, both may end up not
// playing, but never both playing: the old one has stopped before the new one is told where to go on.
pub struct Handovers {
    own: EndpointId,
    current: Option<Handover>,
}

impl Handovers {
    pub fn new(own: EndpointId) -> Self {
        Self { own, current: None }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.current.as_ref().map(|it| it.deadline)
    }

    // `playback` is what the other device has open, as far as this one knows.
    pub fn take(&mut self, peer: EndpointId, playback: Option<Playback>) -> Vec<Step> {
        if self.current.is_some() {
            return vec![failed(peer, HandoverProblem::Refused, true)];
        }
        self.prepare(peer, rand::random(), playback)
    }

    fn prepare(&mut self, peer: EndpointId, id: u64, playback: Option<Playback>) -> Vec<Step> {
        let Some(playback) = playback else { return self.start(peer, id, Stage::Asked) };
        self.current = Some(Handover { id, peer, stage: Stage::Preparing, deadline: Instant::now() + PREPARING });
        vec![Step::Tell(Event::Prepare { handover: HandoverId(id), from: DeviceId(peer), playback })]
    }

    // The app has the video ready.
    pub fn on_ready(&mut self, id: HandoverId) -> Vec<Step> {
        match self.current.take_if(|it| it.id == id.0 && it.stage == Stage::Preparing) {
            Some(it) => self.start(it.peer, it.id, Stage::Asked),
            None => Vec::new(),
        }
    }

    // The person doesn't want it any more. If the other device stops all the same, it hears so again and goes on.
    pub fn give_up(&mut self, id: HandoverId) -> Vec<Step> {
        let given_up = self.current.take_if(|it| it.id == id.0 && it.is_taking());
        given_up.map(|it| Step::Send(it.peer, Message::Decline { handover: it.id })).into_iter().collect()
    }

    pub fn offer(&mut self, peer: EndpointId) -> Vec<Step> {
        self.start(peer, rand::random(), Stage::Offered)
    }

    fn start(&mut self, peer: EndpointId, id: u64, stage: Stage) -> Vec<Step> {
        if self.current.is_some() {
            return vec![failed(peer, HandoverProblem::Refused, true)];
        }
        self.current = Some(Handover { id, peer, stage, deadline: Instant::now() + ANSWERING });
        let message =
            if stage == Stage::Asked { Message::Ask { handover: id } } else { Message::Offer { handover: id } };
        vec![Step::Send(peer, message)]
    }

    pub fn on_offer(&mut self, peer: EndpointId, id: u64, playback: Option<Playback>) -> Vec<Step> {
        match &self.current {
            None => {}
            // Already on the way in the same direction.
            Some(it) if it.peer == peer && it.is_taking() => return Vec::new(),
            // Both offered at once. The device with the lower ID gets its way.
            Some(it) if it.peer == peer && it.stage == Stage::Offered && peer < self.own => {}
            Some(it) if it.peer == peer && it.stage == Stage::Offered => return Vec::new(),
            Some(_) => return vec![Step::Send(peer, Message::Decline { handover: id })],
        }
        self.current = None;
        self.prepare(peer, id, playback)
    }

    pub fn on_ask(&mut self, peer: EndpointId, id: u64, has_video: bool) -> Vec<Step> {
        let decline = || Step::Send(peer, Message::Decline { handover: id });
        let mut steps = Vec::new();
        match &self.current {
            None => {}
            Some(it) if it.peer == peer && it.stage == Stage::Offered => {}
            // Both asked at once.
            Some(it) if it.peer == peer && it.is_taking() && peer < self.own => {
                steps.push(failed(peer, HandoverProblem::Refused, true));
            }
            Some(_) => return vec![decline()],
        }
        self.current = None;
        if !has_video {
            steps.push(decline());
            return steps;
        }
        self.current = Some(Handover { id, peer, stage: Stage::Stopping, deadline: Instant::now() + STOPPING });
        steps.push(Step::Tell(Event::Stop { handover: HandoverId(id), to: DeviceId(peer) }));
        steps
    }

    // The app has stopped, at what `playback` says.
    pub fn on_stopped(&mut self, id: HandoverId, playback: Option<Playback>, queue: &Queue) -> Vec<Step> {
        let Some(current) = self.current.as_mut().filter(|it| it.id == id.0 && it.stage == Stage::Stopping) else {
            return Vec::new();
        };
        let peer = current.peer;
        let Some(playback) = playback else {
            self.current = None;
            return vec![
                Step::Send(peer, Message::Decline { handover: id.0 }),
                failed(peer, HandoverProblem::Refused, true),
            ];
        };
        current.stage = Stage::Given;
        current.deadline = Instant::now() + ANSWERING;
        vec![Step::Send(peer, Message::Give { handover: id.0, playback, queue: queue.clone() })]
    }

    pub fn on_give(&mut self, peer: EndpointId, id: u64, playback: Playback, queue: Queue) -> Vec<Step> {
        if self.current.take_if(|it| it.peer == peer && it.id == id && it.stage == Stage::Asked).is_none() {
            // Too late: this device has already said that it didn't work. The other one may go on.
            return vec![Step::Send(peer, Message::Decline { handover: id })];
        }
        vec![
            Step::Send(peer, Message::Took { handover: id }),
            Step::Tell(Event::GoOn { from: DeviceId(peer), playback, queue }),
        ]
    }

    pub fn on_took(&mut self, peer: EndpointId, id: u64) -> Vec<Step> {
        match self.current.take_if(|it| it.peer == peer && it.id == id && it.stage == Stage::Given) {
            Some(_) => vec![Step::Tell(Event::HandedOver { to: DeviceId(peer) })],
            None => Vec::new(),
        }
    }

    pub fn on_decline(&mut self, peer: EndpointId, id: u64) -> Vec<Step> {
        match self.current.take_if(|it| it.peer == peer && it.id == id) {
            Some(_) => vec![failed(peer, HandoverProblem::Refused, true)],
            None => Vec::new(),
        }
    }

    pub fn on_lost(&mut self, peer: EndpointId) -> Vec<Step> {
        match self.current.take_if(|it| it.peer == peer) {
            Some(it) => vec![failed(peer, HandoverProblem::NotConnected, it.stage != Stage::Given)],
            None => Vec::new(),
        }
    }

    pub fn on_time(&mut self, now: Instant) -> Vec<Step> {
        let Some(it) = self.current.take_if(|it| it.deadline <= now) else { return Vec::new() };
        if it.stage == Stage::Preparing {
            // It loads on over here, and the person has waited long enough for a sign of that.
            return self.start(it.peer, it.id, Stage::Asked);
        }
        let failed = failed(it.peer, HandoverProblem::TimedOut, it.stage != Stage::Given);
        match it.stage {
            Stage::Given => vec![failed],
            _ => vec![Step::Send(it.peer, Message::Decline { handover: it.id }), failed],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandoverId(u64);

pub fn failed(peer: EndpointId, problem: HandoverProblem, may_resume: bool) -> Step {
    Step::Tell(Event::HandoverFailed { with: DeviceId(peer), problem, may_resume })
}
