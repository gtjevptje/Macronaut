// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen capture: the whole virtual desktop as one frame, a single pixel,
//! the foreground window's title, and the process DPI set-up.
//!
//! GDI `BitBlt` from the screen DC, not DXGI duplication: one call covers
//! every monitor at once (DXGI needs one duplication per output and per
//! adapter), and in a per-monitor-aware process it copies physical pixels,
//! so the frame and every coordinate the backends use share one space.

use macronaut_engine::{Desktop, Frame};
use thiserror::Error;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CLR_INVALID, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetPixel,
    HBITMAP, HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
};

use crate::platform::VirtualScreen;

/// Why a grab failed.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum CaptureError {
    /// The desktop has no area (no monitor, or a session without one).
    #[error("the desktop has no area")]
    NoDesktop,
    /// The frame would not fit the memory limit for one grab.
    #[error("the desktop is too large to capture ({0} x {1})")]
    TooLarge(i32, i32),
    /// A GDI call failed (a locked workstation, a secure desktop).
    #[error("screen capture failed in {0}")]
    Gdi(&'static str),
}

/// Bytes one grab may use: far beyond eight 8K monitors, far below the
/// per-process memory budget.
const MAX_FRAME_BYTES: usize = 1 << 30;

/// Make this process per-monitor DPI aware (v2), so every monitor is
/// captured, clicked and hooked in physical pixels. Call once, before any
/// window exists; later calls (or a manifest that already set it) return
/// `false` and change nothing.
pub fn set_dpi_awareness() -> bool {
    // SAFETY: the argument is one of the documented awareness contexts.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.is_ok()
}

/// The virtual desktop as the engine's [`Desktop`].
pub fn desktop() -> Desktop {
    desktop_of(crate::win_os::virtual_screen())
}

/// A [`VirtualScreen`] as the engine's [`Desktop`].
pub fn desktop_of(vs: VirtualScreen) -> Desktop {
    Desktop {
        x: vs.x,
        y: vs.y,
        w: vs.w,
        h: vs.h,
    }
}

/// 32-bit BGRX pixels to RGBA with opaque alpha.
pub fn bgra_to_rgba(mut px: Vec<u8>) -> Vec<u8> {
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    px
}

/// The screen DC, released on drop.
struct ScreenDc(HDC);
impl ScreenDc {
    fn get() -> Result<ScreenDc, CaptureError> {
        // SAFETY: `None` asks for the DC of the whole screen.
        let dc = unsafe { GetDC(None) };
        if dc.is_invalid() {
            return Err(CaptureError::Gdi("GetDC"));
        }
        Ok(ScreenDc(dc))
    }
}
impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: the DC came from GetDC(None) and is released once.
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// A memory DC, deleted on drop.
struct MemDc(HDC);
impl Drop for MemDc {
    fn drop(&mut self) {
        // SAFETY: the DC came from CreateCompatibleDC and is deleted once.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// A bitmap, deleted on drop (after it has been selected out).
struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap came from CreateCompatibleBitmap, is no longer
        // selected into a DC, and is deleted once.
        let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
    }
}

/// A screenshot of every monitor, in physical pixels when the process is
/// per-monitor aware.
pub fn grab() -> Result<Frame, CaptureError> {
    let vs = crate::win_os::virtual_screen();
    if vs.w <= 0 || vs.h <= 0 {
        return Err(CaptureError::NoDesktop);
    }
    let (w, h) = (vs.w, vs.h);
    let bytes = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .filter(|n| *n <= MAX_FRAME_BYTES)
        .ok_or(CaptureError::TooLarge(w, h))?;
    let screen = ScreenDc::get()?;
    // SAFETY: `screen.0` is a valid DC.
    let mem = MemDc(unsafe { CreateCompatibleDC(Some(screen.0)) });
    if mem.0.is_invalid() {
        return Err(CaptureError::Gdi("CreateCompatibleDC"));
    }
    // SAFETY: `screen.0` is a valid DC and the size is positive.
    let bmp = Bitmap(unsafe { CreateCompatibleBitmap(screen.0, w, h) });
    if bmp.0.is_invalid() {
        return Err(CaptureError::Gdi("CreateCompatibleBitmap"));
    }
    // SAFETY: both handles are valid; the previous object is put back below.
    let old = unsafe { SelectObject(mem.0, HGDIOBJ(bmp.0.0)) };
    // CAPTUREBLT includes layered windows (tooltips, overlays), which a
    // user sees and a template may have been taken from.
    // SAFETY: both DCs are valid and the rectangle lies within the bitmap.
    let blit = unsafe {
        BitBlt(
            mem.0,
            0,
            0,
            w,
            h,
            Some(screen.0),
            vs.x,
            vs.y,
            SRCCOPY | CAPTUREBLT,
        )
    };
    // SAFETY: `old` is what the DC held before; putting it back frees the bitmap.
    unsafe { SelectObject(mem.0, old) };
    blit.map_err(|_| CaptureError::Gdi("BitBlt"))?;

    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative: rows top to bottom, as the frame stores them.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut px = vec![0u8; bytes];
    // SAFETY: `px` holds exactly h rows of w 32-bit pixels, which is what
    // `info` describes; the bitmap is not selected into any DC.
    let rows = unsafe {
        GetDIBits(
            screen.0,
            bmp.0,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    if rows != h {
        return Err(CaptureError::Gdi("GetDIBits"));
    }
    Ok(Frame {
        width: w as u32,
        height: h as u32,
        rgba: bgra_to_rgba(px),
        desktop: desktop_of(vs),
    })
}

/// The colour of one desktop pixel (virtual-desktop coordinates); `None`
/// off every monitor or when the screen cannot be read.
pub fn pixel(x: i32, y: i32) -> Option<[u8; 3]> {
    let screen = ScreenDc::get().ok()?;
    // SAFETY: the DC is valid; a point off the screen returns CLR_INVALID.
    let c = unsafe { GetPixel(screen.0, x, y) };
    if c.0 == CLR_INVALID {
        return None;
    }
    let [r, g, b, _] = c.0.to_le_bytes();
    Some([r, g, b])
}

/// The foreground window's title; `None` when there is no foreground
/// window or it has no title.
pub fn foreground_window_title() -> Option<String> {
    // SAFETY: no arguments; only reads state.
    let hwnd: HWND = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    window_title(hwnd)
}

/// A window's title.
pub(crate) fn window_title(hwnd: HWND) -> Option<String> {
    // SAFETY: an invalid or stale handle makes this return 0.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    let len = usize::try_from(len).ok().filter(|n| *n > 0)?;
    let mut buf = vec![0u16; len + 1];
    // SAFETY: `buf` is writable for its whole length, which is passed along.
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    Some(String::from_utf16_lossy(buf.get(..n)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_becomes_opaque_rgba() {
        assert_eq!(
            bgra_to_rgba(vec![1, 2, 3, 0, 10, 20, 30, 7]),
            vec![3, 2, 1, 255, 30, 20, 10, 255]
        );
    }

    #[test]
    fn a_grab_covers_the_whole_virtual_desktop_or_fails_cleanly() {
        // Reading only. On a runner without an interactive desktop the grab
        // fails, which is fine; when it works, the frame must be complete.
        match grab() {
            Ok(f) => {
                assert_eq!(f.rgba.len(), f.width as usize * f.height as usize * 4);
                assert_eq!(
                    (f.desktop.w, f.desktop.h),
                    (f.width as i32, f.height as i32)
                );
                assert!(f.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            }
            Err(e) => assert!(matches!(e, CaptureError::NoDesktop | CaptureError::Gdi(_))),
        }
    }

    #[test]
    fn a_pixel_off_every_monitor_is_none() {
        assert_eq!(pixel(i32::MIN / 2, i32::MIN / 2), None);
        let _ = foreground_window_title();
    }
}
