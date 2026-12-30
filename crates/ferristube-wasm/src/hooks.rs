use std::mem::discriminant;

use futures::future::join_all;

use crate::bindings::types::{Change, Decision, ItemChange, PageItem, Place, Upcoming};
use crate::running::Running;

// Asks all of them at once. The first one that wants something else than playing it wins.
pub async fn before_play(extensions: &[&Running], upcoming: &Upcoming) -> Decision {
    let answers = join_all(extensions.iter().map(|extension| extension.before_play(upcoming.clone()))).await;
    answers.into_iter().find(|decision| *decision != Decision::default()).unwrap_or_default()
}

// Asks all of them at once. Where they disagree, the first one wins, and nothing brings back what one hides.
pub async fn look_at(extensions: &[&Running], place: Place, items: &[PageItem]) -> Vec<ItemChange> {
    let answers = join_all(extensions.iter().map(|extension| extension.look_at(place, items.to_vec()))).await;
    let mut changes: Vec<_> = answers.into_iter().flatten().collect();
    // Keeps the order of the extensions within an item, but puts hiding first.
    changes.sort_by_key(|change| (change.item, !matches!(change.change, Change::Hide)));
    let mut kept: Vec<ItemChange> = Vec::with_capacity(changes.len());
    for change in changes {
        let mut others = kept.iter().rev().take_while(|other| other.item == change.item);
        let is_settled = others.any(|other| {
            matches!(other.change, Change::Hide) || discriminant(&other.change) == discriminant(&change.change)
        });
        if !is_settled {
            kept.push(change);
        }
    }
    kept
}
