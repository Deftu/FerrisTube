use std::env::consts::EXE_SUFFIX;
use std::env::{args, var_os};
use std::ffi::OsString;
use std::fs::{File, OpenOptions, create_dir_all, read_dir, remove_dir_all, write};
use std::io::copy;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::description::write_description;
use crate::drawing::{draw, read_drawing};
use crate::{Folders, VERSION, run};

const TARGET: &str = "aarch64-linux-android";
const LIBRARY: &str = "libferristube_mobile.so";
// The oldest Android that the app runs on, as in its manifest.
const API: &str = "29";
const JAVA: [&str; 2] = ["vendor/gpui_platform_android/java", "crates/ferristube-android-sys/java"];
// Newer phones load memory in pages of this many KiB, and only take libraries that fit them.
const PAGE: &str = "16";

// The sides of an icon's layers, which are 108 units on every screen.
const LAYERS: [(&str, u32); 5] = [("mdpi", 108), ("hdpi", 162), ("xhdpi", 216), ("xxhdpi", 324), ("xxxhdpi", 432)];
// What stays free on each side, so that a round icon still has all of the television.
const MARGIN: f32 = 0.213;

const KEYSTORE: &str = "FERRISTUBE_KEYSTORE";
const PASSWORD: &str = "FERRISTUBE_KEYSTORE_PASSWORD";
const TEST_PASSWORD: &str = "android";

// Works on every computer that has Android's tools. The argument `android` asks for it.
pub fn is_wanted() -> bool {
    args().nth(1).as_deref() == Some("android")
}

pub fn build(folders: &Folders) -> Result<PathBuf> {
    let tools = Tools::find()?;
    let work = folders.build.join("android");
    if work.exists() {
        remove_dir_all(&work).context("emptying the last package")?;
    }
    create_dir_all(&work)?;
    create_dir_all(&folders.output)?;
    let library = build_library(folders, &tools, &work)?;
    let classes = build_classes(folders, &tools, &work)?;
    let plain = link_resources(folders, &tools, &work)?;
    add_files(folders, &tools, &plain, &library, &classes, &work)?;
    let aligned = work.join("aligned.apk");
    run(Command::new(tools.build_tool("zipalign")).args(["-P", PAGE, "-f", "4"]).arg(&plain).arg(&aligned))?;
    let package = folders.output.join(format!("FerrisTube-{VERSION}-android-arm64.apk"));
    sign(folders, &tools, &aligned, &package)?;
    write_description(&package, "android-arm64", Some(API))?;
    Ok(package)
}

struct Tools {
    build_tools: PathBuf,
    // The classes of the newest Android, which the app's own are compiled against.
    platform: PathBuf,
    compilers: PathBuf,
    sysroot: PathBuf,
    // Of the compiler itself, which bindgen doesn't find alone.
    headers: PathBuf,
    java: PathBuf,
    ffmpeg: PathBuf,
}

fn folder(variable: &str, what: &str) -> Result<PathBuf> {
    let path = var_os(variable).map(PathBuf::from).with_context(|| format!("{variable} has to name {what}"))?;
    ensure!(path.is_dir(), "{variable} names {}, which isn't there", path.display());
    Ok(path)
}

// By the numbers in its name.
fn newest(folder: &Path) -> Result<PathBuf> {
    let number = |path: &PathBuf| -> Vec<u32> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        name.split(|letter: char| !letter.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
    };
    let entries = read_dir(folder).with_context(|| format!("looking into {}", folder.display()))?;
    let paths = entries.map(|entry| Ok(entry?.path())).collect::<Result<Vec<_>>>()?;
    let newest = paths.into_iter().filter(|path| path.is_dir()).max_by_key(number);
    newest.with_context(|| format!("{} is empty", folder.display()))
}

impl Tools {
    fn find() -> Result<Self> {
        let sdk = folder("ANDROID_HOME", "the folder of Android's SDK")?;
        let ndk = match var_os("ANDROID_NDK_HOME") {
            Some(ndk) => ndk.into(),
            None => newest(&sdk.join("ndk"))?,
        };
        // There is one for the kind of computer that the NDK is made for.
        let compiler = newest(&ndk.join("toolchains/llvm/prebuilt")).context("this NDK has no compiler")?;
        Ok(Self {
            build_tools: newest(&sdk.join("build-tools"))?,
            platform: newest(&sdk.join("platforms"))?.join("android.jar"),
            compilers: compiler.join("bin"),
            sysroot: compiler.join("sysroot"),
            headers: newest(&compiler.join("lib/clang"))?.join("include"),
            java: folder("JAVA_HOME", "the folder of a JDK")?.join("bin"),
            ffmpeg: folder("FFMPEG_DIR", "what crates/ferristube-build-sys/android/ffmpeg.sh has built")?,
        })
    }

    fn build_tool(&self, name: &str) -> PathBuf {
        self.build_tools.join(format!("{name}{EXE_SUFFIX}"))
    }

    // Those that are written in Java.
    fn script(&self, name: &str) -> PathBuf {
        self.build_tools.join(format!("{name}{}", if cfg!(windows) { ".bat" } else { "" }))
    }

    fn java_tool(&self, name: &str) -> PathBuf {
        self.java.join(format!("{name}{EXE_SUFFIX}"))
    }

    fn compiler(&self, language: &str) -> PathBuf {
        let ending = if cfg!(windows) { ".cmd" } else { "" };
        self.compilers.join(format!("{TARGET}{API}-{language}{ending}"))
    }
}

fn build_library(folders: &Folders, tools: &Tools, work: &Path) -> Result<PathBuf> {
    let flags = format!(
        "-Clink-arg=-Wl,-z,max-page-size=16384 -Lnative={}",
        tools.ffmpeg.join("lib").to_str().context("FFmpeg's folder has an odd name")?
    );
    // Without its own headers, which a libclang from elsewhere may have: a second stdint.h hides the types of Android's.
    let headers = format!(
        "--target={TARGET}{API} --sysroot={} -nobuiltininc -isystem {}",
        slashes(&tools.sysroot),
        slashes(&tools.headers)
    );
    let cargo = var_os("CARGO").unwrap_or_else(|| "cargo".into());
    run(Command::new(cargo)
        .current_dir(&folders.repository)
        .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", tools.compiler("clang"))
        .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS", flags)
        .env("CC_aarch64_linux_android", tools.compiler("clang"))
        .env("CXX_aarch64_linux_android", tools.compiler("clang++"))
        .env("AR_aarch64_linux_android", tools.compilers.join(format!("llvm-ar{EXE_SUFFIX}")))
        .env("BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android", headers)
        .args(["build", "--release", "--locked", "--package", "ferristube-mobile", "--target", TARGET, "--target-dir"])
        .arg(&folders.build))?;
    let built = folders.build.join(TARGET).join("release").join(LIBRARY);
    let library = work.join(LIBRARY);
    let strip = tools.compilers.join(format!("llvm-strip{EXE_SUFFIX}"));
    run(Command::new(strip).arg("--strip-unneeded").arg("-o").arg(&library).arg(built))?;
    Ok(library)
}

// Clang takes them on every system, and an argument with backslashes would lose them on the way.
fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn build_classes(folders: &Folders, tools: &Tools, work: &Path) -> Result<PathBuf> {
    let mut sources = Vec::new();
    for folder in JAVA {
        find_files(&folders.repository.join(folder), "java", &mut sources)?;
    }
    let (classes, archive) = (work.join("classes"), work.join("classes.jar"));
    create_dir_all(&classes)?;
    run(Command::new(tools.java_tool("javac"))
        .args(["--release", "11", "-Xlint:-options", "-classpath"])
        .arg(&tools.platform)
        .arg("-d")
        .arg(&classes)
        .args(sources))?;
    // Not every JDK comes with `jar`.
    let mut zip = ZipWriter::new(File::create(&archive)?);
    let mut compiled = Vec::new();
    find_files(&classes, "class", &mut compiled)?;
    for path in &compiled {
        let name = slashes(path.strip_prefix(&classes)?);
        add_file(&mut zip, path, &name, CompressionMethod::Stored)?;
    }
    zip.finish()?;
    run(Command::new(tools.script("d8"))
        .args(["--release", "--min-api", API, "--lib"])
        .arg(&tools.platform)
        .arg("--output")
        .arg(work)
        .arg(archive))?;
    Ok(work.join("classes.dex"))
}

fn find_files(folder: &Path, ending: &str, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in read_dir(folder).with_context(|| format!("looking into {}", folder.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            find_files(&path, ending, files)?;
        } else if path.extension().is_some_and(|extension| extension == ending) {
            files.push(path);
        }
    }
    Ok(())
}

// The other icons are drawings in the app's resources. This one is made of pictures, from the same file as on a computer.
fn draw_television(folders: &Folders, to: &Path) -> Result<()> {
    let drawing = read_drawing(&folders.repository.join("apps/desktop/assets/classic-tv.svg"))?;
    for (density, side) in LAYERS {
        let folder = to.join(format!("drawable-{density}"));
        create_dir_all(&folder)?;
        write(folder.join("classic_tv.png"), draw(&drawing, side, MARGIN, None)?)?;
    }
    Ok(())
}

fn link_resources(folders: &Folders, tools: &Tools, work: &Path) -> Result<PathBuf> {
    let app = folders.repository.join("apps/mobile/android");
    let (compiled, package) = (work.join("resources.zip"), work.join("plain.apk"));
    let packer = tools.build_tool("aapt2");
    let (drawn, pictures) = (work.join("drawn"), work.join("pictures.zip"));
    draw_television(folders, &drawn)?;
    run(Command::new(&packer).arg("compile").arg("--dir").arg(app.join("res")).arg("-o").arg(&compiled))?;
    run(Command::new(&packer).arg("compile").arg("--dir").arg(drawn).arg("-o").arg(&pictures))?;
    run(Command::new(packer)
        .arg("link")
        .arg("-I")
        .arg(&tools.platform)
        .arg("--manifest")
        .arg(app.join("AndroidManifest.xml"))
        .args(["--version-name", VERSION, "--version-code", &version_code()?])
        .arg("-o")
        .arg(&package)
        .args([compiled, pictures]))?;
    Ok(package)
}

// Android only replaces an app with one of the same or a higher number.
fn version_code() -> Result<String> {
    let parts = VERSION.split(['.', '-', '+']).take(3).map(str::parse::<u32>);
    let code = parts.collect::<Result<Vec<_>, _>>().context("reading the version")?;
    Ok(code.into_iter().fold(0, |code, part| code * 1000 + part).max(1).to_string())
}

fn add_files(
    folders: &Folders,
    tools: &Tools,
    package: &Path,
    library: &Path,
    classes: &Path,
    work: &Path,
) -> Result<()> {
    let file = OpenOptions::new().read(true).write(true).open(package)?;
    let mut zip = ZipWriter::new_append(file).context("opening the package")?;
    add_file(&mut zip, classes, "classes.dex", CompressionMethod::Deflated)?;
    // Android reads the library right out of the package, so it can't be compressed.
    add_file(&mut zip, library, &format!("lib/arm64-v8a/{LIBRARY}"), CompressionMethod::Stored)?;
    for name in ["LICENSE", "THIRD-PARTY.md"] {
        let path = folders.repository.join(name);
        add_file(&mut zip, &path, &format!("assets/licenses/{name}"), CompressionMethod::Deflated)?;
    }
    for entry in read_dir(folders.repository.join("licenses"))? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        add_file(&mut zip, &path, &format!("assets/licenses/{name}"), CompressionMethod::Deflated)?;
    }
    for name in ["ffmpeg.txt", "dav1d.txt"] {
        let path = tools.ffmpeg.join("licenses").join(name);
        add_file(&mut zip, &path, &format!("assets/licenses/{name}"), CompressionMethod::Deflated)?;
    }
    let crates = work.join("rust-crates.html");
    run(Command::new("cargo")
        .args(["about", "generate", "--locked", "--config"])
        .arg(folders.assets.join("android/about.toml"))
        .arg("--manifest-path")
        .arg(folders.repository.join("apps/mobile/Cargo.toml"))
        .arg("--output-file")
        .arg(&crates)
        .arg(folders.assets.join("rust-crates.hbs")))
    .context("collecting the crates' licences, which needs `cargo install cargo-about`")?;
    add_file(&mut zip, &crates, "assets/licenses/rust-crates.html", CompressionMethod::Deflated)?;
    zip.finish()?;
    Ok(())
}

fn add_file(zip: &mut ZipWriter<File>, path: &Path, name: &str, method: CompressionMethod) -> Result<()> {
    zip.start_file(name, SimpleFileOptions::default().compression_method(method))?;
    let mut file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
    copy(&mut file, zip)?;
    Ok(())
}

// With the key that was named, or one for tests. Android only updates an app with a package that has the same one.
fn sign(folders: &Folders, tools: &Tools, from: &Path, to: &Path) -> Result<()> {
    let (keystore, password) = match var_os(KEYSTORE) {
        Some(keystore) => {
            let password =
                var_os(PASSWORD).with_context(|| format!("{PASSWORD} has to be set along with {KEYSTORE}"))?;
            (PathBuf::from(keystore), password)
        }
        None => (test_key(folders, tools)?, OsString::from(TEST_PASSWORD)),
    };
    run(Command::new(tools.script("apksigner"))
        // Other programs can read arguments, but not this.
        .env(PASSWORD, password)
        .arg("sign")
        .arg("--ks")
        .arg(keystore)
        .args(["--ks-pass", &format!("env:{PASSWORD}"), "--v4-signing-enabled", "false", "--out"])
        .arg(to)
        .arg(from))?;
    run(Command::new(tools.script("apksigner")).args(["verify", "--min-sdk-version", API]).arg(to))
}

fn test_key(folders: &Folders, tools: &Tools) -> Result<PathBuf> {
    let keystore = folders.build.join("android-test.keystore");
    if !keystore.exists() {
        println!("signing with a key for tests, as {KEYSTORE} isn't set");
        run(Command::new(tools.java_tool("keytool"))
            .args(["-genkeypair", "-alias", "test", "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000"])
            .args(["-dname", "CN=Test", "-storepass", TEST_PASSWORD, "-keypass", TEST_PASSWORD, "-keystore"])
            .arg(&keystore))?;
    }
    Ok(keystore)
}
