use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use blake3::{Hash, derive_key, keyed_hash};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{EndpointId, SecretKey, Signature, TransportAddr};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::select;
use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout};

use crate::closing::Closing;
use crate::code::{SECRET, is_local};
use crate::device::clean_name;
use crate::engine::Inner;
use crate::message::{OLDEST_VERSION, VERSION};
use crate::store::{Removed, SavedDevice};
use crate::wire::{self, clock_ahead, unix_millis, unix_seconds};

// How long a code can be scanned.
pub const CODE_LIFE: Duration = Duration::from_secs(120);
const COMPARING: Duration = Duration::from_secs(120);
const STEP: Duration = Duration::from_secs(10);
const MAX_WRONG: u8 = 3;
const NUMBERS: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingProblem {
    // This device has no address on any network.
    NoNetwork,
    NotReached,
    // Wrong, too old or used before.
    CodeRefused,
    OtherVersion,
    // The person at the other device said that the numbers differ, or stopped.
    Rejected,
    TimedOut,
    NotSaved,
    TooManyDevices,
    // The code of this very device.
    OwnCode,
    // This device's own doing, so there's nothing to say about it.
    Stopped,
    // The other device called at the same moment, and its call goes on instead.
    Crossed,
}

pub enum Answer {
    Yes,
    No,
    Crossed,
}

#[derive(Clone, Copy)]
pub enum Question {
    // Whether it's this device. It knew the code, so nothing has to be compared.
    IsIt,
    // Whether the other screen shows the same number.
    IsSame(u32),
    // Only the other device asks.
    None,
}

// What a device is to the ones it's paired with, and only they hear of it.
pub struct Identity {
    pub key: SecretKey,
    pub name: String,
    pub port: u16,
}

// A code on the screen of this device. It opens once.
pub struct OpenCode {
    secret: [u8; SECRET],
    pub expires: Instant,
    wrong_left: Mutex<u8>,
}

#[derive(PartialEq, Eq)]
enum Use {
    Right,
    Wrong,
    // Wrong too often.
    Last,
}

impl OpenCode {
    pub fn new(secret: [u8; SECRET]) -> Self {
        Self { secret, expires: Instant::now() + CODE_LIFE, wrong_left: Mutex::new(MAX_WRONG) }
    }

    pub fn close(&self) {
        *self.wrong_left.lock() = 0;
    }

    pub fn is_open(&self) -> bool {
        *self.wrong_left.lock() > 0
    }

    fn try_with(&self, proof: Hash, session: &[u8; 32]) -> Use {
        let mut left = self.wrong_left.lock();
        if *left == 0 || self.expires <= Instant::now() {
            return Use::Wrong;
        }
        if proof == prove(&self.secret, session) {
            *left = 0;
            return Use::Right;
        }
        *left -= 1;
        if *left == 0 { Use::Last } else { Use::Wrong }
    }
}

#[derive(Serialize, Deserialize)]
struct Scanned {
    version: u16,
    oldest: u16,
    name: String,
    // Only from a device that has the code.
    proof: Option<[u8; 32]>,
    // Of a random number that is only told after the other side has told its own. Without it, someone in the middle
    // could try numbers until both screens show the same.
    commitment: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Shown {
    name: String,
    random: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Reveal {
    random: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Same {}

// Said once both people have agreed. Until then, both devices only used an identity for this pairing.
#[derive(Serialize, Deserialize)]
struct Introduction {
    id: EndpointId,
    name: String,
    port: u16,
    signature: Vec<u8>,
    #[serde(default)]
    time: u64,
}

#[derive(Serialize, Deserialize)]
struct Saved {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Shower = 1,
    Scanner = 2,
}

pub struct Talk {
    // Only for this pairing.
    pub own: EndpointId,
    pub connection: Connection,
    // The device's own, or the random one if the other device has none of its codes.
    pub name: String,
    pub random_name: String,
    // Tells this conversation from others.
    pub number: u64,
    pub inner: Sender<Inner>,
}

impl Talk {
    // On the device that was called. `code` is what it shows.
    pub async fn show(self, code: Option<Arc<OpenCode>>) {
        let result = match self.step(self.connection.accept_bi()).await {
            Ok(Ok((send, recv))) => self.show_on(send, recv, code).await,
            Ok(Err(_)) => Ok(false),
            Err(_) => {
                Closing::Broken.close(&self.connection);
                Ok(false)
            }
        };
        match result {
            // Whoever this was, the code is still good for the right one.
            Ok(false) => {}
            Ok(true) => self.end(Ok(())).await,
            Err(problem) => self.end(Err(problem)).await,
        }
    }

    async fn show_on(
        &self,
        mut send: SendStream,
        mut recv: RecvStream,
        code: Option<Arc<OpenCode>>,
    ) -> Result<bool, PairingProblem> {
        let Ok(scanned) = self.read::<Scanned>(&mut recv).await else {
            Closing::Broken.close(&self.connection);
            return Ok(false);
        };
        if scanned.version < OLDEST_VERSION || VERSION < scanned.oldest {
            Closing::OtherVersion.close(&self.connection);
            return Err(PairingProblem::OtherVersion);
        }
        let session = self.session(self.own, self.connection.remote_id())?;
        if let Some(proof) = scanned.proof {
            let used = code.map_or(Use::Wrong, |code| code.try_with(Hash::from_bytes(proof), &session));
            if used != Use::Right {
                Closing::WrongCode.close(&self.connection);
                return if used == Use::Last { Err(PairingProblem::CodeRefused) } else { Ok(false) };
            }
        }

        let random: [u8; 32] = rand::random();
        let name = if scanned.proof.is_some() { &self.name } else { &self.random_name };
        self.write(&mut send, &Shown { name: name.clone(), random }).await?;
        let revealed = self.read::<Reveal>(&mut recv).await?.random;
        if Hash::from_bytes(scanned.commitment) != commit(&revealed) {
            Closing::Broken.close(&self.connection);
            return Err(PairingProblem::NotReached);
        }
        let question = match scanned.proof {
            Some(_) => Question::IsIt,
            None => Question::IsSame(number(&session, &random, &revealed)),
        };
        self.compare(&mut send, &mut recv, clean_name(&scanned.name), question).await?;

        let finding = finding(&session, &random, &revealed);
        let device = self.introduce(&mut send, &mut recv, &session, Side::Shower, finding).await?;
        // This side saves first and the scanning side connects first, so neither calls a device that doesn't know
        // it yet. If the last message gets lost, the scanning side turns the first call away, and this side forgets
        // it again.
        self.save(device).await?;
        self.write(&mut send, &Saved {}).await?;
        let _ = timeout(STEP, self.connection.closed()).await;
        if self.lost() == PairingProblem::NotSaved { Err(PairingProblem::NotSaved) } else { Ok(true) }
    }

    // On the device that calls. Without a secret, the other one was picked from those nearby.
    pub async fn scan(self, secret: Option<[u8; SECRET]>) {
        let result = self.scan_on(secret).await;
        if result.is_ok() {
            Closing::Paired.close(&self.connection);
        }
        self.end(result).await;
    }

    async fn scan_on(&self, secret: Option<[u8; SECRET]>) -> Result<(), PairingProblem> {
        let session = self.session(self.connection.remote_id(), self.own)?;
        let random: [u8; 32] = rand::random();
        let opened = self.step(self.connection.open_bi()).await?;
        let (mut send, mut recv) = opened.map_err(|_| self.lost())?;
        let scanned = Scanned {
            version: VERSION,
            oldest: OLDEST_VERSION,
            name: if secret.is_some() { &self.name } else { &self.random_name }.clone(),
            proof: secret.map(|secret| *prove(&secret, &session).as_bytes()),
            commitment: *commit(&random).as_bytes(),
        };
        self.write(&mut send, &scanned).await?;
        let shown = self.read::<Shown>(&mut recv).await?;
        self.write(&mut send, &Reveal { random }).await?;
        let question = match secret {
            Some(_) => Question::None,
            None => Question::IsSame(number(&session, &shown.random, &random)),
        };
        self.compare(&mut send, &mut recv, clean_name(&shown.name), question).await?;
        let finding = finding(&session, &shown.random, &random);
        let device = self.introduce(&mut send, &mut recv, &session, Side::Scanner, finding).await?;
        if let Err(problem) = self.read::<Saved>(&mut recv).await {
            // The other side may have saved this device all the same. When it calls, it has to hear that it's in vain.
            let stray = Inner::Stray(Removed::now(device.id, device.finding));
            let _ = self.inner.send(stray).await;
            return Err(problem);
        }
        self.save(device).await
    }

    async fn compare(
        &self,
        send: &mut SendStream,
        recv: &mut RecvStream,
        name: String,
        question: Question,
    ) -> Result<(), PairingProblem> {
        let (answer, answered) = oneshot::channel();
        let with = self.connection.remote_id();
        let compare = Inner::Compare { talk: self.number, with, name, question, answer };
        self.inner.send(compare).await.map_err(|_| PairingProblem::Stopped)?;

        let mut own = pin!(timeout(COMPARING, answered));
        let mut theirs = pin!(wire::read_as::<Same>(recv));
        let (mut is_own_yes, mut is_their_yes) = (false, false);
        while !(is_own_yes && is_their_yes) {
            select! {
                answer = &mut own, if !is_own_yes => {
                    let (closing, problem) = match answer {
                        Ok(Ok(Answer::Yes)) => {
                            self.write(send, &Same {}).await?;
                            is_own_yes = true;
                            continue;
                        }
                        Ok(Ok(Answer::Crossed)) => (Closing::Crossed, PairingProblem::Crossed),
                        Ok(_) => (Closing::Rejected, PairingProblem::Stopped),
                        Err(_) => (Closing::Rejected, PairingProblem::TimedOut),
                    };
                    closing.close(&self.connection);
                    return Err(problem);
                },
                answer = &mut theirs, if !is_their_yes => {
                    answer.map_err(|_| self.lost())?;
                    is_their_yes = true;
                }
                _ = self.connection.closed() => return Err(self.lost()),
            }
        }
        Ok(())
    }

    // Each side signs what only this conversation has, so nobody can pass on the introduction of someone else.
    async fn introduce(
        &self,
        send: &mut SendStream,
        recv: &mut RecvStream,
        session: &[u8; 32],
        side: Side,
        finding: [u8; 32],
    ) -> Result<SavedDevice, PairingProblem> {
        let (identity, identified) = oneshot::channel();
        let identify = Inner::Identify { talk: self.number, identity };
        self.inner.send(identify).await.map_err(|_| PairingProblem::Stopped)?;
        // It only fails if this device couldn't keep its key.
        let Ok(own) = identified.await else {
            Closing::Failed.close(&self.connection);
            return Err(PairingProblem::NotSaved);
        };
        let signature = own.key.sign(&signed(session, side)).to_bytes().to_vec();
        let introduction =
            Introduction { id: own.key.public(), name: own.name, port: own.port, signature, time: unix_millis() };
        self.write(send, &introduction).await?;

        let theirs = self.read::<Introduction>(recv).await?;
        let other = if side == Side::Shower { Side::Scanner } else { Side::Shower };
        let signature = <&[u8; 64]>::try_from(theirs.signature.as_slice()).ok().map(Signature::from_bytes);
        let is_real = signature.is_some_and(|it| theirs.id.verify(&signed(session, other), &it).is_ok());
        if !is_real || theirs.id == introduction.id {
            Closing::Broken.close(&self.connection);
            return Err(PairingProblem::NotReached);
        }
        let paths = self.connection.paths();
        let address = paths.iter().find(|path| path.is_selected()).and_then(|path| match path.remote_addr() {
            TransportAddr::Ip(address) if is_local(address.ip()) => Some(SocketAddr::new(address.ip(), theirs.port)),
            _ => None,
        });
        let addresses = address.into_iter().collect();
        Ok(SavedDevice {
            id: theirs.id,
            name: clean_name(&theirs.name),
            addresses,
            abilities: None,
            finding,
            seen: unix_seconds(),
            clock: clock_ahead(theirs.time),
        })
    }

    async fn save(&self, device: SavedDevice) -> Result<(), PairingProblem> {
        let (saved, is_saved) = oneshot::channel();
        let save = Inner::Save { talk: self.number, device, saved };
        self.inner.send(save).await.map_err(|_| PairingProblem::Stopped)?;
        if is_saved.await.unwrap_or(false) {
            return Ok(());
        }
        Closing::Failed.close(&self.connection);
        Err(PairingProblem::NotSaved)
    }

    async fn end(&self, result: Result<(), PairingProblem>) {
        let _ = self.inner.send(Inner::PairingEnded { talk: self.number, result }).await;
    }

    // Different for every connection, and the same on both ends of one. TLS leaves the key of the calling device out
    // of what it exports, so both are added.
    fn session(&self, shown: EndpointId, scanned: EndpointId) -> Result<[u8; 32], PairingProblem> {
        let mut exported = [0; 32];
        let export = self.connection.export_keying_material(&mut exported, b"ferristube pairing", b"");
        export.map_err(|_| PairingProblem::NotReached)?;
        let parts = [exported, *shown.as_bytes(), *scanned.as_bytes()].concat();
        Ok(derive_key("ferristube link 1 session", &parts))
    }

    async fn step<T>(&self, step: impl Future<Output = T>) -> Result<T, PairingProblem> {
        timeout(STEP, step).await.map_err(|_| PairingProblem::NotReached)
    }

    async fn read<T: DeserializeOwned>(&self, recv: &mut RecvStream) -> Result<T, PairingProblem> {
        self.step(wire::read_as(recv)).await?.map_err(|_| self.lost())
    }

    async fn write(&self, send: &mut SendStream, message: &impl Serialize) -> Result<(), PairingProblem> {
        self.step(wire::write(send, message)).await?.map_err(|_| self.lost())
    }

    fn lost(&self) -> PairingProblem {
        match self.connection.close_reason().as_ref().and_then(Closing::of) {
            Some(Closing::WrongCode) => PairingProblem::CodeRefused,
            Some(Closing::OtherVersion) => PairingProblem::OtherVersion,
            Some(Closing::Rejected) => PairingProblem::Rejected,
            Some(Closing::Failed) => PairingProblem::NotSaved,
            Some(Closing::Crossed) => PairingProblem::Crossed,
            _ => PairingProblem::NotReached,
        }
    }
}

fn prove(secret: &[u8; SECRET], session: &[u8; 32]) -> Hash {
    keyed_hash(&derive_key("ferristube link 1 proof of the code", secret), session)
}

fn commit(random: &[u8; 32]) -> Hash {
    Hash::from_bytes(derive_key("ferristube link 1 commitment", random))
}

fn finding(session: &[u8; 32], shown: &[u8; 32], scanned: &[u8; 32]) -> [u8; 32] {
    derive_key("ferristube link 1 finding", &[*session, *shown, *scanned].concat())
}

fn signed(session: &[u8; 32], side: Side) -> [u8; 32] {
    derive_key("ferristube link 1 introduction", &[session.as_slice(), &[side as u8]].concat())
}

fn number(session: &[u8; 32], shown: &[u8; 32], scanned: &[u8; 32]) -> u32 {
    let hash = derive_key("ferristube link 1 number to compare", &[*session, *shown, *scanned].concat());
    let (start, _) = hash.split_first_chunk().expect("a hash has 32 bytes");
    u32::try_from(u64::from_be_bytes(*start) % NUMBERS).expect("it has six digits")
}
