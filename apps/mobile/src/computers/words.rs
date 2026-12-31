use ferristube_backend::devices::last_seen;
use ferristube_link::{Device, PairingProblem, SignInProblem, Status};
use gpui::SharedString;

// Six digits are easier to compare in two halves.
pub fn spaced(number: u32) -> SharedString {
    let digits = format!("{number:06}");
    let (first, second) = digits.split_at(3);
    format!("{first} {second}").into()
}

pub fn state(device: &Device) -> SharedString {
    if let Some(ago) = last_seen(device) {
        return format!("Last seen {ago}").into();
    }
    match device.status {
        Status::Connected => "Connected",
        Status::Away | Status::Ignored => "Not connected",
        Status::OtherVersion => "Needs an update",
    }
    .into()
}

pub fn explain_pairing(problem: PairingProblem) -> &'static str {
    match problem {
        PairingProblem::NoNetwork => "Connect this phone to your Wi-Fi first.",
        PairingProblem::NotReached => "The computer wasn't found. Use the same Wi-Fi on both.",
        PairingProblem::CodeRefused => "This code is too old. Make a new one.",
        PairingProblem::OtherVersion => "Update FerrisTube on both first.",
        PairingProblem::Rejected => "Somebody said no on the computer.",
        PairingProblem::TimedOut => "That took too long. Try again.",
        PairingProblem::TooManyDevices => "Remove another computer first.",
        PairingProblem::OwnCode => "Type the code that the computer shows.",
        PairingProblem::NotSaved | PairingProblem::Stopped | PairingProblem::Crossed => "That didn't work. Try again.",
    }
}

pub fn explain_sign_in(problem: SignInProblem, name: &SharedString) -> SharedString {
    match problem {
        SignInProblem::NotConnected => format!("Open FerrisTube on {name} first."),
        SignInProblem::OtherVersion => format!("Update FerrisTube on {name} first."),
        SignInProblem::Unable => format!("{name} can't do that."),
        SignInProblem::Busy => format!("{name} is busy. Try again later."),
        SignInProblem::TooSoon { seconds: 0..60 } => "Try again in a minute.".into(),
        SignInProblem::TooSoon { seconds } => format!("Try again in {} minutes.", seconds.div_ceil(60).max(2)),
        SignInProblem::Declined => format!("Stopped on {name}."),
        SignInProblem::TimedOut => "That took too long. Try again.".into(),
        SignInProblem::NoBrowser => format!("Install Firefox, Chrome or Edge on {name} first."),
        SignInProblem::Failed | SignInProblem::Unknown => "That didn't work. Try again.".into(),
    }
    .into()
}
