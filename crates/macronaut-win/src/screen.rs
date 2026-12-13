// SPDX-License-Identifier: GPL-3.0-or-later
//! The engine's `Screen` on Windows: GDI capture, the template matcher and
//! the text matcher of `macronaut-vision`, and Windows OCR.

use std::path::Path;

use macronaut_core::script::{ImageTarget, TextTarget};
use macronaut_engine::{Found, FoundText, Frame, PhysRegion, Screen, ScreenError};
use macronaut_vision::{Image, TemplateCache};

use crate::capture;
use crate::ocr::WinOcr;

/// The real screen. Templates are decoded once per version of their file;
/// the OCR engine is made on first use, since most scripts never read text.
#[derive(Default)]
pub struct WinScreen {
    templates: TemplateCache,
    ocr: Option<Result<WinOcr, String>>,
}

/// A frame as the matcher's RGB image.
pub fn frame_image(frame: &Frame) -> Result<Image, ScreenError> {
    Image::from_rgba(frame.width, frame.height, &frame.rgba)
        .map_err(|e| ScreenError::Grab(e.to_string()))
}

/// Paints `rects` (left, top, right, bottom in desktop pixels, the frame's
/// top-left at `origin`) black. A running script must never read or click
/// Macronaut's own window: its canvas shows the very words and pictures
/// the script looks for.
pub fn blank_rects(frame: &mut Frame, origin: (i32, i32), rects: &[[i32; 4]]) {
    let (w, h) = (frame.width as i32, frame.height as i32);
    for r in rects {
        let x0 = (r[0] - origin.0).clamp(0, w);
        let x1 = (r[2] - origin.0).clamp(0, w);
        let y0 = (r[1] - origin.1).clamp(0, h);
        let y1 = (r[3] - origin.1).clamp(0, h);
        if x0 >= x1 {
            continue;
        }
        for y in y0..y1 {
            let start = ((y * w + x0) * 4) as usize;
            let end = ((y * w + x1) * 4) as usize;
            if let Some(row) = frame.rgba.get_mut(start..end) {
                for px in row.as_chunks_mut::<4>().0 {
                    px.copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
    }
}

/// `r` (left, top, right, bottom in desktop pixels) as a region of
/// `frame`, whose top-left sits at `origin`; `None` when nothing of it is
/// on the frame.
pub fn clip_to_frame(frame: &Frame, origin: (i32, i32), r: [i32; 4]) -> Option<PhysRegion> {
    let (w, h) = (frame.width as i32, frame.height as i32);
    let x0 = (r[0] - origin.0).clamp(0, w);
    let x1 = (r[2] - origin.0).clamp(0, w);
    let y0 = (r[1] - origin.1).clamp(0, h);
    let y1 = (r[3] - origin.1).clamp(0, h);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

impl WinScreen {
    /// A screen with empty caches.
    pub fn new() -> Self {
        Self::default()
    }

    fn ocr(&mut self) -> Result<&WinOcr, ScreenError> {
        let slot = self
            .ocr
            .get_or_insert_with(|| WinOcr::new().map_err(|e| e.to_string()));
        slot.as_ref().map_err(|e| ScreenError::Ocr(e.clone()))
    }
}

impl Screen for WinScreen {
    fn grab(&mut self) -> Result<Frame, ScreenError> {
        let mut frame = capture::grab().map_err(|e| ScreenError::Grab(e.to_string()))?;
        let vs = crate::win_os::virtual_screen();
        blank_rects(
            &mut frame,
            (vs.x, vs.y),
            &crate::process::own_window_rects(),
        );
        Ok(frame)
    }

    fn find_image(
        &mut self,
        frame: &Frame,
        target: &ImageTarget,
        region: Option<PhysRegion>,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<Option<Found>, ScreenError> {
        if target.image_path.is_empty() {
            return Ok(None);
        }
        // A file that cannot be read is an error for this poll, not a miss,
        // so the run log can say why nothing is ever found.
        if let Err(e) = self.templates.get(Path::new(&target.image_path)) {
            return Err(ScreenError::Match(e.to_string()));
        }
        let image = frame_image(frame)?;
        let found =
            macronaut_vision::find_image(&image, target, region, &mut self.templates, keep_going);
        Ok(found.map(|f| Found {
            cx: f.cx,
            cy: f.cy,
            score: f.score,
        }))
    }

    fn find_text(
        &mut self,
        frame: &Frame,
        target: &TextTarget,
        text: &str,
        region: Option<PhysRegion>,
    ) -> Result<Option<FoundText>, ScreenError> {
        let image = frame_image(frame)?;
        let ocr = self.ocr()?;
        let found = macronaut_vision::find_text(ocr, &image, target, text, region)
            .map_err(|e| ScreenError::Ocr(e.to_string()))?;
        Ok(found.map(|f| FoundText {
            cx: f.cx,
            cy: f.cy,
            text: f.text,
        }))
    }

    fn available_image(&self) -> bool {
        true
    }

    fn available_text(&self) -> bool {
        match &self.ocr {
            Some(r) => r.is_ok(),
            None => WinOcr::available(),
        }
    }

    fn template_exists(&self, path: &str) -> bool {
        !path.is_empty() && Path::new(path).is_file()
    }

    fn foreground_window_title(&mut self) -> Option<String> {
        // A browser's bubble in front answers with the page it lies over:
        // the window a read of the front looks at.
        crate::process::foreground_reading_title()
    }

    fn active_window_region(&mut self, frame: &Frame) -> Option<PhysRegion> {
        let r = crate::process::foreground_window_rect()?;
        let vs = crate::win_os::virtual_screen();
        clip_to_frame(frame, (vs.x, vs.y), r)
    }

    fn front_shows(&mut self, _frame: &Frame, x: i32, y: i32) -> bool {
        let vs = crate::win_os::virtual_screen();
        crate::process::front_window_at(vs.x + x, vs.y + y)
    }

    fn foreground_window(&mut self) -> Option<(String, String)> {
        crate::process::foreground_window_facts()
    }

    fn foreground_maximized(&mut self) -> Option<bool> {
        crate::process::foreground_maximized()
    }

    fn foreground_id(&mut self) -> Option<u64> {
        crate::process::foreground_id()
    }

    fn window_titles(&mut self) -> Vec<String> {
        crate::process::window_titles()
    }

    fn bring_to_front(&mut self, title: &str) {
        crate::process::raise_titled(title);
    }

    fn own_window_at(&mut self, x: i32, y: i32) -> bool {
        crate::process::own_window_at(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_engine::Desktop;

    fn frame(w: u32, h: u32, rgb: [u8; 3]) -> Frame {
        let mut rgba = Vec::new();
        for _ in 0..w * h {
            rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        Frame {
            width: w,
            height: h,
            rgba,
            desktop: Desktop {
                x: 0,
                y: 0,
                w: w as i32,
                h: h as i32,
            },
        }
    }

    #[test]
    fn own_windows_are_painted_out_and_nothing_else() {
        let mut f = frame(4, 3, [200, 200, 200]);
        // Desktop starts at x = -2: the rectangle -1..1 is frame columns 1..3.
        blank_rects(&mut f, (-2, 0), &[[-1, 1, 1, 2], [50, 50, 60, 60]]);
        let black: Vec<(i32, i32)> = (0..3)
            .flat_map(|y| (0..4).map(move |x| (x, y)))
            .filter(|&(x, y)| f.pixel(x, y) == Some([0, 0, 0]))
            .collect();
        assert_eq!(black, vec![(1, 1), (2, 1)]);
    }

    #[test]
    fn the_active_window_is_clipped_to_the_frame() {
        let f = frame(100, 50, [0, 0, 0]);
        assert_eq!(
            clip_to_frame(&f, (-10, 0), [-20, 10, 30, 80]),
            Some([0, 10, 40, 40])
        );
        assert_eq!(clip_to_frame(&f, (0, 0), [200, 0, 300, 10]), None);
    }

    #[test]
    fn a_missing_template_is_an_error_and_an_empty_path_a_miss() {
        let mut s = WinScreen::new();
        let f = frame(32, 32, [0, 0, 0]);
        let mut t = ImageTarget::default();
        assert_eq!(s.find_image(&f, &t, None, &|| true), Ok(None));
        t.image_path = r"C:\does-not-exist\button.png".into();
        assert!(matches!(
            s.find_image(&f, &t, None, &|| true),
            Err(ScreenError::Match(_))
        ));
        assert!(!s.template_exists(&t.image_path));
        assert!(!s.template_exists(""));
        assert!(s.available_image());
    }

    #[test]
    fn a_frame_with_the_wrong_length_is_refused() {
        let mut f = frame(4, 4, [1, 2, 3]);
        f.rgba.pop();
        assert!(frame_image(&f).is_err());
    }
}
