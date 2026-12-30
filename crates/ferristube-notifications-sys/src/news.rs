use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

const MOST_SHOWN: usize = 3;
// Many times what one page of YouTube's list has.
const MOST_KNOWN: usize = 200;

// Decides which notifications are new, for each account. YouTube takes all of them for seen once its list was
// loaded, so what the bell shows has to be remembered here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    accounts: BTreeMap<String, Account>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Account {
    // The newest first.
    known: Vec<String>,
    // YouTube's last one. Nothing until the first one, which only says where to start from.
    count: Option<u32>,
    // What the person hasn't seen though YouTube no longer counts it.
    kept: u32,
    // How much of `count` is a part of `kept`. Usually nothing.
    counted_twice: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    pub id: &'a str,
    pub is_read: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct New {
    // To show one by one, as places in the list.
    pub items: Vec<usize>,
    // To only mention after them.
    pub more: usize,
}

impl News {
    // Everything there is now is old.
    pub fn start_over(&mut self) {
        for account in self.accounts.values_mut() {
            account.known.clear();
            account.count = None;
        }
    }

    pub fn retain(&mut self, is_there: impl Fn(&str) -> bool) {
        self.accounts.retain(|who, _| is_there(who));
    }

    // What the bell shows.
    pub fn badge(&self, who: &str, count: u32) -> u32 {
        self.accounts
            .get(who)
            .map_or(count, |account| account.kept.saturating_add(count.saturating_sub(account.counted_twice)))
    }

    // Whether there is something new to show, which takes the list. Without `can_show`, it's old from now on.
    pub fn count(&mut self, who: &str, count: u32, can_show: bool) -> bool {
        let account = self.accounts.entry(who.to_owned()).or_default();
        if can_show && account.count.is_some_and(|last| count > last) {
            return true;
        }
        account.count = Some(count);
        account.counted_twice = account.counted_twice.min(count);
        false
    }

    // `sections` are the start of YouTube's list, with the newest first in each. `count` is what led to it.
    pub fn look(&mut self, who: &str, count: u32, sections: &[Vec<Item>], has_more: bool) -> New {
        let account = self.accounts.entry(who.to_owned()).or_default();
        let last = account.count.unwrap_or(count);
        let rise = count.saturating_sub(last) as usize;
        // Others may have come that weren't to be shown, and nothing says which ones those are.
        let is_exact = !account.known.is_empty() && last == account.counted_twice;

        let (mut fresh, mut sources, mut offset) = (Vec::new(), 0, 0);
        let mut is_whole = !has_more;
        for section in sections {
            // Behind one that is known, all are older. They move up when others are removed.
            let news = section.iter().take_while(|item| !account.known.iter().any(|known| known == item.id));
            let length = news.clone().count();
            is_whole |= length < section.len();
            let before = fresh.len();
            fresh.extend(news.enumerate().filter(|(_, item)| !item.is_read).map(|(index, _)| offset + index));
            sources += usize::from(fresh.len() > before);
            offset += section.len();
        }
        let mut total = if is_whole { fresh.len() } else { fresh.len().max(rise) };
        if !is_exact {
            total = total.min(rise);
            if sources > 1 && fresh.len() > rise {
                fresh.clear();
            }
        }
        fresh.truncate(total.min(MOST_SHOWN));

        let unseen = if is_exact { total as u32 } else { count.saturating_sub(account.counted_twice) };
        account.kept = account.kept.saturating_add(unseen);
        // YouTube starts at zero again. If nothing was new, it may not have.
        let rest = if total > 0 { 0 } else { count };
        (account.count, account.counted_twice) = (Some(rest), rest);
        account.learn(sections.iter().flatten().map(|item| item.id));
        New { more: total - fresh.len(), items: fresh }
    }

    // The person sees the list in the bell. `ids` are the start of it.
    pub fn open<'a>(&mut self, who: &str, ids: impl Iterator<Item = &'a str>) {
        let Some(account) = self.accounts.get_mut(who) else { return };
        account.kept = 0;
        account.counted_twice = 0;
        account.count = Some(0);
        account.learn(ids);
    }
}

impl Account {
    fn learn<'a>(&mut self, ids: impl Iterator<Item = &'a str>) {
        let mut known: Vec<String> = ids.map(str::to_owned).collect();
        let old: Vec<_> = self.known.drain(..).filter(|id| !known.contains(id)).collect();
        known.extend(old);
        known.truncate(MOST_KNOWN);
        self.known = known;
    }
}
