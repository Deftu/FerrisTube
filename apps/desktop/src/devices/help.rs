use std::path::{Path, PathBuf};
use std::time::Instant;

use ferristube_account::{Remote, SignIn, Way, sign_in};
use ferristube_link::{Cookies, DeviceId, Event, SignInId, SignInProblem};
use ferristube_links_sys::{Program, Registry};
use gpui::{App, Context, SharedString, Task};

use super::{DeviceEvent, Devices, Target};
use crate::settings::Folders;

// Not the one for signing in here, so that the two never meet.
pub fn profile_for_others(own: &Path) -> PathBuf {
    own.with_file_name("sign-in-for-others")
}

// A sign-in for one of the person's other devices.
#[derive(Default)]
pub struct Help {
    pub for_whom: Option<DeviceId>,
    id: Option<SignInId>,
    pub stage: HelpStage,
    program: Option<Program>,
    remote: Remote,
    work: Option<Task<()>>,
}

#[derive(Default)]
pub enum HelpStage {
    #[default]
    Closed,
    // The same number is on the other screen, if it's the right one.
    Asked {
        number: SharedString,
        since: Instant,
    },
    // It's the other device's turn to say yes.
    Await {
        number: SharedString,
    },
    SigningIn,
    HandingOver,
    Done {
        is_accepted: bool,
    },
    Ended(SharedString),
}

impl Devices {
    pub fn help(&self) -> &Help {
        &self.help
    }

    pub fn helped_name(&self, cx: &App) -> SharedString {
        let device = self.help.for_whom.map(Target::Device);
        device.map_or_else(|| "The other device".into(), |device| self.name_of(device, cx))
    }

    pub fn agree_to_help(&mut self, cx: &mut Context<Self>) {
        if let (HelpStage::Asked { number, .. }, Some(id), Some(link)) = (&self.help.stage, self.help.id, &self.link) {
            link.answer_sign_in(id, true);
            self.help.stage = HelpStage::Await { number: number.clone() };
            cx.notify();
        }
    }

    // Whoever is signed in to the browser now is meant, even if FerrisTube hasn't noticed.
    pub fn finish_help(&self) {
        self.help.remote.finish();
    }

    // Also ends the browser, and what it knows is deleted.
    pub fn stop_help(&mut self, cx: &mut Context<Self>) {
        self.give_up_help(SignInProblem::Declined);
        self.help = Help::default();
        cx.notify();
    }

    fn give_up_help(&mut self, problem: SignInProblem) {
        self.help.remote.cancel();
        self.help.work = None;
        if let (Some(id), Some(link)) = (self.help.id.take(), &self.link) {
            link.stop_sign_in(id, problem);
        }
    }

    fn end_help(&mut self, text: impl Into<SharedString>) {
        self.help.remote.cancel();
        self.help.work = None;
        self.help.id = None;
        self.help.stage = HelpStage::Ended(text.into());
    }

    pub(super) fn on_help_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let is_ours = |id: &SignInId| self.help.id == Some(*id);
        match event {
            Event::SignInAsked { id, from, number } => self.on_question(id, from, number, cx),
            Event::SignInAgreed { id, .. } if is_ours(&id) => self.start_help(id, cx),
            Event::SignInDone { id, is_accepted, .. } if is_ours(&id) => {
                self.help.id = None;
                self.help.stage = HelpStage::Done { is_accepted };
            }
            Event::SignInEnded { id, problem, .. } if is_ours(&id) => {
                let name = self.helped_name(cx);
                self.end_help(match problem {
                    SignInProblem::TimedOut => "That took too long.".into(),
                    SignInProblem::NotConnected => format!("{name} isn't connected any more."),
                    _ => format!("Stopped on {name}."),
                });
            }
            // This app never asks for one itself.
            Event::CompareSignIn { id, .. } | Event::SignInArrived { id, .. } => {
                if let Some(link) = &self.link {
                    link.stop_sign_in(id, SignInProblem::Unable);
                }
            }
            _ => {}
        }
    }

    // Nobody is asked before it's known that there's a browser to do it with.
    fn on_question(&mut self, id: SignInId, from: DeviceId, number: u32, cx: &mut Context<Self>) {
        let digits = format!("{number:06}");
        let (first, second) = digits.split_at(3);
        let number: SharedString = format!("{first} {second}").into();
        let found = self.backend.run_blocking(|| Ok(Registry::SYSTEM.programs()));
        let work = cx.spawn(async move |this, cx| {
            let program = found.await.unwrap_or_default().usable.into_iter().next();
            let _ = this.update(cx, |this, cx| {
                this.help.work = None;
                if program.is_none() {
                    this.give_up_help(SignInProblem::NoBrowser);
                    let name = this.helped_name(cx);
                    this.help = Help::default();
                    let text = format!("Install Firefox, Chrome or Edge to sign in for {name}.");
                    cx.emit(DeviceEvent::Notice(text.into()));
                } else {
                    this.help.program = program;
                    this.help.stage = HelpStage::Asked { number, since: Instant::now() };
                    cx.emit(DeviceEvent::Help);
                }
                cx.notify();
            });
        });
        self.help = Help { for_whom: Some(from), id: Some(id), work: Some(work), ..Help::default() };
    }

    // Both have said yes. The session is made for the other device alone: it goes from the browser to the link, and
    // nothing here uses, shows or saves it.
    fn start_help(&mut self, id: SignInId, cx: &mut Context<Self>) {
        let Some(program) = self.help.program.clone() else { return };
        let profile = profile_for_others(&cx.global::<Folders>().sign_in);
        let answer = self.backend.run(sign_in(Way::Browser(program), profile, self.help.remote.clone()));
        self.help.stage = HelpStage::SigningIn;
        self.help.work = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                if this.help.id == Some(id) {
                    this.on_browser_answer(id, answer);
                    cx.notify();
                }
            });
        }));
        cx.emit(DeviceEvent::Help);
    }

    fn on_browser_answer(&mut self, id: SignInId, answer: anyhow::Result<SignIn>) {
        let problem = match answer {
            Ok(SignIn::Cookies(cookies)) => match (Cookies::new(cookies), &self.link) {
                (Some(cookies), Some(link)) => {
                    link.give_sign_in(id, cookies);
                    self.help.stage = HelpStage::HandingOver;
                    return;
                }
                _ => "That didn't work. Try again.",
            },
            Ok(SignIn::ClosedEarly) => "The browser was closed too early.",
            Ok(_) => "That didn't work. Try again.",
            Err(error) => {
                log::error!("signing in for another device: {error:#}");
                "That didn't work. Try again."
            }
        };
        self.give_up_help(SignInProblem::Failed);
        self.help.stage = HelpStage::Ended(problem.into());
    }
}

impl Help {
    pub fn browser(&self) -> &str {
        self.program.as_ref().map_or("browser", |program| program.name.as_str())
    }
}
