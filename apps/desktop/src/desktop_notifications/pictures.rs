use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail, ensure};
use futures::AsyncReadExt;
use gpui::http_client::{AsyncBody, HttpClient};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use url::Url;

const HOSTS: [&str; 3] = ["ytimg.com", "ggpht.com", "googleusercontent.com"];
const PATIENCE: Duration = Duration::from_secs(5);
// Windows ignores bigger ones on a metered connection.
const LARGEST: usize = 1 << 20;
const MOST: usize = 60;
// Windows drops a notification after three days.
const OLD: Duration = Duration::from_hours(72);

// Windows only shows pictures that are files.
#[derive(Clone)]
pub struct Pictures {
    folder: PathBuf,
}

impl Pictures {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    // A notification does without one that doesn't load.
    pub async fn load(&self, client: &dyn HttpClient, address: Option<&str>) -> Option<PathBuf> {
        let address = address.filter(|address| is_youtubes(address))?;
        match timeout(PATIENCE, self.fetch(client, address)).await {
            Ok(Ok(file)) => return Some(file),
            Ok(Err(error)) => log::warn!("a notification has no picture: {error:#}"),
            Err(_) => log::warn!("a notification has no picture: it took too long"),
        }
        None
    }

    async fn fetch(&self, client: &dyn HttpClient, address: &str) -> Result<PathBuf> {
        let mut response = client.get(address, AsyncBody::empty(), true).await?;
        ensure!(response.status().is_success(), "the answer was {}", response.status());
        let mut picture = Vec::new();
        response.body_mut().take(LARGEST as u64 + 1).read_to_end(&mut picture).await?;
        ensure!(picture.len() <= LARGEST, "it's too big");
        let kind = match picture.as_slice() {
            [0xff, 0xd8, 0xff, ..] => "jpg",
            [0x89, b'P', b'N', b'G', ..] => "png",
            _ => bail!("no system shows it"),
        };
        let mut hasher = DefaultHasher::new();
        address.hash(&mut hasher);
        let (folder, name) = (self.folder.clone(), format!("{:016x}.{kind}", hasher.finish()));
        spawn_blocking(move || {
            fs::create_dir_all(&folder)?;
            let file = folder.join(name);
            fs::write(&file, picture)?;
            trim(&folder)?;
            Ok(file)
        })
        .await?
    }

    pub async fn remove(self) -> Result<()> {
        spawn_blocking(move || {
            if self.folder.exists() {
                fs::remove_dir_all(&self.folder).context("removing the pictures of notifications")?;
            }
            Ok(())
        })
        .await?
    }
}

fn is_youtubes(address: &str) -> bool {
    let Ok(address) = Url::parse(address) else { return false };
    let is_known = |host: &str| {
        HOSTS.iter().any(|known| host.strip_suffix(known).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
    };
    address.scheme() == "https" && address.host_str().is_some_and(is_known)
}

fn trim(folder: &Path) -> Result<()> {
    let mut files: Vec<_> = fs::read_dir(folder)?
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort_unstable_by(|(a, _), (b, _)| b.cmp(a));
    let now = SystemTime::now();
    for (index, (written, file)) in files.into_iter().enumerate() {
        if index >= MOST || now.duration_since(written).is_ok_and(|age| age > OLD) {
            fs::remove_file(file)?;
        }
    }
    Ok(())
}
