use std::fs::read_dir;
use std::path::PathBuf;

use crate::delete::What;
use crate::left::{Left, Thing, Why};
use crate::listing::Listing;
use crate::names::{Group, SETTINGS, group};
use crate::places::{Own, Places};
use crate::saved::Saved;
use crate::videos::{Root, folders};

// What the app has saved. It also deletes it: once the settings are gone, nobody can find a chosen folder again, so
// whoever wants to delete more later has to keep this.
pub struct Found {
    // With the sign-ins, the history, the extensions and the paired devices. Nothing if there is none of it.
    pub settings: Option<Part>,
    // The folders that have any, or could have some.
    pub videos: Vec<Videos>,
    // What comes back by itself: the cache, the voice file, and what a sign-in left behind.
    pub rest: Option<Part>,
    // The person's own folders, which are never touched.
    pub own: Vec<PathBuf>,
    pub(crate) places: Places,
    pub(crate) roots: Vec<Root>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    // Nothing if only sign-ins are there, whose size nobody tells.
    pub bytes: u64,
    pub places: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Videos {
    pub folder: PathBuf,
    pub bytes: u64,
    pub count: u32,
    // Why they can't be deleted. Nothing else is known about them then.
    pub stays: Option<Why>,
}

#[derive(Default)]
pub struct Listings {
    pub videos: Listing,
    // With what is beside the videos.
    pub rest: Listing,
    pub settings: Listing,
}

// Blocks, and changes nothing.
pub fn find(places: &Places) -> Found {
    let saved = Saved::read(places);
    let roots = Root::all(places, saved.videos);
    let mut own: Vec<_> = places.screenshots.clone().into_iter().chain(saved.screenshots).collect();
    own.retain(|folder| folder.is_dir());
    let mut found = Found { settings: None, videos: Vec::new(), rest: None, own, places: places.clone(), roots };
    for root in &found.roots {
        let (mut videos, stays) = (Listing::default(), root.stays(places));
        let count = if stays.is_none() { root.list(&mut videos, &mut Listing::default()) } else { 0 };
        if count > 0 || stays.is_some() {
            found.videos.push(Videos { folder: root.folder.clone(), bytes: videos.bytes(), count, stays });
        }
    }
    let Listings { rest, settings, .. } = found.list(What { settings: true, videos: false, rest: true });
    let has_sign_ins = places.vault.count().unwrap_or_else(|error| {
        log::warn!("looking for sign-ins: {error:#}");
        0
    }) > 0;
    found.settings = part(&settings, has_sign_ins);
    found.rest = part(&rest, false);
    found
}

// Something that only stays because it's a link counts too, as the person should hear about it.
fn part(listing: &Listing, has_more: bool) -> Option<Part> {
    let links = listing.left.iter().filter_map(|left| match (&left.what, &left.why) {
        (Thing::Path(path), Why::LeadsElsewhere(_)) => Some(path.clone()),
        _ => None,
    });
    let places: Vec<_> = listing.places().into_iter().chain(links).collect();
    (has_more || !places.is_empty()).then(|| Part { bytes: listing.bytes(), places })
}

impl Found {
    // Everything that deleting this would delete, but nothing of the videos.
    pub(crate) fn list(&self, what: What) -> Listings {
        let mut lists = Listings::default();
        let kept = self.kept();
        let Places { config, data, cache, traces, .. } = &self.places;
        if what.rest && !lists.rest.leads_elsewhere(cache) {
            lists.rest.tree(cache, &kept);
        }
        // Only the settings are in there, unless it's the same folder.
        let has_both = data.path() == config.path();
        let owns = [config].into_iter().filter(|_| what.settings || has_both);
        let owns = owns.chain([data].into_iter().filter(|_| !has_both));
        for own in owns {
            self.list_inside(own, what, &kept, &mut lists);
        }
        if what.settings {
            for trace in traces {
                if !lists.settings.leads_elsewhere(trace) {
                    lists.settings.tree(trace, &kept);
                }
            }
        }
        lists
    }

    // The person's, and what only goes with the videos.
    fn kept(&self) -> Vec<PathBuf> {
        self.own.iter().cloned().chain(folders(&self.roots).map(Into::into)).collect()
    }

    fn list_inside(&self, own: &Own, what: What, kept: &[PathBuf], lists: &mut Listings) {
        let is_wanted = |group| match group {
            Group::Settings => what.settings,
            Group::Rest => what.rest,
            Group::Videos => false,
        };
        let first = if what.settings { &mut lists.settings } else { &mut lists.rest };
        if first.leads_elsewhere(own) {
            return;
        }
        let mut entries: Vec<_> = match read_dir(own.path()) {
            Ok(entries) => entries.flatten().map(|entry| entry.file_name()).collect(),
            Err(error) => return first.unread(own.path().to_owned(), &error),
        };
        // These know where the videos are, so whoever is stopped before the end can begin again.
        let settings = SETTINGS.trim_end_matches(".json");
        entries.sort_by_key(|name| {
            let name = name.to_string_lossy();
            (name.starts_with(settings), name == SETTINGS)
        });
        for name in entries {
            let known = name.to_str().and_then(group);
            let entry = own.inside(&name);
            if entry.path() == self.places.cache.path() {
                continue;
            }
            match known {
                Some(Group::Rest) if is_wanted(Group::Rest) => lists.rest.tree(&entry, kept),
                Some(Group::Settings) if is_wanted(Group::Settings) => lists.settings.tree(&entry, kept),
                Some(_) => {}
                None if what.settings => {
                    let mut unknown = Listing::default();
                    unknown.tree(&entry, kept);
                    let count = unknown.steps.len() as u32;
                    if count > 0 {
                        let what = Thing::Path(entry.path().to_owned());
                        lists.settings.left.push(Left { what, bytes: unknown.bytes(), count, why: Why::NotOurs });
                    }
                }
                None => {}
            }
        }
    }
}
