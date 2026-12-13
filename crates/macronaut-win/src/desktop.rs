// SPDX-License-Identifier: GPL-3.0-or-later
//! Facts about this desktop the window needs: the primary monitor's scale,
//! the keyboard layout's family, whether the Interception driver answers,
//! whether a screen point belongs to one of this process's windows, and a
//! tray balloon. Read-only, apart from the balloon.
//!
//! The family is read from where the layout puts three letters, not from
//! the locale: two layouts with different language ids can put the letters
//! in the same places, and the places are what typing depends on.

/// The scancode of the key QWERTY labels `Q`.
const SCAN_Q: u16 = 0x10;
/// The scancode of the key QWERTY labels `A`.
const SCAN_A: u16 = 0x1E;
/// The scancode of the key QWERTY labels `Y`.
const SCAN_Y: u16 = 0x15;
/// The scancode of the key QWERTY labels `Z`.
const SCAN_Z: u16 = 0x2C;

/// The layout family from the scancodes the layout types `a`, `z` and `y`
/// with: `"AZERTY"`, `"QWERTZ"`, `"QWERTY"`, or `None` when the letters sit
/// anywhere else (Dvorak, a non-Latin layout).
pub fn family_from_scans(a: Option<u16>, z: Option<u16>, y: Option<u16>) -> Option<&'static str> {
    match (a?, z, y) {
        (SCAN_Q, _, _) => Some("AZERTY"),
        (SCAN_A, Some(SCAN_Y), _) => Some("QWERTZ"),
        (SCAN_A, Some(SCAN_Z), Some(SCAN_Y)) => Some("QWERTY"),
        _ => None,
    }
}

#[cfg(windows)]
pub use sys::client_animations;
#[cfg(windows)]
pub use sys::{
    balloon, interception_installed, layout_family, move_window, on_a_monitor, own_window_at,
    primary_scale, primary_work_area, restore_place, set_window_region, window_minimised,
    window_place, window_rect, work_area_at,
};

#[cfg(windows)]
mod sys {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
        MonitorFromRect, SetWindowRgn,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{
        NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIM_MODIFY, NOTIFYICONDATAW, NOTIFYICONDATAW_0,
        Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId,
        IsIconic, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE,
        SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPlacement, SetWindowPos,
        SystemParametersInfoW, WINDOWPLACEMENT, WindowFromPoint,
    };

    use crate::win_os::{active_layout, layout_key};

    /// The highest icon number a tray window is asked about. Each tray icon
    /// owns its own hidden window, so exactly one number answers.
    const MAX_ICON_ID: u32 = 64;

    /// How long a balloon stays, in milliseconds (Windows 10 and later
    /// decide this themselves and ignore it).
    const BALLOON_MS: u32 = 2_500;

    /// The primary monitor's scale: physical pixels per logical pixel (1.5
    /// at 150 %). 1.0 when Windows cannot say.
    pub fn primary_scale() -> f64 {
        // SAFETY: MonitorFromPoint reads only its arguments; with
        // MONITOR_DEFAULTTOPRIMARY it always returns a monitor handle.
        let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let (mut dx, mut dy) = (0u32, 0u32);
        // SAFETY: both out-pointers point at live, writable u32s.
        let got = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        if got.is_err() || dx == 0 {
            return 1.0;
        }
        f64::from(dx) / 96.0
    }

    /// The active keyboard layout's family (see
    /// [`super::family_from_scans`]).
    pub fn layout_family() -> Option<&'static str> {
        let hkl = active_layout();
        let scan = |c| layout_key(c, hkl).map(|k| k.scan);
        super::family_from_scans(scan('a'), scan('z'), scan('y'))
    }

    /// Whether Windows plays animations inside windows ("Animation
    /// effects" in Settings, `SPI_GETCLIENTAREAANIMATION`). `true` when
    /// Windows cannot say, which is its own default.
    pub fn client_animations() -> bool {
        let mut on = windows::core::BOOL(1);
        // SAFETY: the out-pointer points at a live, writable BOOL, the size
        // this action writes; the call only reads a setting.
        let got = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&raw mut on).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        got.is_err() || on.as_bool()
    }

    /// Whether the Interception driver is installed and answers.
    pub fn interception_installed() -> bool {
        crate::interception::dll::Interception::available(None)
    }

    /// Whether the top-level window under the screen point `(x, y)`
    /// belongs to this process (the main window, an overlay, the tray
    /// menu). `false` when nothing is there.
    pub fn own_window_at(x: i32, y: i32) -> bool {
        // SAFETY: WindowFromPoint reads only its argument.
        let hit = unsafe { WindowFromPoint(POINT { x, y }) };
        if hit.is_invalid() {
            return false;
        }
        // SAFETY: an invalid or stale handle makes GetAncestor return null.
        let root: HWND = unsafe { GetAncestor(hit, GA_ROOT) };
        let window = if root.is_invalid() { hit } else { root };
        let mut pid = 0u32;
        // SAFETY: `pid` is a live, writable u32; a stale handle gives 0.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        // SAFETY: takes no arguments.
        let me = unsafe { GetCurrentProcessId() };
        pid != 0 && pid == me
    }

    fn placement(hwnd: isize) -> Option<WINDOWPLACEMENT> {
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: `wp` is a live WINDOWPLACEMENT with its length set; a
        // stale or null handle makes the call fail and write nothing.
        unsafe { GetWindowPlacement(HWND(hwnd as *mut _), &mut wp) }.ok()?;
        Some(wp)
    }

    /// Where the window `hwnd` sits when neither minimised nor maximised:
    /// `[x, y, w, h]` in physical pixels of the work area. It holds while
    /// the window is minimised, so a minimised window still says where it
    /// will come back.
    pub fn window_place(hwnd: isize) -> Option<[i32; 4]> {
        let r = placement(hwnd)?.rcNormalPosition;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        (w > 0 && h > 0).then_some([r.left, r.top, w, h])
    }

    /// Whether the window `hwnd` is minimised now, as Windows sees it (a
    /// stale or null handle reads as not minimised).
    pub fn window_minimised(hwnd: isize) -> bool {
        // SAFETY: IsIconic only reads; a stale handle returns false.
        unsafe { IsIconic(HWND(hwnd as *mut _)) }.as_bool()
    }

    /// Puts the window `hwnd` back at `[x, y, w, h]` (from
    /// [`window_place`]), keeping how it is shown. Windows moves a place
    /// that no monitor shows any more back onto the screen.
    pub fn restore_place(hwnd: isize, place: [i32; 4]) -> bool {
        let [x, y, w, h] = place;
        if w <= 0 || h <= 0 {
            return false;
        }
        let Some(mut wp) = placement(hwnd) else {
            return false;
        };
        wp.rcNormalPosition = RECT {
            left: x,
            top: y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        };
        // SAFETY: `wp` is the window's own placement, read just above, with
        // only its normal rectangle changed.
        unsafe { SetWindowPlacement(HWND(hwnd as *mut _), &wp) }.is_ok()
    }

    /// The window `hwnd`'s rectangle on the screen now: `[x, y, w, h]` in
    /// physical pixels of the virtual desktop (negative left of or above the
    /// main monitor).
    pub fn window_rect(hwnd: isize) -> Option<[i32; 4]> {
        let mut r = RECT::default();
        // SAFETY: `r` is a live, writable RECT; a stale handle is an Err.
        unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r) }.ok()?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        (w > 0 && h > 0).then_some([r.left, r.top, w, h])
    }

    /// Moves the window `hwnd` so its top-left is at `(x, y)`, keeping
    /// its size (so Windows moves what is drawn with it), its z-order and
    /// the focus. Returns whether Windows took it.
    pub fn move_window(hwnd: isize, x: i32, y: i32) -> bool {
        // SAFETY: plain values; a stale handle makes the call fail.
        unsafe {
            SetWindowPos(
                HWND(hwnd as *mut _),
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        }
        .is_ok()
    }

    /// Cuts the window `hwnd` down to `[x, y, w, h]` (pixels from its
    /// top-left corner): outside it nothing shows and clicks go through to
    /// what is behind. `None` gives the whole window back. The size of the
    /// window, and so of what it draws on, does not change.
    pub fn set_window_region(hwnd: isize, rect: Option<[i32; 4]>) -> bool {
        let region = match rect {
            Some([x, y, w, h]) => {
                // SAFETY: plain values; returns a new region or null.
                let r = unsafe { CreateRectRgn(x, y, x + w, y + h) };
                if r.is_invalid() {
                    return false;
                }
                Some(r)
            }
            None => None,
        };
        // SAFETY: on success Windows owns `region`; on failure it is ours
        // and deleted below. No redraw is forced: the next frame paints.
        let set = unsafe { SetWindowRgn(HWND(hwnd as *mut _), region, false) };
        if set == 0
            && let Some(r) = region
        {
            // SAFETY: the region was not taken; it is still ours to free.
            let _ = unsafe { DeleteObject(r.into()) };
        }
        set != 0
    }

    /// The work area (the monitor without its taskbar) of the monitor
    /// nearest the point `(x, y)`: `[x, y, w, h]` in physical pixels.
    pub fn work_area_at(x: i32, y: i32) -> Option<[i32; 4]> {
        // SAFETY: MonitorFromPoint reads only its arguments; NEAREST
        // always gives a monitor.
        work_area_of(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
    }

    /// The primary monitor's work area (without its taskbar): `[x, y, w,
    /// h]` in physical pixels.
    pub fn primary_work_area() -> Option<[i32; 4]> {
        // SAFETY: MonitorFromPoint reads only its arguments; PRIMARY
        // always gives a monitor.
        work_area_of(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
    }

    /// Whether any monitor shows part of `[x, y, w, h]` (physical pixels
    /// of the virtual desktop).
    pub fn on_a_monitor(rect: [i32; 4]) -> bool {
        let [x, y, w, h] = rect;
        let r = RECT {
            left: x,
            top: y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        };
        // SAFETY: `r` is a live RECT; with DEFAULTTONULL the answer is null
        // when no monitor meets it.
        !unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_invalid()
    }

    /// The work area of `monitor`: `[x, y, w, h]` in physical pixels.
    fn work_area_of(monitor: HMONITOR) -> Option<[i32; 4]> {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is live and its size is set.
        unsafe { GetMonitorInfoW(monitor, &mut info) }.ok().ok()?;
        let r = info.rcWork;
        Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
    }

    /// `text` into a fixed UTF-16 buffer, cut to fit with its terminating
    /// zero.
    fn wide<const N: usize>(text: &str) -> [u16; N] {
        let mut buf = [0u16; N];
        for (slot, unit) in buf
            .iter_mut()
            .take(N.saturating_sub(1))
            .zip(text.encode_utf16())
        {
            *slot = unit;
        }
        buf
    }

    /// Shows an information balloon (a notification on Windows 10 and
    /// later) from the tray icon whose hidden window is `hwnd`, silently.
    /// Returns whether Windows took it.
    pub fn balloon(hwnd: isize, title: &str, text: &str) -> bool {
        if hwnd == 0 {
            return false;
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(hwnd as *mut core::ffi::c_void),
            uFlags: NIF_INFO,
            szInfo: wide(text),
            szInfoTitle: wide(title),
            dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
            Anonymous: NOTIFYICONDATAW_0 {
                uTimeout: BALLOON_MS,
            },
            ..Default::default()
        };
        for id in 0..=MAX_ICON_ID {
            data.uID = id;
            // SAFETY: `data` is a fully initialised NOTIFYICONDATAW whose
            // cbSize matches; a modify for an icon that does not exist
            // fails and changes nothing.
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
                return true;
            }
        }
        false
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reading_the_desktop_changes_nothing() {
            let s = primary_scale();
            assert!((0.5..=5.0).contains(&s), "{s}");
            let _ = layout_family();
            // Far off every monitor there is no window at all.
            assert!(!own_window_at(i32::MIN / 2, i32::MIN / 2));
            assert!(!balloon(0, "t", "x"));
            assert_eq!(window_place(0), None);
            assert!(!restore_place(0, [0, 0, 100, 100]));
            let work = primary_work_area().expect("a primary monitor");
            assert!(work[2] > 0 && work[3] > 0);
            assert!(on_a_monitor(work));
            assert!(!on_a_monitor([i32::MIN / 2, i32::MIN / 2, 100, 100]));
            let _ = client_animations();
            assert_eq!(wide::<4>("abcdef"), [97, 98, 99, 0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_family_follows_where_the_letters_sit() {
        assert_eq!(
            family_from_scans(Some(0x1E), Some(0x2C), Some(0x15)),
            Some("QWERTY")
        );
        assert_eq!(
            family_from_scans(Some(0x10), Some(0x11), Some(0x15)),
            Some("AZERTY")
        );
        assert_eq!(
            family_from_scans(Some(0x1E), Some(0x15), Some(0x2C)),
            Some("QWERTZ")
        );
        // Dvorak puts A in the same place but Z and Y elsewhere.
        assert_eq!(family_from_scans(Some(0x1E), Some(0x35), Some(0x14)), None);
        assert_eq!(family_from_scans(None, Some(0x2C), Some(0x15)), None);
    }
}
