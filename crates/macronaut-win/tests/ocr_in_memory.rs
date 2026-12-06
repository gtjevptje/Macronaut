// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows OCR on text drawn into a memory bitmap: nothing is shown and the
//! desktop is not read. Skips where no OCR language is installed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![cfg(windows)]

use macronaut_core::script::TextTarget;
use macronaut_vision::{Image, OcrEngine, find_text};
use macronaut_win::ocr::WinOcr;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, FW_NORMAL, HGDIOBJ, OUT_DEFAULT_PRECIS, PatBlt, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT, TextOutW, WHITENESS,
};

/// Black text on white in a `w` x `h` RGB image, drawn by GDI into memory.
fn render(text: &str, x: i32, y: i32, w: i32, h: i32) -> Option<Image> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    // SAFETY: a memory DC compatible with the screen; deleted below.
    let dc = unsafe { CreateCompatibleDC(None) };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `info` describes a top-down 32-bit bitmap; `bits` receives
    // the pixel pointer, valid until the bitmap is deleted.
    let bmp =
        unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    // SAFETY: both handles are valid.
    let old = unsafe { SelectObject(dc, HGDIOBJ(bmp.0)) };
    // SAFETY: the font name outlives the call.
    let font = unsafe {
        CreateFontW(
            -40,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            windows::core::w!("Segoe UI"),
        )
    };
    // SAFETY: both handles are valid.
    let old_font = unsafe { SelectObject(dc, HGDIOBJ(font.0)) };
    // SAFETY: the DC holds a `w` x `h` bitmap.
    let _ = unsafe { PatBlt(dc, 0, 0, w, h, WHITENESS) };
    // SAFETY: the DC is valid.
    unsafe { SetBkMode(dc, TRANSPARENT) };
    // SAFETY: the DC is valid.
    unsafe { SetTextColor(dc, COLORREF(0)) };
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: the DC is valid and `wide` outlives the call.
    let _ = unsafe { TextOutW(dc, x, y, &wide) };
    let len = (w * h * 4) as usize;
    // SAFETY: the DIB section holds exactly `len` bytes at `bits`, and GDI
    // has finished drawing (TextOutW is synchronous for a memory DC).
    let bgra = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), len) }.to_vec();
    // SAFETY: restoring the original objects, then deleting what was made.
    unsafe { SelectObject(dc, old_font) };
    // SAFETY: as above.
    unsafe { SelectObject(dc, old) };
    // SAFETY: the font is no longer selected.
    let _ = unsafe { DeleteObject(HGDIOBJ(font.0)) };
    // SAFETY: the bitmap is no longer selected.
    let _ = unsafe { DeleteObject(HGDIOBJ(bmp.0)) };
    // SAFETY: the DC was made above and is deleted once.
    let _ = unsafe { DeleteDC(dc) };
    Image::from_bgra(w as u32, h as u32, &bgra).ok()
}

#[test]
fn reads_words_with_boxes_where_they_were_drawn() {
    let ocr = match WinOcr::new() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    assert!(ocr.max_dimension() > 0);
    eprintln!("OCR language: {}", ocr.language());
    let img = render("Press Start Now", 120, 60, 800, 200)
        .unwrap_or_else(|| unreachable!("GDI could not draw"));
    let lines = ocr.recognise(&img).unwrap_or_default();
    let text: String = lines
        .iter()
        .map(|l| l.text.clone())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("Start"), "read {text:?}");
    let start = lines
        .iter()
        .flat_map(|l| &l.words)
        .find(|w| w.text == "Start")
        .map(|w| w.rect);
    let r = start.unwrap_or_else(|| unreachable!("no word Start in {text:?}"));
    // Drawn at x 120, y 60 with a 40 px font: the word sits right of "Press".
    assert!(r.left > 150 && r.left < 400, "{r:?}");
    assert!(r.top >= 55 && r.top + r.height <= 115, "{r:?}");
}

#[test]
fn the_vision_matcher_finds_a_phrase_through_windows_ocr() {
    let ocr = match WinOcr::new() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let img = render("Continue to level two", 40, 300, 900, 500)
        .unwrap_or_else(|| unreachable!("GDI could not draw"));
    let target = TextTarget::default();
    let found = find_text(&ocr, &img, &target, "level two", None)
        .ok()
        .flatten();
    let f = found.unwrap_or_else(|| unreachable!("phrase not found"));
    assert!(f.cy > 300 && f.cy < 360, "{f:?}");
    // Outside the search area it is not found.
    let miss = find_text(&ocr, &img, &target, "level two", Some([0, 0, 900, 200]));
    assert_eq!(miss.ok().flatten(), None);
    // An empty image reads as nothing, not an error.
    let empty = Image::filled(0, 0, [0, 0, 0]);
    assert_eq!(ocr.recognise(&empty).map(|l| l.len()), Ok(0));
}
