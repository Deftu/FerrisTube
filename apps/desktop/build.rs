use anyhow::Result;
use ferristube_build_sys::{describe_app, put_ffmpeg_beside_app};

fn main() -> Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    describe_app("FerrisTube", &["assets/logo.ico", "assets/youtube.ico", "assets/classic-tv.ico"])?;
    put_ffmpeg_beside_app()
}
