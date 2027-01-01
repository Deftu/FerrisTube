use std::io::Error as IoError;
use std::path::PathBuf;

use anyhow::{Context as _, Error, Result, ensure};
use ferristube_wasm::{Library, Package, Step};
use gpui::{App, Context, SharedString};

use super::info::saved_as;
use super::{UserExtensionEvent, UserExtensions};
use crate::settings::Settings;

// What a file would do, for the person to agree to.
pub struct Offer {
    pub package: Package,
    pub step: Step,
}

impl UserExtensions {
    // One thing after the other for each extension, because all of them change its files.
    pub(super) fn change(
        &mut self,
        id: &SharedString,
        work: impl FnOnce(&Library) -> Result<()> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<()>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.clone();
        let mut running = None;
        if let Some(extension) = self.find_mut(id) {
            if extension.is_busy {
                return;
            }
            extension.is_busy = true;
            extension.shows.clear(cx);
            running = extension.runs.take();
        }
        let done = self.backend.run_blocking(move || {
            if let Some(runs) = running {
                runs.running.stop();
            }
            work(&library)
        });
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(extension) = this.find_mut(&id) {
                    extension.is_busy = false;
                }
                then(this, done, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn turn(&mut self, id: &SharedString, is_on: bool, cx: &mut Context<Self>) {
        let Some(extension) = self.find_mut(id).filter(|extension| !extension.is_busy) else { return };
        extension.is_on = is_on;
        extension.trouble = None;
        self.pass_additions();
        let (known, switched) = (id.to_string(), id.clone());
        self.change(
            id,
            move |library| library.switch(&known, is_on, None),
            move |this, done, cx| {
                if let Err(error) = done {
                    log::error!("the switch of {switched} isn't saved: {error:#}");
                    let text = "FerrisTube couldn't save that. It counts until you close the app.";
                    cx.emit(UserExtensionEvent::Notice(text.into()));
                }
                if is_on {
                    this.run(&switched, cx);
                }
            },
            cx,
        );
    }

    // With everything it has kept.
    pub fn remove(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let (known, removed) = (id.to_string(), id.clone());
        let saved = saved_as(id);
        self.change(
            id,
            move |library| library.remove(&known),
            move |this, done, cx| {
                if let Err(error) = done {
                    log::error!("{removed} isn't removed: {error:#}");
                    let text = "The extension couldn't be removed. Restart FerrisTube and try again.";
                    cx.emit(UserExtensionEvent::Notice(text.into()));
                    if this.find(&removed).is_some_and(|extension| extension.is_on) {
                        this.run(&removed, cx);
                    }
                    return;
                }
                this.broken.retain(|broken| removed != broken.id);
                this.forget(&removed, cx);
                this.pass_additions();
                let forget = |settings: &mut Settings| {
                    settings.user_extensions.each.remove(removed.as_ref());
                    settings.extensions.remove(&saved);
                };
                Settings::change(forget, cx);
            },
            cx,
        );
    }

    // Reads the file once, and never again: what was checked is what gets installed.
    pub fn check(&self, path: PathBuf) -> impl Future<Output = Result<Offer>> + use<> {
        let (library, engine) = (self.library.clone(), self.engine.clone());
        self.backend.run_blocking(move || {
            let package = Package::open(&path)?;
            let permissions = &package.manifest.permissions;
            ensure!(!permissions.pages, "it needs a newer FerrisTube");
            engine.host().context("extensions can't run on this phone")?.check(&package)?;
            let step = library.step(&package);
            Ok(Offer { package, step })
        })
    }

    // Whether it hears of private videos today, and shouldn't after this one is installed: who agreed to that knew
    // neither the new sites nor the new author.
    pub fn stops_hearing(&self, package: &Package, cx: &App) -> bool {
        let new = &package.manifest;
        let is_same = self.find(&new.id).is_some_and(|old| {
            old.manifest.author == new.author && new.permissions.beyond(&old.manifest.permissions).sites.is_empty()
        });
        !is_same && Self::preference(&new.id, cx).hears_private
    }

    // Only after the person has agreed. An older version runs until then.
    pub fn install(&mut self, package: Package, cx: &mut Context<Self>) {
        let id = SharedString::from(package.manifest.id.clone());
        let name = package.manifest.name.clone();
        let stops_hearing = self.stops_hearing(&package, cx);
        let saved = saved_as(&id);
        let is_known = self.find(&id).is_some() || self.broken.iter().any(|broken| id == broken.id);
        self.change(
            &id.clone(),
            move |library| library.install(package).map(drop),
            move |this, done, cx| {
                if done.is_ok() && !is_known {
                    // Of one with the same id that was here before.
                    Settings::change(|settings| drop(settings.extensions.remove(&saved)), cx);
                }
                if done.is_ok() && stops_hearing {
                    this.prefer(&id, |preference| preference.hears_private = false, cx);
                }
                let library = this.library.clone();
                let known = id.to_string();
                let found = this.backend.run_blocking(move || library.find(&known));
                let text = match &done {
                    Ok(()) => format!("{name} is installed"),
                    Err(error) => {
                        log::error!("{id} isn't installed: {error:#}");
                        format!("{name} couldn't be installed. Check that your phone has room, and try again.")
                    }
                };
                cx.emit(UserExtensionEvent::Notice(text.into()));
                // After a failure, the old version is still whole and goes on.
                cx.spawn(async move |this, cx| {
                    let found = found.await;
                    let _ = this.update(cx, |this, cx| match found {
                        Ok(installed) => this.adopt(&installed, cx),
                        Err(error) if done.is_ok() => log::error!("{id} is gone after its installation: {error:#}"),
                        Err(_) => {}
                    });
                })
                .detach();
            },
            cx,
        );
    }
}

// Why a file can't be installed, in a sentence.
pub fn explain(error: &Error) -> String {
    if error.chain().any(|cause| cause.is::<IoError>()) {
        return "The file can't be opened.".into();
    }
    // What is wrong with the code goes on for lines.
    let mut reason = error.to_string();
    if let Some(first) = reason.get(..1) {
        let first = first.to_uppercase();
        reason.replace_range(..1, &first);
    }
    if !reason.ends_with('.') {
        reason.push('.');
    }
    reason
}
