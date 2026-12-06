// SPDX-License-Identifier: GPL-3.0-or-later
//! The owned image type every function in this crate works on.
//!
//! Frames and templates are both plain RGB, row-major, three bytes a pixel:
//! the matcher compares colour channel by channel and needs nothing else,
//! and keeping one layout means no function has to ask which one it got.

use thiserror::Error;

use crate::resize::{Plane, resize_lanczos};

/// Why a buffer could not become an [`Image`].
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ImageError {
    /// The byte count does not fit the stated size and layout.
    #[error("expected {expected} bytes for a {width}x{height} image, got {got}")]
    WrongLength {
        /// Width that was asked for.
        width: u32,
        /// Height that was asked for.
        height: u32,
        /// Bytes the size and layout need.
        expected: usize,
        /// Bytes that were given.
        got: usize,
    },
}

/// An RGB image, three bytes a pixel, rows top to bottom.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The pixel bytes would drown every assertion message.
        f.debug_struct("Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

fn expected_len(width: u32, height: u32, bpp: usize) -> usize {
    (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(bpp)
}

impl Image {
    /// A `width` x `height` image filled with one colour.
    pub fn filled(width: u32, height: u32, colour: [u8; 3]) -> Image {
        let n = expected_len(width, height, 1);
        let mut rgb = Vec::with_capacity(n * 3);
        for _ in 0..n {
            rgb.extend_from_slice(&colour);
        }
        Image { width, height, rgb }
    }

    /// Wrap RGB bytes, `width * height * 3` of them.
    pub fn from_rgb(width: u32, height: u32, rgb: Vec<u8>) -> Result<Image, ImageError> {
        let expected = expected_len(width, height, 3);
        if rgb.len() != expected {
            return Err(ImageError::WrongLength {
                width,
                height,
                expected,
                got: rgb.len(),
            });
        }
        Ok(Image { width, height, rgb })
    }

    /// Copy RGBA bytes (a screen grab), dropping alpha.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Image, ImageError> {
        Self::from_four(width, height, rgba, [0, 1, 2])
    }

    /// Copy BGRA bytes (what GDI and DXGI hand back), dropping alpha.
    pub fn from_bgra(width: u32, height: u32, bgra: &[u8]) -> Result<Image, ImageError> {
        Self::from_four(width, height, bgra, [2, 1, 0])
    }

    fn from_four(
        width: u32,
        height: u32,
        src: &[u8],
        order: [usize; 3],
    ) -> Result<Image, ImageError> {
        let expected = expected_len(width, height, 4);
        if src.len() != expected {
            return Err(ImageError::WrongLength {
                width,
                height,
                expected,
                got: src.len(),
            });
        }
        let mut rgb = Vec::with_capacity(expected / 4 * 3);
        for px in src.as_chunks::<4>().0 {
            for &i in &order {
                rgb.push(px.get(i).copied().unwrap_or(0));
            }
        }
        Ok(Image { width, height, rgb })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The RGB bytes, row-major.
    pub fn as_rgb(&self) -> &[u8] {
        &self.rgb
    }

    /// The colour at `(x, y)`; `None` outside the image.
    pub fn pixel(&self, x: i64, y: i64) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 3;
        match self.rgb.get(i..i + 3)? {
            [r, g, b] => Some([*r, *g, *b]),
            _ => None,
        }
    }

    /// Set the colour at `(x, y)`; outside the image it does nothing.
    pub fn put_pixel(&mut self, x: i64, y: i64, colour: [u8; 3]) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let i = (y as usize * self.width as usize + x as usize) * 3;
        if let Some(dst) = self.rgb.get_mut(i..i + 3) {
            dst.copy_from_slice(&colour);
        }
    }

    /// Copy `src` onto this image with its top-left at `(x, y)`, clipped.
    pub fn paste(&mut self, src: &Image, x: i64, y: i64) {
        for sy in 0..i64::from(src.height) {
            for sx in 0..i64::from(src.width) {
                if let Some(c) = src.pixel(sx, sy) {
                    self.put_pixel(x + sx, y + sy, c);
                }
            }
        }
    }

    /// The part of the image inside `x, y, w, h`, which must lie within it.
    /// `None` when it does not or when it is empty.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Image> {
        if w == 0 || h == 0 {
            return None;
        }
        if x.checked_add(w)? > self.width || y.checked_add(h)? > self.height {
            return None;
        }
        let stride = self.width as usize * 3;
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for row in y as usize..(y + h) as usize {
            let start = row * stride + x as usize * 3;
            rgb.extend_from_slice(self.rgb.get(start..start + w as usize * 3)?);
        }
        Some(Image {
            width: w,
            height: h,
            rgb,
        })
    }

    /// The image in grey, one byte a pixel, with the luma weights OpenCV's
    /// `COLOR_RGB2GRAY` uses in fixed point, so the grey pass sees the same
    /// numbers the Python matcher saw.
    pub fn to_gray(&self) -> Vec<u8> {
        self.rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|[r, g, b]| {
                let y =
                    u32::from(*r) * 4899 + u32::from(*g) * 9617 + u32::from(*b) * 1868 + (1 << 13);
                (y >> 14).min(255) as u8
            })
            .collect()
    }

    /// This image resampled to `width` x `height` with a Lanczos-3 filter
    /// (Pillow's `LANCZOS`), the filter the OCR path enlarges and shrinks
    /// screenshots with.
    pub fn resize_lanczos(&self, width: u32, height: u32) -> Image {
        let plane = Plane {
            data: &self.rgb,
            w: self.width as usize,
            h: self.height as usize,
            ch: 3,
        };
        Image {
            width,
            height,
            rgb: resize_lanczos(plane, width as usize, height as usize),
        }
    }

    /// The grey image as `f32` in 0..=255, for callers that filter it.
    pub fn to_gray_f32(&self) -> Vec<f32> {
        self.to_gray().into_iter().map(f32::from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_length_buffer_is_refused_not_truncated() {
        assert!(Image::from_rgb(2, 2, vec![0; 11]).is_err());
        assert!(Image::from_rgba(2, 2, &[0; 15]).is_err());
    }

    #[test]
    fn bgra_is_swapped_into_rgb() {
        let img = Image::from_bgra(1, 1, &[1, 2, 3, 255]).unwrap();
        assert_eq!(img.pixel(0, 0), Some([3, 2, 1]));
        let img = Image::from_rgba(1, 1, &[1, 2, 3, 255]).unwrap();
        assert_eq!(img.pixel(0, 0), Some([1, 2, 3]));
    }

    #[test]
    fn crop_outside_the_image_is_none() {
        let img = Image::filled(10, 10, [1, 2, 3]);
        assert!(img.crop(5, 5, 6, 1).is_none());
        assert!(img.crop(0, 0, 0, 1).is_none());
        assert_eq!(img.crop(5, 5, 5, 5).map(|c| c.width()), Some(5));
    }

    #[test]
    fn grey_uses_the_opencv_weights() {
        // (206, 103, 26) is luminance 125 in OpenCV; the flat-template tests
        // lean on that number.
        let img = Image::filled(1, 1, [206, 103, 26]);
        assert_eq!(img.to_gray(), vec![125]);
        assert_eq!(Image::filled(1, 1, [255, 255, 255]).to_gray(), vec![255]);
    }
}
