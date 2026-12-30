use anyhow::{Context, Result, bail};
use ferristube_link::Store;
use serde::{Deserialize, Serialize};
use serde_json::{from_slice, to_vec};

use crate::screen::ScreenId;

const TVS: &str = "linked tvs";
const FORMAT: u32 = 1;

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedTv {
    pub screen: ScreenId,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    format: u32,
    tvs: Vec<SavedTv>,
}

pub fn load(store: &dyn Store) -> Result<Vec<SavedTv>> {
    let Some(saved) = store.load(TVS)? else { return Ok(Vec::new()) };
    let saved: Saved = from_slice(&saved).context("the list of linked TVs is damaged")?;
    if saved.format != FORMAT {
        bail!("the list of linked TVs is from another version");
    }
    Ok(saved.tvs)
}

pub fn save(store: &dyn Store, tvs: Vec<SavedTv>) -> Result<()> {
    if tvs.is_empty() {
        return store.delete(TVS);
    }
    store.save(TVS, &to_vec(&Saved { format: FORMAT, tvs })?)
}
