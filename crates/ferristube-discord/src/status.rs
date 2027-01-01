use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::Builder;
use std::time::{Duration, Instant};

use anyhow::Result;
use discord_rich_presence::activity::Activity;

use crate::connection::Connection;
use crate::{Choices, Watching};

// Discord takes five updates in 20 seconds.
const UPDATE_INTERVAL: Duration = Duration::from_secs(4);
const RETRY_INTERVAL: Duration = Duration::from_secs(20);

// FerrisTube on discord.com/developers. Not a secret.
const APPLICATION: &str = "1587555790200377426";

type Wish = Option<(Watching, Choices)>;

// Talks to Discord on a thread of its own, because reading from it blocks.
pub struct Status(Sender<Wish>);

impl Status {
    // The thread ends with this.
    pub fn start() -> Self {
        let (wishes, received) = channel();
        let thread = Builder::new().name("discord".into()).spawn(move || run(&received));
        if let Err(error) = thread {
            log::warn!("starting the thread for Discord: {error}");
        }
        Self(wishes)
    }

    // Nothing takes the status away.
    pub fn show(&self, watching: Wish) {
        // Without the thread there is nobody to tell.
        let _ = self.0.send(watching);
    }
}

fn run(wishes: &Receiver<Wish>) {
    let mut connection = None;
    let mut wish: Wish = None;
    let mut shown: Wish = None;
    let mut next_try = Instant::now();
    loop {
        let received = if wish == shown {
            wishes.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            wishes.recv_timeout(next_try.saturating_duration_since(Instant::now()))
        };
        match received {
            Ok(newer) => {
                wish = newer;
                if wish.is_none() {
                    connection = None;
                    shown = None;
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some((watching, choices)) = &wish else { continue };
        next_try = Instant::now() + UPDATE_INTERVAL;
        match show(&mut connection, watching.activity(choices)) {
            Ok(()) => shown.clone_from(&wish),
            Err(error) => {
                log::debug!("Discord doesn't show what plays: {error:#}");
                connection = None;
                shown = None;
                next_try = Instant::now() + RETRY_INTERVAL;
            }
        }
    }
}

fn show(connection: &mut Option<Connection>, activity: Activity<'_>) -> Result<()> {
    let connection = match connection {
        Some(connection) => connection,
        None => connection.insert(Connection::open(APPLICATION)?),
    };
    connection.show(activity)
}
