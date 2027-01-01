use std::fs::{File, read_dir};
use std::io::{BufWriter, Write, copy};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::Folders;

// The app looks for this file to know that it's portable.
const MARKER: &str = "portable.txt";
// Tells the app that it came from here, and so may look for new versions.
const PACKAGE: (&str, &str) = ("package", "zip");

pub fn build(folders: &Folders, name: &str) -> Result<PathBuf> {
    let path = folders.output.join(format!("{name}.zip"));
    let file = File::create(&path).with_context(|| format!("creating {}", path.display()))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    add_folder(&mut zip, &folders.contents, "FerrisTube")?;
    add_file(&mut zip, &folders.assets.join(MARKER), &format!("FerrisTube/{MARKER}"))?;
    zip.start_file(format!("FerrisTube/{}", PACKAGE.0), SimpleFileOptions::default())?;
    zip.write_all(PACKAGE.1.as_bytes())?;
    zip.finish()?.flush()?;
    Ok(path)
}

fn add_folder(zip: &mut ZipWriter<BufWriter<File>>, folder: &Path, name: &str) -> Result<()> {
    for entry in read_dir(folder)? {
        let path = entry?.path();
        let name = format!("{name}/{}", path.file_name().unwrap_or_default().to_string_lossy());
        if path.is_dir() {
            add_folder(zip, &path, &name)?;
        } else {
            add_file(zip, &path, &name)?;
        }
    }
    Ok(())
}

fn add_file(zip: &mut ZipWriter<BufWriter<File>>, path: &Path, name: &str) -> Result<()> {
    zip.start_file(name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated))?;
    let mut file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
    copy(&mut file, zip)?;
    Ok(())
}
