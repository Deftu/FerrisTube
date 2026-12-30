use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use ferristube_innertube::Notifications;
use ferristube_notifications_sys::{Item, New, News};
use parking_lot::Mutex;

use crate::backend::Backend;

// `News`, in a file.
#[derive(Clone)]
pub struct SavedNews {
    news: News,
    file: Arc<File>,
}

struct File {
    path: PathBuf,
    latest: Mutex<News>,
    // Only one at a time writes, and always the latest.
    turn: Mutex<()>,
}

impl SavedNews {
    pub fn new(path: PathBuf) -> Self {
        let file = File { path, latest: Mutex::default(), turn: Mutex::default() };
        Self { news: News::default(), file: Arc::new(file) }
    }

    // Blocks.
    pub fn load(&mut self) {
        match read(&self.file.path) {
            Ok(news) => self.news = news,
            Err(error) => log::warn!("what is known about notifications is lost: {error:#}"),
        }
    }

    pub fn get(&self) -> &News {
        &self.news
    }

    pub fn change<T>(&mut self, backend: &Backend, change: impl FnOnce(&mut News) -> T) -> T {
        let before = self.news.clone();
        let result = change(&mut self.news);
        if self.news != before {
            self.file.latest.lock().clone_from(&self.news);
            let file = self.file.clone();
            backend.finish(backend.run_blocking(move || file.write()));
        }
        result
    }

    pub fn look(&mut self, backend: &Backend, who: &str, count: u32, list: &Notifications) -> New {
        let sections: Vec<Vec<_>> = list
            .sections
            .iter()
            .map(|section| section.items.iter().map(|sent| Item { id: &sent.id, is_read: sent.is_read }).collect())
            .collect();
        self.change(backend, |news| news.look(who, count, &sections, list.next.is_some()))
    }

    pub fn open(&mut self, backend: &Backend, who: &str, list: &Notifications) {
        let ids = list.sections.iter().flat_map(|section| &section.items).map(|sent| sent.id.as_str());
        self.change(backend, |news| news.open(who, ids));
    }
}

fn read(path: &Path) -> Result<News> {
    match fs::read(path) {
        Ok(text) => Ok(serde_json::from_slice(&text)?),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(News::default()),
        Err(error) => Err(error.into()),
    }
}

impl File {
    fn write(&self) -> Result<()> {
        let _turn = self.turn.lock();
        let news = serde_json::to_vec(&*self.latest.lock())?;
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let partial = self.path.with_extension("partial");
        fs::write(&partial, news)?;
        fs::rename(partial, &self.path).context("saving what is known about notifications")
    }
}
