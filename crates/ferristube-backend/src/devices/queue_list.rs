use ferristube_link::{MAX_QUEUE, Queue, Video, VideoId};

pub const MAX_QUEUED: usize = MAX_QUEUE;

pub trait Listed {
    fn id(&self) -> &str;
    // It was refused, so it's passed over.
    fn is_broken(&self) -> bool;
    // Only this device has it, so the others don't hear of it.
    fn is_local(&self) -> bool {
        false
    }
}

// The videos of a queue, and which of them plays.
#[derive(Clone)]
pub struct QueueList<T> {
    pub entries: Vec<T>,
    // The entry that plays or, while a video from elsewhere does, the one that follows it.
    pub at: usize,
    pub is_playing: bool,
}

impl<T> Default for QueueList<T> {
    fn default() -> Self {
        Self { entries: Vec::new(), at: 0, is_playing: false }
    }
}

impl<T: Listed> QueueList<T> {
    pub fn index_of(&self, video_id: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id() == video_id)
    }

    pub fn next_index(&self) -> usize {
        self.at + usize::from(self.is_playing)
    }

    pub fn current(&self) -> Option<usize> {
        self.is_playing.then_some(self.at)
    }

    pub fn next(&self) -> Option<&T> {
        self.entries.get(self.next_index()..)?.iter().find(|entry| !entry.is_broken())
    }

    pub fn previous(&self) -> Option<&T> {
        self.entries.get(..self.at)?.iter().rev().find(|entry| !entry.is_broken())
    }

    // What plays goes on, also when its entry is gone.
    pub fn take(&mut self, index: usize) -> T {
        if index < self.at {
            self.at -= 1;
        } else if index == self.at {
            self.is_playing = false;
        }
        self.entries.remove(index)
    }

    pub fn move_entry(&mut self, from: usize, to: usize) {
        let was_playing = self.is_playing && from == self.at;
        let entry = self.take(from);
        self.entries.insert(to, entry);
        if was_playing {
            (self.at, self.is_playing) = (to, true);
        } else if to < self.next_index() {
            self.at += 1;
        }
    }

    // Another video plays now, which may be one of these.
    pub fn follow(&mut self, playing: Option<usize>) {
        self.at = playing.unwrap_or_else(|| self.next_index());
        self.is_playing = playing.is_some();
    }

    // What the paired devices see of it.
    pub fn shared(&self) -> Queue {
        let id_of = |entry: &T| VideoId::new(entry.id()).filter(|_| !entry.is_local());
        let videos = self.entries.iter().filter_map(id_of).map(|id| Video { id, is_short: false }).collect();
        // Their places among those that are shared.
        let place = |index: usize| self.entries.iter().take(index).filter(|entry| id_of(entry).is_some()).count();
        let current = self.current().filter(|&at| self.entries.get(at).and_then(id_of).is_some());
        Queue { videos, current: current.map(place), next: place(self.next_index()) }
    }

    // Where the entry has to go, so that `place` of those that are shared come before it.
    pub fn full_place(&self, from: usize, place: usize) -> usize {
        let others = self.entries.iter().enumerate().filter(|(index, _)| *index != from);
        let mut before = 0;
        for (index, (_, entry)) in others.enumerate() {
            if before == place {
                return index;
            }
            before += usize::from(!entry.is_local());
        }
        self.entries.len().saturating_sub(1)
    }

    // That of another device, which hands its video over.
    pub fn from_shared(queue: &Queue, entry: impl FnMut(&Video) -> T) -> Self {
        let entries = queue.videos.iter().take(MAX_QUEUED).map(entry).collect();
        Self { entries, at: queue.current.unwrap_or(queue.next), is_playing: queue.current.is_some() }
    }
}
