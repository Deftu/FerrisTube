use anyhow::Result;
use tray_icon::Icon;

use crate::TrayIcon;

#[cfg(windows)]
pub fn icon(icon: TrayIcon) -> Result<Icon> {
    Ok(Icon::from_resource(icon.number, None)?)
}

#[cfg(target_os = "macos")]
pub fn icon(icon: TrayIcon) -> Result<Icon> {
    use std::io::Cursor;

    use anyhow::{Context, ensure};
    use png::{ColorType, Decoder, Transformations};

    let mut decoder = Decoder::new(Cursor::new(icon.picture));
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
    let mut picture = decoder.read_info().context("reading the icon")?;
    let mut samples = vec![0; picture.output_buffer_size().context("the icon is too large")?];
    let info = picture.next_frame(&mut samples).context("reading the icon")?;
    ensure!(info.color_type == ColorType::Rgba, "the icon has no colors");
    samples.truncate(info.buffer_size());
    Ok(Icon::from_rgba(samples, info.width, info.height)?)
}
