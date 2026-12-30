use anyhow::{Context, Result, ensure};
use ferristube_account_sys as vault;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::saved::SavedAccount;
use crate::session::{Session, SessionId};

const INDEX: &str = "youtube accounts";
// Where the app's first versions kept their only session.
const FIRST: &str = "youtube session";

// Keeps the accounts in the system's credential store. Every call blocks. Other copies of the app
// use the same entries, so what is there is read again before it is changed.
#[derive(Clone, Copy, Default)]
pub struct Store {
    // Without it nothing is read or written.
    is_lasting: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Index {
    accounts: Vec<SessionId>,
    pub current: Option<SessionId>,
}

impl Store {
    pub const LASTING: Self = Self { is_lasting: true };

    pub fn load(self) -> (Vec<SavedAccount>, Option<SessionId>) {
        let first = self.adopt_first().unwrap_or_else(|(session, error)| {
            log::warn!("couldn't take over the saved sign-in: {error:#}");
            session
        });
        let mut accounts = self.accounts();
        let index = read::<Index>(INDEX).ok().flatten().unwrap_or_default();
        let mut current = index.current;
        // Not taken over completely, but still a sign-in.
        if let Some(session) = first {
            current = current.or(Some(session.id));
            if !accounts.iter().any(|account| account.id() == session.id) {
                accounts.push(SavedAccount::new(session));
            }
        }
        let current =
            current.filter(|id| accounts.iter().any(|account| account.id() == *id && !account.session.is_ended()));
        (accounts, current)
    }

    // One that can't be read doesn't keep the others from loading.
    pub fn accounts(self) -> Vec<SavedAccount> {
        if !self.is_lasting {
            return Vec::new();
        }
        let index = read::<Index>(INDEX).unwrap_or_else(|error| {
            log::warn!("couldn't read the list of saved sign-ins: {error:#}");
            None
        });
        let ids = index.unwrap_or_default().accounts;
        ids.into_iter()
            .filter_map(|id| {
                read(&entry(id)).unwrap_or_else(|error| {
                    log::warn!("couldn't read a saved sign-in: {error:#}");
                    None
                })
            })
            .collect()
    }

    // The first version's entry goes only after its session was read back from its new place. Returns
    // the session if that isn't done.
    fn adopt_first(self) -> Result<Option<Session>, (Option<Session>, anyhow::Error)> {
        const TRIES: usize = 3;
        for attempt in 0..TRIES {
            let old = vault::load(FIRST).map_err(|error| (None, error))?;
            let Some(old) = old else { return Ok(None) };
            let session: Session = parse(&old).map_err(|error| (None, error))?;
            let copy = || {
                let id = session.id;
                // It was taken over before, and may have newer cookies since.
                let is_done = attempt == 0
                    && read::<Index>(INDEX)?.is_some_and(|index| index.accounts.contains(&id))
                    && read::<SavedAccount>(&entry(id)).is_ok_and(|account| account.is_some());
                if !is_done {
                    change_index(|index| index.add(id))?;
                    write(&entry(id), &SavedAccount::new(session.clone()))?;
                    let saved = read::<SavedAccount>(&entry(id))?;
                    ensure!(saved.is_some_and(|saved| saved.session == session), "it wasn't saved");
                }
                change_index(|index| index.current = index.current.or(Some(id)))?;
                let index = read::<Index>(INDEX)?;
                ensure!(index.is_some_and(|index| index.accounts.contains(&id)), "it wasn't listed");
                // An older version that still runs may have saved newer cookies meanwhile.
                let is_same = vault::load(FIRST)?.is_none_or(|now| now == old);
                if is_same {
                    vault::delete(FIRST)?;
                }
                Ok(is_same)
            };
            match copy() {
                Ok(true) => return Ok(None),
                Ok(false) => {}
                Err(error) => return Err((Some(session), error)),
            }
        }
        // Everything is in its new place, and the next start tries again.
        Ok(None)
    }

    pub fn add(self, account: &SavedAccount) -> Result<()> {
        if !self.is_lasting {
            return Ok(());
        }
        let id = account.id();
        // Listed first, so that signing out also finds an entry that was only saved in part.
        let added = change_index(|index| index.add(id))
            .and_then(|()| write(&entry(id), account))
            .and_then(|()| change_index(|index| index.current = Some(id)));
        if added.is_err()
            && let Err(error) = self.delete(id)
        {
            log::warn!("couldn't delete an incomplete sign-in: {error:#}");
        }
        added.context("saving the sign-in")
    }

    // Another copy of the app may have signed the account out since. Then it stays that way.
    pub fn change(self, id: SessionId, change: impl FnOnce(&mut SavedAccount)) -> Result<()> {
        if !self.is_lasting {
            return Ok(());
        }
        let name = entry(id);
        let saved = read::<SavedAccount>(&name);
        if !matches!(saved, Ok(Some(_)))
            && let Some(session) = first(id)?
        {
            let mut account = SavedAccount::new(session);
            change(&mut account);
            return write(FIRST, &account.session);
        }
        match saved? {
            Some(mut account) if !account.session.is_ended() => {
                change(&mut account);
                write(&name, &account)
            }
            _ => Ok(()),
        }
    }

    pub fn set_current(self, id: Option<SessionId>) -> Result<()> {
        if !self.is_lasting {
            return Ok(());
        }
        change_index(|index| index.current = id)
    }

    pub fn delete(self, id: SessionId) -> Result<()> {
        if !self.is_lasting {
            return Ok(());
        }
        vault::delete(&entry(id)).context("deleting the sign-in")?;
        if first(id).is_ok_and(|session| session.is_some()) {
            vault::delete(FIRST).context("deleting the sign-in")?;
        }
        change_index(|index| {
            index.accounts.retain(|saved| *saved != id);
            index.current = index.current.filter(|current| *current != id);
        })
    }

    // Also the ones that can't be read.
    pub fn delete_all(self, known: &[SessionId]) -> Result<()> {
        if !self.is_lasting {
            return Ok(());
        }
        let listed = read::<Index>(INDEX).ok().flatten().unwrap_or_default().accounts;
        for id in listed.iter().chain(known) {
            vault::delete(&entry(*id)).context("deleting a sign-in")?;
        }
        vault::delete(FIRST).context("deleting the sign-in")?;
        vault::delete(INDEX).context("deleting the list of sign-ins")
    }
}

impl Index {
    fn add(&mut self, id: SessionId) {
        if !self.accounts.contains(&id) {
            self.accounts.push(id);
        }
    }
}

fn entry(id: SessionId) -> String {
    format!("youtube account {id}")
}

// Only there if it couldn't be taken over.
fn first(id: SessionId) -> Result<Option<Session>> {
    Ok(read::<Session>(FIRST)?.filter(|session| session.id == id))
}

fn change_index(change: impl FnOnce(&mut Index)) -> Result<()> {
    let saved = vault::load(INDEX)?;
    let mut index: Index = saved.and_then(|saved| parse(&saved).ok()).unwrap_or_default();
    change(&mut index);
    write(INDEX, &index)
}

fn read<T: DeserializeOwned>(name: &str) -> Result<Option<T>> {
    vault::load(name)?.map(|secret| parse(&secret)).transpose()
}

// The parser's own error can quote a cookie.
fn parse<T: DeserializeOwned>(secret: &[u8]) -> Result<T> {
    serde_json::from_slice(secret).ok().context("it is damaged")
}

fn write(name: &str, value: &impl Serialize) -> Result<()> {
    vault::save(name, &serde_json::to_vec(value)?)
}
