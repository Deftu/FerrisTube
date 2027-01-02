use std::fs::{create_dir_all, read_to_string, remove_file, write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use url::Url;

use super::entry::{launcher, value};
use super::programs::{ask, browser, browsers, program, start};
use super::sandbox::{self, is_flatpak, lasting};
use super::{folder, start_file};
use crate::unix::Registry as Common;
use crate::{Browser, LINK_FLAG, Programs, SCHEME};

// A second file, beside the one that a package brings. The desktop only offers the app as a browser while it's there.
const OWN: &str = "dev.deftu.FerrisTube.Links.desktop";
const PACKAGED: &str = "dev.deftu.FerrisTube.desktop";
// Which browser had the links before.
const BEFORE: &str = "X-FerrisTube-Before";
const PROGRAM: &str = "X-FerrisTube-Program";

#[derive(Clone, Copy, Debug)]
pub struct Registry;

impl Registry {
    // Whether the app can take links from other programs, as a browser does.
    pub const IS_SUPPORTED: bool = true;
    pub const SYSTEM: Self = Self;

    pub const fn below(_: &'static str) -> Self {
        Self
    }

    // Also makes the app the default for web links, which has no page of its own in most desktops' settings.
    pub fn register(self, program: &Path) -> Result<()> {
        ensure!(!is_flatpak(), "Flatpak apps can't take links from other programs");
        let written = self.write(&lasting(program));
        if written.is_err() {
            let _ = self.unregister();
        }
        written.context("registering for links")
    }

    fn write(self, program: &Path) -> Result<()> {
        let path = program.to_str().context("the program's path isn't text")?;
        ensure!(!path.contains(['\n', '\r']), "the program's path has a line break");
        let before = self.default_id("https").filter(|id| !is_own(id)).or_else(|| self.before()).unwrap_or_default();
        self.write_entry(path, &before)?;
        for scheme in ["http", "https", SCHEME] {
            set_default(OWN, scheme)?;
        }
        Ok(())
    }

    fn write_entry(self, path: &str, before: &str) -> Result<()> {
        let file = own_file()?;
        create_dir_all(file.parent().context("the file has no folder")?)?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=FerrisTube\nIcon=dev.deftu.FerrisTube\nNoDisplay=true\n\
             Comment=Opens YouTube links in FerrisTube, and all other links in your own browser\n\
             Exec={} {LINK_FLAG} %u\nStartupWMClass=dev.deftu.FerrisTube\n\
             MimeType=x-scheme-handler/http;x-scheme-handler/https;x-scheme-handler/{SCHEME};\n\
             {PROGRAM}={path}\n{BEFORE}={before}\n",
            launcher(Path::new(path))?
        );
        if read_to_string(&file).is_ok_and(|written| written == entry) {
            return Ok(());
        }
        write(&file, entry)?;
        announce_change();
        Ok(())
    }

    // Writes the app's entry as this version does. Which browser is the default stays up to the person.
    pub fn renew(self) -> Result<()> {
        let Some(program) = self.registered_program().filter(|program| program.is_file()) else { return Ok(()) };
        let path = program.to_str().context("the program's path isn't text")?;
        self.write_entry(path, &self.before().unwrap_or_default()).context("renewing the app's entry")
    }

    pub fn unregister(self) -> Result<()> {
        let file = own_file()?;
        if file.exists() {
            remove_file(&file).context("removing the app's links")?;
            announce_change();
        }
        Ok(())
    }

    fn registered(self) -> Option<String> {
        read_to_string(own_file().ok()?).ok()
    }

    fn registered_program(self) -> Option<PathBuf> {
        Some(value(&self.registered()?, PROGRAM)?.into())
    }

    fn before(self) -> Option<String> {
        Some(value(&self.registered()?, BEFORE)?.to_owned()).filter(|id| !id.is_empty())
    }

    pub fn is_registered(self, program: &Path) -> bool {
        self.registered_program().is_some_and(|registered| registered == lasting(program))
    }

    // Links go to a program that isn't there any more.
    pub fn is_misplaced(self) -> bool {
        self.registered_program().is_some_and(|program| !program.is_file())
    }

    fn default_id(self, scheme: &str) -> Option<String> {
        let id = ask("xdg-mime", &["query", "default", &format!("x-scheme-handler/{scheme}")]).ok()?;
        Some(id).filter(|id| !id.is_empty())
    }

    pub fn is_default(self, scheme: &str) -> bool {
        self.default_id(scheme).is_some_and(|id| is_own(&id))
    }

    // The one before, if it's FerrisTube.
    pub fn default_browser(self) -> Option<Browser> {
        let id = self.default_id("https")?;
        browser(&if is_own(&id) { self.before()? } else { id })
    }

    pub fn browsers(self) -> Vec<Browser> {
        browsers(is_own)
    }

    // From inside a Flatpak, none of them can be started with a folder.
    pub fn programs(self) -> Programs {
        if is_flatpak() {
            return Programs::default();
        }
        Programs::sort(self.default_browser().map(program), self.browsers().into_iter().map(program))
    }

    // Without a chosen browser that works, any other one takes the link.
    pub fn open(self, link: &Url, chosen: Option<&Browser>) -> Result<()> {
        ensure!(matches!(link.scheme(), "http" | "https"), "not a web link");
        // The desktop's own way is the best one, as long as it doesn't lead back here.
        if is_flatpak() || !self.is_default(link.scheme()) {
            return Common::SYSTEM.open(link, None);
        }
        // An update can have changed how it's started.
        let chosen = chosen.filter(|chosen| !is_own(&chosen.id)).and_then(|chosen| browser(&chosen.id));
        let others = chosen.into_iter().chain(self.default_browser()).chain(self.browsers());
        for browser in others {
            match start(&browser, link) {
                Ok(()) => return Ok(()),
                Err(error) => log::warn!("{} didn't start: {error:#}", browser.name),
            }
        }
        bail!("no browser took the link")
    }

    // There is no page to open. Gives the links to this browser if there is one, or else to FerrisTube.
    pub fn open_settings(self, browser: Option<&Browser>) -> Result<()> {
        let wanted = browser.map_or(OWN, |browser| &browser.id);
        for scheme in ["http", "https"] {
            set_default(wanted, scheme)?;
        }
        // The tool says nothing if another list of the desktop's own counts for more than the one it writes.
        let chosen = self.default_id("https").unwrap_or_default();
        let is_done = if browser.is_some() { !is_own(&chosen) } else { is_own(&chosen) };
        ensure!(is_done, "the desktop kept {chosen}");
        if browser.is_some() { self.unregister() } else { Ok(()) }
    }

    // Starts the program with this argument whenever the user signs in.
    pub fn start_at_sign_in(self, program: &Path, argument: &str) -> Result<()> {
        // In a Flatpak, the file only tells the app itself that the desktop has said yes before.
        if is_flatpak() && !start_file()?.exists() {
            sandbox::start_at_sign_in(argument, true).context("starting at sign-in")?;
        }
        if self.is_start_blocked() {
            return Ok(());
        }
        Common::SYSTEM.start_at_sign_in(&lasting(program), argument)
    }

    pub fn allow_start(self) -> Result<()> {
        if !is_flatpak() && self.is_start_blocked() {
            remove_file(start_file()?).context("allowing the start at sign-in")?;
        }
        Ok(())
    }

    // Leaves the entry of another copy of the program alone.
    pub fn stop_starting(self, program: &Path, argument: &str) -> Result<()> {
        if is_flatpak() && start_file()?.exists() {
            sandbox::start_at_sign_in(argument, false).context("not starting at sign-in")?;
        }
        Common::SYSTEM.stop_starting(&lasting(program), argument)
    }

    // Desktops with a list of such programs switch one off by adding a line to its file.
    pub fn is_start_blocked(self) -> bool {
        let Some(entry) = start_file().ok().and_then(|file| read_to_string(file).ok()) else { return false };
        value(&entry, "Hidden") == Some("true") || value(&entry, "X-GNOME-Autostart-enabled") == Some("false")
    }
}

fn is_own(id: &str) -> bool {
    [OWN, PACKAGED].contains(&id)
}

fn own_file() -> Result<PathBuf> {
    Ok(folder("XDG_DATA_HOME", ".local/share")?.join("applications").join(OWN))
}

fn set_default(id: &str, scheme: &str) -> Result<()> {
    ask("xdg-mime", &["default", id, &format!("x-scheme-handler/{scheme}")]).map(|_| ())
}

// Some desktops only look into the list that this tool makes. Without the tool, they look into the files.
fn announce_change() {
    let Some(folder) = own_file().ok().and_then(|file| Some(file.parent()?.to_owned())) else { return };
    if let Some(folder) = folder.to_str()
        && let Err(error) = ask("update-desktop-database", &[folder])
    {
        log::info!("the list of programs stayed the same: {error:#}");
    }
}
