use std::fs::{File, OpenOptions, Permissions, create_dir_all, remove_file, set_permissions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use crate::Start;

// Longer than the longest link.
const LONGEST_LINK: usize = 64 << 10;
// A program that is closing can take a few seconds to save everything.
const PATIENCE: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(20);
// For one answer. A program that hangs must not keep others from starting for good.
const ANSWER: Duration = Duration::from_secs(2);
const RECEIVED: u8 = 1;

// Being the one running program. Dropping it changes nothing.
pub struct Claim(Arc<File>);

impl Claim {
    // Before the end of the program, for another start that mustn't wait for that.
    pub fn let_go(self) {
        // SAFETY: the file is open.
        if unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) } != 0 {
            log::warn!("letting another start of the program in: {}", io::Error::last_os_error());
        }
    }
}

// Makes this the one running program of the user with this data folder, or passes the link to the one there is.
pub fn claim(data: &Path, link: &str) -> Result<Start> {
    // The data itself can be a file.
    let folder = data.parent().context("the data has no folder")?;
    create_dir_all(folder)?;
    let (lock, socket) = (folder.join("running.lock"), folder.join("running.sock"));
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if let Some(lock) = lock_file(&lock)? {
            // Whoever left the socket behind is gone, because the lock was free.
            match remove_file(&socket) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error).context("the old socket"),
                _ => {}
            }
            let lock = Arc::new(lock);
            let links = listen(&socket, lock.clone()).context("listening for links")?;
            return Ok(Start::First(links, Claim(lock)));
        }
        if pass_on(&socket, link).is_ok_and(|is_received| is_received) {
            return Ok(Start::PassedOn);
        }
        sleep(RETRY);
    }
    bail!("the running program doesn't answer")
}

// Whether the user also runs a copy with other data. There are no portable ones here, so all copies have the same.
pub fn others_run(_: &Path) -> Result<bool> {
    Ok(false)
}

// The system lets go of the lock when the program ends, however that happens.
fn lock_file(path: &Path) -> Result<Option<File>> {
    let file = OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path)?;
    // SAFETY: the file is open.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let error = io::Error::last_os_error();
    if error.kind() == ErrorKind::WouldBlock { Ok(None) } else { Err(error).context("locking the data folder") }
}

fn pass_on(socket: &Path, link: &str) -> io::Result<bool> {
    let mut running = UnixStream::connect(socket)?;
    running.set_read_timeout(Some(ANSWER))?;
    running.set_write_timeout(Some(ANSWER))?;
    running.write_all(&(link.len() as u32).to_le_bytes())?;
    running.write_all(link.as_bytes())?;
    let mut answer = [0];
    running.read_exact(&mut answer)?;
    Ok(answer[0] == RECEIVED)
}

fn listen(socket: &Path, lock: Arc<File>) -> io::Result<UnboundedReceiver<String>> {
    let listener = UnixListener::bind(socket)?;
    set_permissions(socket, Permissions::from_mode(0o600))?;
    let (sender, receiver) = unbounded();
    spawn(move || {
        let _lock = lock;
        for connection in listener.incoming() {
            match connection {
                Ok(connection) => {
                    let sender = sender.clone();
                    // One that never sends anything must not keep the others waiting.
                    spawn(move || receive(connection, &sender));
                }
                Err(error) => {
                    log::warn!("a link didn't arrive: {error}");
                    sleep(RETRY);
                }
            }
        }
    });
    Ok(receiver)
}

fn receive(mut connection: UnixStream, sender: &UnboundedSender<String>) {
    let mut read = || -> io::Result<String> {
        connection.set_read_timeout(Some(ANSWER))?;
        let mut length = [0; 4];
        connection.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > LONGEST_LINK {
            return Err(io::Error::other("it's too long"));
        }
        let mut link = vec![0; length];
        connection.read_exact(&mut link)?;
        String::from_utf8(link).map_err(io::Error::other)
    };
    match read() {
        Ok(link) => {
            if sender.unbounded_send(link).is_ok() {
                let _ = connection.write_all(&[RECEIVED]);
            }
        }
        Err(error) => log::warn!("a link didn't arrive: {error}"),
    }
}
