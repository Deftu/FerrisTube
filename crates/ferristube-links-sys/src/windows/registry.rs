use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use url::Url;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::HSTRING;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type};

use super::association::{announce_change, default_id, open_page, readable};
use super::command::{program, start};
use super::is_same;
use crate::{Browser, LINK_FLAG, Launch, Programs, SCHEME};

const NAME: &str = "FerrisTube";
const DESCRIPTION: &str = "Opens YouTube links in FerrisTube, and all other links in your own browser.";
// What Windows stores as the user's choice. The names of classes ignore case, so it can't be the scheme's name.
const LINK_CLASS: &str = "FerrisTube.Link";
const EDGE_CLASS: &str = "MSEdge";
const APPS: &str = r"Software\RegisteredApplications";
const CLASSES: &str = r"Software\Classes";
const CLIENTS: &str = r"Software\Clients";
const BROWSERS: &str = r"Software\Clients\StartMenuInternet";
const CHOICES: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations";
const SETTINGS: &str = "ms-settings:defaultapps";
const LONGEST_COMMAND: usize = 4096;

#[derive(Clone, Copy, Debug)]
pub struct Registry {
    // Empty, or a key of the user's that takes the place of the whole registry and ends with a backslash.
    root: &'static str,
}

impl Registry {
    // Whether the app can take links from other programs, as a browser does.
    pub const IS_SUPPORTED: bool = true;
    pub const SYSTEM: Self = Self { root: "" };

    // Never changes anything outside this key, and never opens Windows' settings.
    pub const fn below(root: &'static str) -> Self {
        Self { root }
    }

    fn is_system(self) -> bool {
        self.root.is_empty()
    }

    pub(super) fn path(self, path: &str) -> String {
        format!("{}{path}", self.root)
    }

    // The user's keys come first, as in Windows.
    fn hives(self) -> impl Iterator<Item = (&'static Key, &'static str)> {
        let user = (CURRENT_USER, "registeredAppUser");
        let machine = (LOCAL_MACHINE, "registeredAppMachine");
        [Some(user), self.is_system().then_some(machine)].into_iter().flatten()
    }

    pub fn register(self, program: &Path) -> Result<()> {
        let written = self.write(program);
        if written.is_err() {
            let _ = self.unregister();
        }
        self.announce_change();
        written.context("registering for links")
    }

    fn write(self, program: &Path) -> Result<()> {
        let program = program.to_str().context("the program's path isn't text")?;
        let create = |path: String| CURRENT_USER.create(self.path(&path));
        // Windows takes the number of a resource as a negative one.
        let icon = format!("{program},-1");
        let command = format!("\"{program}\" {LINK_FLAG} \"%1\"");
        for (class, name) in [(LINK_CLASS, "FerrisTube link"), (SCHEME, "URL:FerrisTube link")] {
            let class = create(format!(r"{CLASSES}\{class}"))?;
            class.set_string("", name)?;
            class.set_string("URL Protocol", "")?;
            class.create("DefaultIcon")?.set_string("", &icon)?;
            describe(&class.create("Application")?, &icon)?;
            class.create(r"shell\open\command")?.set_string("", &command)?;
        }
        let browser = create(format!(r"{BROWSERS}\{NAME}"))?;
        browser.set_string("", NAME)?;
        browser.create("DefaultIcon")?.set_string("", &icon)?;
        browser.create(r"shell\open\command")?.set_string("", format!("\"{program}\""))?;
        let capabilities = browser.create("Capabilities")?;
        describe(&capabilities, &icon)?;
        capabilities.create("Startmenu")?.set_string("StartMenuInternet", NAME)?;
        let schemes = capabilities.create("UrlAssociations")?;
        for scheme in ["http", "https"] {
            schemes.set_string(scheme, LINK_CLASS)?;
        }
        // Last, because Windows reads the rest once it finds this.
        create(APPS.to_owned())?.set_string(NAME, format!(r"{BROWSERS}\{NAME}\Capabilities"))?;
        Ok(())
    }

    pub fn unregister(self) -> Result<()> {
        if let Ok(apps) = CURRENT_USER.options().read().write().open(self.path(APPS))
            && apps.get_type(NAME).is_ok()
        {
            apps.remove_value(NAME)?;
        }
        for key in [format!(r"{BROWSERS}\{NAME}"), format!(r"{CLASSES}\{SCHEME}"), format!(r"{CLASSES}\{LINK_CLASS}")] {
            self.remove(&key)?;
        }
        for shared in [BROWSERS, CLIENTS] {
            let is_empty = CURRENT_USER.open(self.path(shared)).is_ok_and(|key| {
                key.keys().is_ok_and(|mut keys| keys.next().is_none())
                    && key.values().is_ok_and(|mut values| values.next().is_none())
            });
            if is_empty {
                self.remove(shared)?;
            }
        }
        self.announce_change();
        Ok(())
    }

    fn remove(self, path: &str) -> Result<()> {
        let path = self.path(path);
        if CURRENT_USER.open(&path).is_ok() {
            CURRENT_USER.remove_tree(&path).with_context(|| format!("removing {path}"))?;
        }
        Ok(())
    }

    fn announce_change(self) {
        if self.is_system() {
            announce_change();
        }
    }

    fn registered_program(self) -> Option<PathBuf> {
        let key = CURRENT_USER.open(self.path(&format!(r"{CLASSES}\{LINK_CLASS}\shell\open\command"))).ok()?;
        let command = key.get_string("").ok()?;
        Some(command.strip_prefix('"')?.split_once('"')?.0.into())
    }

    pub fn is_registered(self, program: &Path) -> bool {
        self.registered_program().is_some_and(|registered| is_same(&registered, program))
    }

    // Links go to a program that isn't there any more.
    pub fn is_misplaced(self) -> bool {
        self.registered_program().is_some_and(|program| !program.is_file())
    }

    fn default_id(self, scheme: &str) -> Option<String> {
        if self.is_system() {
            return default_id(scheme).ok();
        }
        CURRENT_USER.open(self.path(&format!(r"{CHOICES}\{scheme}\UserChoice"))).ok()?.get_string("ProgId").ok()
    }

    pub fn is_default(self, scheme: &str) -> bool {
        self.default_id(scheme).is_some_and(|id| id.eq_ignore_ascii_case(LINK_CLASS))
    }

    // Nothing if it's FerrisTube.
    pub fn default_browser(self) -> Option<Browser> {
        let id = self.default_id("https")?;
        let registered = self.browsers().into_iter().find(|browser| browser.id.eq_ignore_ascii_case(&id));
        registered.or_else(|| self.browser(&id))
    }

    // Edge comes last.
    pub fn browsers(self) -> Vec<Browser> {
        let mut browsers: Vec<Browser> = Vec::new();
        for (app, name, id) in self.apps() {
            if browsers.iter().any(|browser| browser.id.eq_ignore_ascii_case(&id)) {
                continue;
            }
            if let Some(browser) = self.browser(&id) {
                browsers.push(Browser { name: name.unwrap_or(app.name), ..browser });
            }
        }
        browsers.sort_by_key(|browser| (browser.id.starts_with(EDGE_CLASS), browser.name.to_lowercase()));
        browsers
    }

    pub fn programs(self) -> Programs {
        let read = |browser: Browser| {
            let path = program(&browser);
            (browser.name, path)
        };
        Programs::sort(self.default_browser().map(read), self.browsers().into_iter().map(read))
    }

    // Programs for web links, with the name they show and the class of their links.
    fn apps(self) -> impl Iterator<Item = (App, Option<String>, String)> {
        self.hives().flat_map(move |(hive, parameter)| {
            let apps = hive.open(self.path(APPS)).ok();
            let values = apps.as_ref().and_then(|apps| apps.values().ok()).into_iter().flatten();
            let found = values.filter_map(|(name, path)| {
                let capabilities = hive.open(self.path(&String::try_from(path).ok()?)).ok()?;
                let id = capabilities.open("UrlAssociations").ok()?.get_string("https").ok()?;
                let shown = capabilities.get_string("ApplicationName").ok().and_then(readable);
                Some((App { name, parameter }, shown, id))
            });
            found.collect::<Vec<_>>()
        })
    }

    // Nothing if it's gone, or FerrisTube.
    fn browser(self, id: &str) -> Option<Browser> {
        if id.is_empty() || id.eq_ignore_ascii_case(LINK_CLASS) {
            return None;
        }
        self.hives().find_map(|(hive, _)| {
            let class = hive.open(self.path(&format!(r"{CLASSES}\{id}"))).ok()?;
            let app = class.open("Application").ok();
            let app_text = |name| app.as_ref().and_then(|app| app.get_string(name).ok());
            let command = class.open(r"shell\open\command").ok().and_then(|key| command(&key));
            let launch = match command {
                Some(command) => Launch::Command(command),
                None => Launch::App(app_text("AppUserModelID")?),
            };
            let name = app_text("ApplicationName").and_then(readable).unwrap_or_else(|| id.to_owned());
            Some(Browser { id: id.to_owned(), name, launch })
        })
    }

    // Without a chosen browser that works, any other one takes the link.
    pub fn open(self, link: &Url, chosen: Option<&Browser>) -> Result<()> {
        ensure!(matches!(link.scheme(), "http" | "https"), "not a web link");
        let chosen = chosen.filter(|browser| !browser.id.eq_ignore_ascii_case(LINK_CLASS));
        // An update can have moved it.
        let current = chosen.and_then(|chosen| self.browser(&chosen.id));
        if let Some(browser) = current.as_ref().or(chosen) {
            match start(browser, link) {
                Ok(()) => return Ok(()),
                Err(error) => log::warn!("{} didn't start: {error:#}", browser.name),
            }
        }
        for browser in self.browsers() {
            match start(&browser, link) {
                Ok(()) => return Ok(()),
                Err(error) => log::warn!("{} didn't start: {error:#}", browser.name),
            }
        }
        bail!("no browser took the link")
    }

    // At this browser if there is one, or else at FerrisTube. Windows versions that can't go to one program show
    // all of them.
    pub fn open_settings(self, browser: Option<&Browser>) -> Result<()> {
        let app = match browser {
            None => Some(App { name: NAME.to_owned(), parameter: "registeredAppUser" }),
            Some(browser) => self.apps().find(|(_, _, id)| *id == browser.id).map(|(app, ..)| app),
        };
        let page = match app {
            Some(App { name, parameter }) => {
                format!("{SETTINGS}?{parameter}={}", utf8_percent_encode(&name, NON_ALPHANUMERIC))
            }
            None => SETTINGS.to_owned(),
        };
        if !self.is_system() {
            log::info!("would open {page}");
            return Ok(());
        }
        open_page(&page)
    }
}

// How Windows' settings find a registered program.
struct App {
    name: String,
    parameter: &'static str,
}

fn describe(key: &Key, icon: &str) -> Result<()> {
    key.set_string("ApplicationName", NAME)?;
    key.set_string("ApplicationDescription", DESCRIPTION)?;
    key.set_string("ApplicationIcon", icon)?;
    Ok(())
}

fn command(key: &Key) -> Option<String> {
    let text = key.get_string("").ok().filter(|text| !text.is_empty())?;
    if key.get_type("").ok()? != Type::ExpandString {
        return Some(text);
    }
    let mut buffer = [0; LONGEST_COMMAND];
    // SAFETY: the string and the buffer outlive the call.
    let length = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(text), Some(&mut buffer)) } as usize;
    // The length counts the null at the end.
    let expanded = buffer.get(..length.checked_sub(1)?)?;
    Some(String::from_utf16_lossy(expanded))
}
