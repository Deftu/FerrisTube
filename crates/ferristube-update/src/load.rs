use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::join;
use tokio::sync::mpsc::{Receiver, channel};
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use url::Url;

use crate::destination::{Destination, Incoming, Loaded};
use crate::package::Package;
use crate::problem::{Problem, ProblemKind};
use crate::web::{PATIENCE, open};

const TRIES: u32 = 3;
const PAUSE: Duration = Duration::from_secs(2);
const WAITING_PARTS: usize = 16;

pub struct Load {
    pub client: Client,
    pub url: Url,
    pub package: Package,
    pub destination: Arc<dyn Destination>,
}

impl Load {
    // `tell` hears how many bytes are there, for each part that comes in.
    pub async fn run(self, mut tell: impl FnMut(u64)) -> Result<Loaded, Problem> {
        let (destination, package) = (self.destination.clone(), self.package.clone());
        if let Some(loaded) = blocking(move || Ok(destination.find(&package))).await? {
            return Ok(loaded);
        }
        let mut tries = 0;
        loop {
            tell(0);
            tries += 1;
            match self.attempt(&mut tell).await {
                Err(problem)
                    if tries < TRIES && matches!(problem.kind, ProblemKind::NoConnection | ProblemKind::NotGenuine) =>
                {
                    log::warn!("downloading an update, try {tries}: {problem}");
                    sleep(PAUSE * tries).await;
                }
                result => return result,
            }
        }
    }

    async fn attempt(&self, tell: &mut impl FnMut(u64)) -> Result<Loaded, Problem> {
        let (destination, package) = (self.destination.clone(), self.package.clone());
        let incoming = blocking(move || destination.begin(&package)).await?;
        let mut response = open(&self.client, self.url.clone()).await?;
        if let Some(size) = response.content_length()
            && size != self.package.size
        {
            return Err(Problem::not_genuine(format!("{size} bytes instead of {}", self.package.size)));
        }
        let (parts, received) = channel(WAITING_PARTS);
        let package = self.package.clone();
        let writing = blocking(move || write(incoming, &package, received));
        let reading = async {
            // Dropped at the end. Without the last word, the other side throws away what it has.
            let parts = parts;
            let mut loaded = 0;
            loop {
                let part = timeout(PATIENCE, response.chunk()).await;
                let part = part.map_err(|_| cut_off("nothing came in time"))?.map_err(Problem::network)?;
                let is_last = part.is_none();
                loaded += part.as_ref().map_or(0, |part| part.len() as u64);
                if loaded > self.package.size {
                    return Err(Problem::not_genuine("more bytes than there should be"));
                }
                if is_last && loaded < self.package.size {
                    return Err(cut_off("the file ended too early"));
                }
                // If nobody listens any more, writing failed and says why.
                if parts.send(part).await.is_err() || is_last {
                    return Ok(());
                }
                tell(loaded);
            }
        };
        let (read, written) = join!(reading, writing);
        read.and(written)
    }
}

fn cut_off(detail: &str) -> Problem {
    Problem::new(ProblemKind::NoConnection, detail)
}

fn write<T: AsRef<[u8]>>(
    mut incoming: Box<dyn Incoming>,
    package: &Package,
    mut parts: Receiver<Option<T>>,
) -> Result<Loaded, Problem> {
    let mut hash = Sha256::new();
    while let Some(part) = parts.blocking_recv() {
        let Some(part) = part else {
            package.compare(hash)?;
            incoming.flush().map_err(Problem::disk)?;
            return incoming.finish();
        };
        hash.update(&part);
        incoming.write_all(part.as_ref()).map_err(Problem::disk)?;
    }
    Err(cut_off("the download stopped"))
}

pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Problem> + Send + 'static,
) -> Result<T, Problem> {
    spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(Problem::new(ProblemKind::Disk, format!("a background task stopped: {error}"))))
}
