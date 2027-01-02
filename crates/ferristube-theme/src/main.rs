use std::env::args_os;
use std::error::Error;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use ferristube_package::load;
use ferristube_theme::Theme;

// As large as the largest package, so that `Theme` can say what it thinks of a larger one.
const MOST: u64 = 8 << 20;

fn main() -> ExitCode {
    let arguments: Vec<OsString> = args_os().skip(1).collect();
    let [command, path] = arguments.as_slice() else { return explain() };
    if command != "check" {
        return explain();
    }
    match check(Path::new(path)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn explain() -> ExitCode {
    eprintln!("Use it like this: ferristube-theme check FILE");
    ExitCode::from(2)
}

fn check(path: &Path) -> Result<(), Box<dyn Error>> {
    let data = load(path, MOST).map_err(|error| format!("The file can't be read: {error:#}"))?;
    let theme = Theme::read(&data)?;
    let info = &theme.info;
    let variants = theme.variants().iter().map(|variant| variant.name()).collect::<Vec<_>>().join(", ");
    println!("{} {} by {} can be used.", info.name, info.version, info.author);
    println!("Colours: {variants}");
    for font in theme.fonts() {
        println!("Font: {}, weight {}, {} characters", font.file, font.weight, font.characters);
    }
    Ok(())
}
