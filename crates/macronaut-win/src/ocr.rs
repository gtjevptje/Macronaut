// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows OCR (`Windows.Media.Ocr`) as a `macronaut_vision::OcrEngine`.
//!
//! Only the recognition is here. Cropping, fitting to the engine's size
//! limit, the zoomed second read and every matching rule are in
//! `macronaut-vision`, which calls [`WinOcr::recognise`] with an image.

use macronaut_vision::{Image, Line, OcrEngine, OcrError, Rect, Word};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine as WinRtOcr;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::HSTRING;

/// The longest side when the engine does not say (its documented limit).
pub const FALLBACK_MAX_DIMENSION: u32 = 10_000;

/// The message shown when no recogniser can be made.
pub const NO_LANGUAGE: &str = "No Windows OCR language pack found. Install the language pack for your display language (Settings > Time & language > Language), or English (United States).";

/// The Windows text recogniser, in the user's language when Windows has a
/// recogniser for it, otherwise US English.
pub struct WinOcr {
    engine: WinRtOcr,
    max_dimension: u32,
}

impl WinOcr {
    /// Make the recogniser. Fails when no OCR language is installed.
    pub fn new() -> Result<WinOcr, OcrError> {
        // WinRT needs the thread in an apartment. Already being in one (of
        // either kind) is fine, so the result is not checked.
        // SAFETY: RoInitialize has no preconditions beyond being called on
        // the thread that will use WinRT.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let engine = WinRtOcr::TryCreateFromUserProfileLanguages()
            .ok()
            .or_else(|| {
                let lang = Language::CreateLanguage(&HSTRING::from("en-US")).ok()?;
                WinRtOcr::TryCreateFromLanguage(&lang).ok()
            })
            .ok_or_else(|| OcrError::Unavailable(NO_LANGUAGE.into()))?;
        let max_dimension = WinRtOcr::MaxImageDimension()
            .ok()
            .filter(|d| *d > 0)
            .unwrap_or(FALLBACK_MAX_DIMENSION);
        Ok(WinOcr {
            engine,
            max_dimension,
        })
    }

    /// Whether text recognition works on this machine.
    pub fn available() -> bool {
        WinOcr::new().is_ok()
    }

    /// The BCP-47 tag of the language it reads (`en-US`).
    pub fn language(&self) -> String {
        self.engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|t| t.to_string_lossy())
            .unwrap_or_default()
    }

    fn recognise_bgra(
        &self,
        width: u32,
        height: u32,
        bgra: &[u8],
    ) -> windows::core::Result<Vec<Line>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(bgra)?;
        let buffer = writer.DetachBuffer()?;
        let w = i32::try_from(width).unwrap_or(i32::MAX);
        let h = i32::try_from(height).unwrap_or(i32::MAX);
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, w, h)?;
        let result = self.engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push(Word {
                    text: word.Text()?.to_string_lossy(),
                    rect: rect_of(r.X, r.Y, r.Width, r.Height),
                    score: 1.0,
                });
            }
            let Some(rect) = union(&words) else { continue };
            lines.push(Line {
                text: line.Text()?.to_string_lossy(),
                rect,
                // Windows OCR reports no confidence; 1.0 leaves the
                // min-score gate to the fuzzy matching.
                score: 1.0,
                words,
            });
        }
        Ok(lines)
    }
}

/// A float box as whole pixels.
pub fn rect_of(x: f32, y: f32, w: f32, h: f32) -> Rect {
    let r = |v: f32| v.round() as i32;
    Rect {
        left: r(x),
        top: r(y),
        width: r(w).max(1),
        height: r(h).max(1),
    }
}

/// The box around every word; `None` for a line without words.
pub fn union(words: &[Word]) -> Option<Rect> {
    let first = words.first()?.rect;
    let (mut l, mut t) = (first.left, first.top);
    let (mut r, mut b) = (first.left + first.width, first.top + first.height);
    for w in words {
        l = l.min(w.rect.left);
        t = t.min(w.rect.top);
        r = r.max(w.rect.left + w.rect.width);
        b = b.max(w.rect.top + w.rect.height);
    }
    Some(Rect {
        left: l,
        top: t,
        width: r - l,
        height: b - t,
    })
}

/// RGB to the BGRA the engine takes.
pub fn rgb_to_bgra(rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
    for &[r, g, b] in rgb.as_chunks::<3>().0 {
        out.extend_from_slice(&[b, g, r, 255]);
    }
    out
}

impl OcrEngine for WinOcr {
    fn recognise(&self, image: &Image) -> Result<Vec<Line>, OcrError> {
        if image.width() == 0 || image.height() == 0 {
            return Ok(Vec::new());
        }
        let bgra = rgb_to_bgra(image.as_rgb());
        self.recognise_bgra(image.width(), image.height(), &bgra)
            .map_err(|e| OcrError::Failed(e.message()))
    }

    fn max_dimension(&self) -> u32 {
        self.max_dimension
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_and_boxes() {
        assert_eq!(
            rgb_to_bgra(&[1, 2, 3, 4, 5, 6]),
            vec![3, 2, 1, 255, 6, 5, 4, 255]
        );
        assert_eq!(
            rect_of(10.4, 20.6, 0.2, 5.0),
            Rect {
                left: 10,
                top: 21,
                width: 1,
                height: 5
            }
        );
        let w = |l, t, wi, h| Word {
            text: String::new(),
            rect: Rect {
                left: l,
                top: t,
                width: wi,
                height: h,
            },
            score: 1.0,
        };
        assert_eq!(
            union(&[w(10, 5, 20, 10), w(40, 3, 10, 14)]),
            Some(Rect {
                left: 10,
                top: 3,
                width: 40,
                height: 14
            })
        );
        assert_eq!(union(&[]), None);
    }
}
