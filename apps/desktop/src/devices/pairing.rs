use std::mem::take;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_link::{DeviceId, Event, Nearby, PairingCode, PairingProblem};
use gpui::{Context, SharedString};

use super::{DeviceEvent, Devices};

// What the pairing window shows.
#[derive(Default)]
pub enum Stage {
    #[default]
    Closed,
    Open(Offer),
    // Something was typed or picked, and the other device hasn't answered yet.
    Calling,
    // Whether this device may use the code.
    Confirm {
        name: SharedString,
    },
    // The same number is on the other screen, if it's the right one.
    Compare {
        name: SharedString,
        number: SharedString,
    },
    // It's the other person's turn.
    Await {
        name: Option<SharedString>,
    },
    Paired {
        name: SharedString,
    },
    Failed(SharedString),
}

// The ways to be paired with this device.
#[derive(Default)]
pub struct Offer {
    // Until it's too old.
    pub code: Option<Code>,
    // What the others see it as.
    pub own_name: SharedString,
    pub nearby: Arc<[Nearby]>,
    pub is_searching: bool,
}

pub struct Code {
    pub code: PairingCode,
    pub until: Instant,
}

impl Devices {
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn ask_to_pair(&self, cx: &mut Context<Self>) {
        cx.emit(DeviceEvent::Pair);
    }

    // Also makes a new code for a window that is open.
    pub fn open_pairing(&mut self, cx: &mut Context<Self>) {
        let Some(link) = &self.link else { return };
        link.open_pairing();
        if !matches!(self.stage, Stage::Open(_)) {
            self.stage = Stage::Open(Offer { is_searching: true, ..Offer::default() });
        }
        cx.notify();
    }

    pub fn close_pairing(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.stop_pairing();
        }
        self.stage = Stage::Closed;
        cx.notify();
    }

    // Returns false for something that can't be a code.
    pub fn enter_code(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let (Some(link), Some(code)) = (&self.link, PairingCode::parse(text)) else { return false };
        link.enter_code(code);
        self.stage = Stage::Calling;
        cx.notify();
        true
    }

    pub fn pair_with(&mut self, nearby: DeviceId, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.pair_with(nearby);
            self.stage = Stage::Calling;
            cx.notify();
        }
    }

    pub fn agree(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.answer_pairing(true);
            let is_compared = matches!(self.stage, Stage::Compare { .. });
            self.stage = if is_compared { Stage::Await { name: None } } else { Stage::Calling };
            cx.notify();
        }
    }

    pub(super) fn on_pairing_event(&mut self, event: Event) {
        // The person has closed the window meanwhile.
        if matches!(self.stage, Stage::Closed) {
            return;
        }
        match event {
            Event::Code { code, lasts } => {
                let code = Some(Code { code, until: Instant::now() + lasts });
                self.stage = match take(&mut self.stage) {
                    Stage::Open(offer) => Stage::Open(Offer { code, ..offer }),
                    _ => Stage::Open(Offer { code, ..Offer::default() }),
                };
            }
            Event::CodeExpired => {
                if let Stage::Open(offer) = &mut self.stage {
                    offer.code = None;
                }
            }
            Event::Nearby { name, devices, is_searching } => {
                if let Stage::Open(offer) = &mut self.stage {
                    offer.own_name = name.to_string().into();
                    offer.nearby = devices;
                    offer.is_searching = is_searching;
                }
            }
            Event::ConfirmPairing { name } => self.stage = Stage::Confirm { name: name.to_string().into() },
            Event::ComparePairing { name, number } => {
                let digits = format!("{number:06}");
                let (first, second) = digits.split_at(3);
                let number = format!("{first} {second}").into();
                self.stage = Stage::Compare { name: name.to_string().into(), number };
            }
            Event::AwaitPairing { name } => self.stage = Stage::Await { name: Some(name.to_string().into()) },
            Event::Paired { name, .. } => self.stage = Stage::Paired { name: name.to_string().into() },
            Event::PairingFailed(problem) => self.stage = Stage::Failed(explain(problem).into()),
            _ => {}
        }
    }
}

impl Code {
    pub fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }
}

fn explain(problem: PairingProblem) -> &'static str {
    match problem {
        PairingProblem::NoNetwork => "This computer isn't on a network. Connect it and try again.",
        PairingProblem::NotReached => {
            "Couldn't reach the other device. It has to be on the same network, with this window open there too."
        }
        PairingProblem::CodeRefused => "This code is too old or was already used. Make a new one.",
        PairingProblem::OtherVersion => "Update FerrisTube on both devices first.",
        PairingProblem::Rejected => "The other device said no.",
        PairingProblem::TimedOut => "Nobody answered in time.",
        PairingProblem::NotSaved => "The pairing couldn't be saved, so the devices aren't paired.",
        PairingProblem::TooManyDevices => "You have 16 paired devices already. Remove one first.",
        PairingProblem::OwnCode => "That's the code of this computer. Type the one that the other device shows.",
        PairingProblem::Stopped | PairingProblem::Crossed => "The pairing was stopped.",
    }
}
