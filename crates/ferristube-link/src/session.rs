use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{EndpointId, TransportAddr};
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::sync::mpsc::Sender;
use tokio::time::{sleep, timeout};

use crate::closing::Closing;
use crate::code::is_local;
use crate::command::Command;
use crate::engine::Inner;
use crate::message::{Abilities, Envelope, Hello, Message, Welcome};
use crate::rate::Rate;
use crate::wire::{self, ReadProblem, clock_ahead, unix_millis};

const GREETING: Duration = Duration::from_secs(10);
const SENT_PER_SECOND: f32 = 10.0;
const SENT_AT_ONCE: f32 = 20.0;
const READ_PER_SECOND: f32 = 20.0;
// A connection may hang for some seconds and then deliver all that was sent meanwhile, which isn't a flood.
const READ_AT_ONCE: f32 = 240.0;
const INVALID_COST: f32 = 10.0;
const MAX_WAITING: usize = 64;
const LONGEST_DELAY: u64 = 15_000;

// A connection on which both sides said hello.
pub struct Arrival {
    pub peer: EndpointId,
    pub name: String,
    pub abilities: Option<Abilities>,
    // Given by the device with the lower ID, which decides about spare connections. None on that device itself.
    pub turn: Option<u64>,
    pub connection: Connection,
    // See `SavedDevice::clock`.
    pub clock: i64,
    send: SendStream,
    recv: RecvStream,
}

pub async fn greet(
    connection: Connection,
    own: EndpointId,
    hello: Hello,
    is_caller: bool,
) -> Result<Arrival, Option<Closing>> {
    let greeting = timeout(GREETING, exchange(&connection, own, hello, is_caller)).await;
    let (hello, turn, send, recv) = match greeting {
        Ok(Some(greeting)) => greeting,
        // Both sides find out by themselves, so it doesn't matter which one closes first.
        Ok(None) if connection.close_reason().is_none() => {
            Closing::Broken.close(&connection);
            return Err(None);
        }
        Ok(None) => return Err(connection.close_reason().as_ref().and_then(Closing::of)),
        Err(_) => {
            Closing::Broken.close(&connection);
            return Err(None);
        }
    };
    if !hello.is_understood() {
        Closing::OtherVersion.close(&connection);
        return Err(Some(Closing::OtherVersion));
    }
    Ok(Arrival {
        peer: connection.remote_id(),
        name: hello.name,
        abilities: hello.abilities,
        turn,
        connection,
        clock: clock_ahead(hello.time),
        send,
        recv,
    })
}

type Greeting = (Hello, Option<u64>, SendStream, RecvStream);

async fn exchange(connection: &Connection, own: EndpointId, ours: Hello, is_caller: bool) -> Option<Greeting> {
    let (mut send, mut recv, hello): (_, _, Hello);
    if is_caller {
        (send, recv) = connection.open_bi().await.ok()?;
        wire::write(&mut send, &ours).await.ok()?;
        hello = wire::read_as(&mut recv).await.ok()?;
    } else {
        (send, recv) = connection.accept_bi().await.ok()?;
        hello = wire::read_as(&mut recv).await.ok()?;
        wire::write(&mut send, &ours).await.ok()?;
    }
    let decides = own < connection.remote_id();
    let turn = match decides || !hello.is_understood() {
        true => None,
        false => Some(wire::read_as::<Welcome>(&mut recv).await.ok()?.turn),
    };
    Some((hello, turn, send, recv))
}

// What is waiting to be sent to one device.
#[derive(Default)]
pub struct Outbox {
    waiting: Mutex<VecDeque<Message>>,
    changed: Notify,
}

impl Outbox {
    // False if the other side has stopped taking messages.
    pub fn push(&self, message: Message) -> bool {
        let mut waiting = self.waiting.lock();
        // Not past anything whose place in the order matters.
        let later = waiting.iter().rev().take_while(|it| it.is_replaceable()).position(|it| message.replaces(it));
        if let Some(later) = later {
            let earlier = waiting.len() - 1 - later;
            waiting.remove(earlier);
        }
        if waiting.len() >= MAX_WAITING {
            return false;
        }
        waiting.push_back(message);
        self.changed.notify_one();
        true
    }

    async fn next(&self) -> Message {
        loop {
            let message = self.waiting.lock().pop_front();
            match message {
                Some(message) => return message,
                None => self.changed.notified().await,
            }
        }
    }
}

// `welcome` is the turn, on the device that decides about it.
pub fn run(arrival: Arrival, number: u64, welcome: Option<u64>, outbox: Arc<Outbox>, inner: Sender<Inner>) {
    let Arrival { peer, connection, send, recv, .. } = arrival;
    tokio::spawn(write(send, welcome, outbox, connection.clone()));
    tokio::spawn(note_addresses(peer, connection.clone(), inner.clone()));
    tokio::spawn(async move {
        let reason = read(recv, peer, number, &connection, &inner).await;
        let _ = inner.send(Inner::Lost { peer, number, reason }).await;
    });
}

async fn write(mut send: SendStream, welcome: Option<u64>, outbox: Arc<Outbox>, connection: Connection) {
    let mut rate = Rate::new(SENT_PER_SECOND, SENT_AT_ONCE);
    if let Some(turn) = welcome
        && wire::write(&mut send, &Welcome { turn }).await.is_err()
    {
        return;
    }
    loop {
        sleep(rate.wait()).await;
        let message = tokio::select! {
            message = outbox.next() => message,
            _ = connection.closed() => return,
        };
        // The position in it is worked out here, at the moment it leaves.
        if let Err(error) = wire::write(&mut send, &Envelope { sent_at: unix_millis(), message }).await {
            log::debug!("couldn't send to a device: {error:#}");
            return;
        }
    }
}

// Returns why the connection ended, if one of the sides said so.
async fn read(
    mut recv: RecvStream,
    peer: EndpointId,
    number: u64,
    connection: &Connection,
    inner: &Sender<Inner>,
) -> Option<Closing> {
    let mut rate = Rate::new(READ_PER_SECOND, READ_AT_ONCE);
    let mut buffer = Vec::new();
    let mut least_difference = i64::MAX;
    loop {
        match wire::read(&mut recv, &mut buffer).await {
            Ok(()) => {}
            Err(ReadProblem::Ended) => {
                // Asked first, because closing it here replaces the other side's reason. It may still be open if only
                // the stream was ended.
                let reason = connection.close_reason().as_ref().and_then(Closing::of);
                Closing::Broken.close(connection);
                return reason;
            }
            Err(ReadProblem::TooLarge) => {
                Closing::TooLarge.close(connection);
                return Some(Closing::TooLarge);
            }
        }
        let envelope = serde_json::from_slice::<Envelope>(&buffer).ok();
        let is_unknown = envelope
            .as_ref()
            .is_some_and(|it| matches!(it.message, Message::Unknown | Message::Command { command: Command::Unknown }));
        let valid = envelope.filter(|it| it.message.is_valid());
        let cost = if valid.is_some() || is_unknown { 1.0 } else { INVALID_COST };
        if !rate.take(cost) {
            Closing::TooMuch.close(connection);
            return Some(Closing::TooMuch);
        }
        let Some(Envelope { sent_at, mut message }) = valid else { continue };

        // The clocks differ by an unknown amount, but what a message took longer than the fastest one was a delay.
        let difference = i64::try_from(unix_millis()).unwrap_or(0).saturating_sub(i64::try_from(sent_at).unwrap_or(0));
        least_difference = least_difference.min(difference);
        let delay = difference.saturating_sub(least_difference).unsigned_abs().min(LONGEST_DELAY);
        if let Message::State { playback: Some(playback), .. } | Message::Give { playback, .. } = &mut message {
            let way =
                connection.paths().iter().find(|path| path.is_selected()).map_or(Duration::ZERO, |path| path.rtt() / 2);
            playback.sent_before(Duration::from_millis(delay) + way);
        }
        inner.send(Inner::Said { peer, number, message }).await.ok()?;
    }
}

async fn note_addresses(peer: EndpointId, connection: Connection, inner: Sender<Inner>) {
    let mut paths = connection.paths_stream();
    while let Some(paths) = paths.next().await {
        let direct = paths.iter().find(|path| path.is_selected()).and_then(|path| match path.remote_addr() {
            TransportAddr::Ip(address) if is_local(address.ip()) => Some(*address),
            _ => None,
        });
        if let Some(address) = direct
            && inner.send(Inner::Seen { peer, address }).await.is_err()
        {
            return;
        }
    }
}
