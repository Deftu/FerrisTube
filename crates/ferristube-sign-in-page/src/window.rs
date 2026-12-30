use std::ffi::OsString;
use std::path::PathBuf;
use std::{io, process, thread};

use anyhow::Result;

use crate::{Offer, SignIn, SignInPage, say};

pub const WINDOW_FLAG: &str = "--sign-in-window";

// What the window's process gets as its arguments.
pub struct WindowRequest {
    pub profile: PathBuf,
    pub offer: Option<Offer>,
}

impl WindowRequest {
    // Starts with the name of the program. Nothing if the process was started for something else.
    pub fn read(arguments: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let mut arguments = arguments.into_iter().skip(1);
        if arguments.next()? != WINDOW_FLAG {
            return None;
        }
        let profile = arguments.next()?.into();
        let mut text = || arguments.next()?.into_string().ok();
        let offer = text().and_then(|words| Some(Offer { text: words, button: text()? }));
        Some(Self { profile, offer })
    }

    pub fn arguments(self) -> impl Iterator<Item = OsString> {
        let offer = self.offer.into_iter().flat_map(|offer| [offer.text, offer.button]);
        [WINDOW_FLAG.into(), self.profile.into()].into_iter().chain(offer.map(OsString::from))
    }
}

// The window closes with the app, even after a crash: the system closes the pipe between them then.
pub fn run_window(request: WindowRequest, open: impl FnOnce(SignInPage) -> Result<SignIn>) {
    thread::spawn(|| {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        process::exit(0);
    });
    say(open(SignInPage::google(request.profile, request.offer)));
}
