use std::env::temp_dir;
use std::fs::{create_dir_all, read_dir, remove_dir};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, id};
use std::thread::sleep;
use std::time::Duration;

use ferristube_update::Version;

use super::bundle::{check, check_links};
use super::tools::{HDIUTIL, run};

const APP: &str = "FerrisTube.app";
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_millis(300);

// A disk image that is open, where nobody sees it. It closes again by itself.
pub struct Image {
    at: PathBuf,
}

impl Image {
    pub fn open(file: &Path, at: PathBuf) -> Result<Self> {
        create_dir_all(&at)?;
        run(Command::new(HDIUTIL)
            .args(["attach", "-nobrowse", "-noautoopen", "-readonly", "-mountpoint"])
            .arg(&at)
            .arg(file))?;
        Ok(Self { at })
    }

    // The app in it, if there's nothing else but the link that people drag it onto.
    pub fn app(&self) -> Result<PathBuf> {
        for entry in read_dir(&self.at)? {
            let entry = entry?;
            let (name, kind) = (entry.file_name(), entry.file_type()?);
            let name = name.to_string_lossy();
            let belongs = match &*name {
                APP => kind.is_dir(),
                "Applications" => entry.path().read_link().is_ok_and(|target| target == Path::new("/Applications")),
                // What the Finder and the file system keep for themselves.
                _ => name.starts_with('.'),
            };
            if !belongs {
                return Err(Error::other(format!("{name} doesn't belong into the disk image")));
            }
        }
        let app = self.at.join(APP);
        check_links(&app)?;
        Ok(app)
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        close(&self.at);
    }
}

// Spotlight and virus scanners can hold it for a moment.
pub fn close(at: &Path) {
    for attempt in 1..=TRIES {
        let mut command = Command::new(HDIUTIL);
        command.arg("detach").arg(at);
        if attempt == TRIES {
            command.arg("-force");
        }
        match run(&mut command) {
            Ok(()) => break,
            Err(error) if attempt == TRIES => log::warn!("closing a disk image: {error}"),
            Err(_) => sleep(PAUSE),
        }
    }
    // Only if it's empty, so never something in the image.
    let _ = remove_dir(at);
}

// For an image that people open themselves.
pub fn check_image(file: &Path, version: &Version) -> Result<()> {
    let image = Image::open(file, temp_dir().join(format!("ferristube-update-{}", id())))?;
    check(&image.app()?, version)
}
