use std::env::var;
use std::path::Path;
use std::process::Command;

use anyhow::Result;

use super::libraries::Library;
use crate::run;

// The name of a "Developer ID Application" certificate in the keychain.
const IDENTITY: &str = "FERRISTUBE_SIGN_AS";
// Apple Silicon only starts programs with a signature. This one has nobody's name in it, so other Macs still ask.
const NOBODY: &str = "-";

// From the inside out, because each signature covers those of what it contains.
pub fn add(app: &Path, libraries: &[Library], entitlements: &Path) -> Result<()> {
    for library in libraries {
        run(sign().arg(&library.to))?;
    }
    run(sign().arg("--entitlements").arg(entitlements).arg(app))?;
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(app))
}

pub fn add_to_image(image: &Path) -> Result<()> {
    if identity() == NOBODY { Ok(()) } else { run(sign().arg(image)) }
}

fn sign() -> Command {
    let identity = identity();
    let mut command = Command::new("codesign");
    command.args(["--force", "--sign", &identity]);
    // Apple only notarises apps with these. Without a name, they would keep the app from loading its own libraries.
    if identity != NOBODY {
        command.args(["--options", "runtime", "--timestamp"]);
    }
    command
}

fn identity() -> String {
    var(IDENTITY).ok().filter(|name| !name.is_empty()).unwrap_or_else(|| NOBODY.into())
}
