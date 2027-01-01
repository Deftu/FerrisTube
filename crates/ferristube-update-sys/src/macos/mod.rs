mod bundle;
mod image;
mod place;
mod swap;
mod tools;

use std::env::current_exe;
use std::path::{Path, PathBuf};
use std::process::Command;

use ferristube_update::{ByHand, Kind, Package, Problem, ProblemKind, Version};

use self::image::check_image;
pub use self::place::Place;
use self::swap::Swap;
use self::tools::{OPEN, run};
use crate::begin::was_refused;
use crate::copy::Copy;
use crate::update::{Finish, Waiting};
use crate::watch::PATIENCE;

// Whether the app replaces itself wherever it may. Otherwise people drag the new one over, as with the first one.
// Apps without a registered developer may not be allowed to change apps, which only shows on a Mac that isn't a test.
// Before this can be true, `waiting` has to compare the kept app with the signed package right before the swap. Its own
// signature names nobody, so anybody who may write beside the app could put another one there.
const REPLACES_ITSELF: bool = false;

pub enum Ready {
    Swap(Swap),
    // The disk image, for people to drag the app out of.
    Image { image: PathBuf, app: PathBuf },
}

pub fn find() -> Option<Copy> {
    let place = match here()? {
        Place::App(app) if !REPLACES_ITSELF || was_refused() => Place::Fixed(app),
        place => place,
    };
    let by_hand = match place {
        Place::App(_) => None,
        Place::Fixed(_) => Some(ByHand::Drag { was_refused: was_refused() }),
        Place::Elsewhere => Some(ByHand::MoveFirst),
    };
    // There are no packages for other processors.
    let can_install = cfg!(target_arch = "aarch64") && !matches!(place, Place::Elsewhere);
    Some(Copy {
        kind: can_install.then_some(Kind::MacArm64),
        system: system().unwrap_or_default(),
        room_to_install: place.room_to_install(),
        by_hand,
        place,
    })
}

fn here() -> Option<Place> {
    Place::find(&current_exe().ok()?)
}

fn system() -> Option<String> {
    let answer = Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok()?;
    Some(String::from_utf8(answer.stdout).ok()?.trim().to_owned())
}

pub fn prepare(place: &Place, package: &Package, file: &Path, version: &Version) -> Result<Ready, Problem> {
    match place {
        Place::App(app) => Swap::prepare(app, package, file, version).map(Ready::Swap),
        Place::Fixed(app) => {
            package.open(file)?;
            check_image(file, version).map_err(Problem::disk)?;
            Ok(Ready::Image { image: file.to_owned(), app: app.clone() })
        }
        Place::Elsewhere => Err(Problem::new(ProblemKind::Disk, "this copy isn't among the applications")),
    }
}

pub fn keep(ready: Ready) {
    match ready {
        Ready::Swap(swap) => swap.keep(),
        Ready::Image { .. } => log::warn!("nobody can drag an app at the next start"),
    }
}

pub fn waiting(_: &Path, settings: &Path, running: &Version) -> Waiting<Ready> {
    if !REPLACES_ITSELF {
        return Waiting::Nothing;
    }
    match here() {
        Some(Place::App(app)) => Swap::waiting(&app, settings, running).map(Ready::Swap),
        _ => Waiting::Nothing,
    }
}

pub fn finish(ready: Ready, finish: Finish<'_>) {
    match ready {
        Ready::Swap(swap) => swap.finish(finish, PATIENCE),
        Ready::Image { image, app } => {
            (finish.let_go)();
            if let Err(error) = run(Command::new(OPEN).arg(&image)) {
                log::error!("showing the new version: {error}");
                // Otherwise the program would only be gone.
                if let Err(error) = run(Command::new(OPEN).arg(app)) {
                    log::error!("opening this version again: {error}");
                }
            }
        }
    }
}
