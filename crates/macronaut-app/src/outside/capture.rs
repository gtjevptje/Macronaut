// SPDX-License-Identifier: GPL-3.0-or-later
//! Saving a captured region: the file name 2.3.7 gives it and the PNG cut
//! from the frozen screenshot. Only called with a data folder, so a test
//! or screenshot run never writes one.

use super::geometry::{Desk, in_picture};
use macronaut_shell::clock::NaiveLocal;
use std::path::{Path, PathBuf};

/// Why a capture was not saved.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    /// The region is not on the screenshot.
    #[error("the region is off the screen")]
    OffScreen,
    /// The screenshot's bytes do not match its size.
    #[error("the screenshot is damaged")]
    Damaged,
    /// The folder or file could not be written.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The PNG could not be encoded.
    #[error("{0}")]
    Png(#[from] image::ImageError),
}

/// `capture_<YYYYMMDD>_<HHMMSS>_<5 digits>.png`, the digits being the first
/// five of the microseconds, as 2.3.7 cut them.
pub fn file_name(t: NaiveLocal) -> String {
    format!(
        "capture_{:04}{:02}{:02}_{:02}{:02}{:02}_{:05}.png",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.microsecond() / 10
    )
}

/// The RGBA bytes of region `r` (desktop pixels) cut from a screenshot of
/// `desk`, with their size.
pub fn crop(rgba: &[u8], desk: Desk, r: [i32; 4]) -> Result<(u32, u32, Vec<u8>), CaptureError> {
    if rgba.len() != desk.w as usize * desk.h as usize * 4 {
        return Err(CaptureError::Damaged);
    }
    let [x, y, w, h] = in_picture(desk, r).ok_or(CaptureError::OffScreen)?;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y..y + h {
        let start = (row as usize * desk.w as usize + x as usize) * 4;
        out.extend_from_slice(&rgba[start..start + w as usize * 4]);
    }
    Ok((w, h, out))
}

/// Writes RGBA bytes as a PNG at `path`, making its folder.
pub fn write_png(path: &Path, w: u32, h: u32, rgba: Vec<u8>) -> Result<(), CaptureError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or(CaptureError::Damaged)?;
    img.save_with_format(path, image::ImageFormat::Png)?;
    Ok(())
}

/// Cuts `r` from the screenshot and saves it in `dir` under a fresh
/// capture name; the path written.
pub fn save(
    dir: &Path,
    now: NaiveLocal,
    rgba: &[u8],
    desk: Desk,
    r: [i32; 4],
) -> Result<PathBuf, CaptureError> {
    let (w, h, px) = crop(rgba, desk, r)?;
    let path = dir.join(file_name(now));
    write_png(&path, w, h, px)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_shell::clock::naive_at;

    #[test]
    fn a_capture_is_named_like_2_3_7() {
        // 2026-12-06 14:03:09.123456 UTC; naive_at reads local time, so
        // only the shape and the cut microseconds are checked.
        let t = naive_at(1_796_565_789.123_456);
        let name = file_name(t);
        assert!(name.starts_with("capture_2026120"), "{name}");
        assert_eq!(name.len(), "capture_20261206_140309_12345.png".len());
        let digits = &name[24..29];
        assert_eq!(digits, format!("{:05}", t.microsecond() / 10));
        assert!(name.ends_with(".png"));
    }

    fn desk() -> Desk {
        Desk {
            x: -2,
            y: 0,
            w: 4,
            h: 2,
        }
    }

    #[test]
    fn a_crop_takes_the_right_pixels_left_of_the_main_monitor() {
        // Pixel value = its picture column, in every channel.
        let rgba: Vec<u8> = (0..8).flat_map(|i| [i % 4; 4]).collect();
        let (w, h, px) = crop(&rgba, desk(), [-1, 0, 2, 2]).unwrap_or_default();
        assert_eq!((w, h), (2, 2));
        assert_eq!(px, [1, 1, 1, 1, 2, 2, 2, 2, 1, 1, 1, 1, 2, 2, 2, 2]);
        assert!(matches!(
            crop(&rgba, desk(), [10, 0, 2, 2]),
            Err(CaptureError::OffScreen)
        ));
        assert!(matches!(
            crop(&rgba[..4], desk(), [0, 0, 1, 1]),
            Err(CaptureError::Damaged)
        ));
    }

    #[test]
    fn a_capture_is_a_png_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("macronaut-capture-{}", std::process::id()));
        let rgba = vec![200u8; 4 * 2 * 4];
        let path = save(&dir, naive_at(0.0), &rgba, desk(), [-2, 0, 3, 2]);
        let path = path.unwrap_or_default();
        let back = image::open(&path).map(|i| (i.width(), i.height()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.ok(), Some((3, 2)));
    }
}
