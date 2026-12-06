// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen grab through the engine's `Screen` trait, and keyboard-hook
//! records through the hotkey matcher. Reading only: nothing is injected,
//! no hook is installed, no window is shown.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![cfg(windows)]

use std::path::PathBuf;

use macronaut_core::script::ImageTarget;
use macronaut_engine::{Frame, Screen};
use macronaut_win::hooks::{WM_KEYDOWN, WM_KEYUP, decode_key};
use macronaut_win::hotkeys::Matcher;
use macronaut_win::screen::WinScreen;

/// A 24-bit BMP of a frame patch (rows bottom-up, padded to 4 bytes).
fn bmp(frame: &Frame, x: u32, y: u32, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for yy in (y..y + h).rev() {
        let mut n = 0;
        for xx in x..x + w {
            let [r, g, b] = frame.pixel(xx as i32, yy as i32).unwrap_or([0, 0, 0]);
            out.extend_from_slice(&[b, g, r]);
            n += 3;
        }
        while n < row {
            out.push(0);
            n += 1;
        }
    }
    out
}

/// The most varied patch on a coarse grid, and its spread.
fn busiest_patch(frame: &Frame, side: u32) -> (u32, u32, f64) {
    let mut best = (0, 0, 0.0);
    let step = 97;
    let mut y = 0;
    while y + side < frame.height {
        let mut x = 0;
        while x + side < frame.width {
            let mut sum = 0.0;
            let mut sq = 0.0;
            let mut n = 0.0;
            for yy in (y..y + side).step_by(3) {
                for xx in (x..x + side).step_by(3) {
                    let [r, g, b] = frame.pixel(xx as i32, yy as i32).unwrap_or([0, 0, 0]);
                    let v = f64::from(r) + f64::from(g) + f64::from(b);
                    sum += v;
                    sq += v * v;
                    n += 1.0;
                }
            }
            let var = sq / n - (sum / n) * (sum / n);
            if var > best.2 {
                best = (x, y, var);
            }
            x += step;
        }
        y += step;
    }
    best
}

#[test]
fn a_patch_cut_from_the_grab_is_found_where_it_was_cut() {
    let mut screen = WinScreen::new();
    let Ok(frame) = screen.grab() else {
        eprintln!("skipped: no interactive desktop");
        return;
    };
    let side = 48;
    let (x, y, spread) = busiest_patch(&frame, side);
    if spread < 2000.0 {
        eprintln!("skipped: the screen is too plain to cut a patch from");
        return;
    }
    let dir = std::env::temp_dir().join(format!("macronaut-win-it-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("patch.bmp");
    std::fs::write(&path, bmp(&frame, x, y, side, side)).unwrap();
    assert!(screen.template_exists(&path.to_string_lossy()));
    let target = ImageTarget {
        image_path: path.to_string_lossy().into_owned(),
        confidence: 0.95,
        ..ImageTarget::default()
    };
    let region = [
        x as i32 - 100,
        y as i32 - 100,
        side as i32 + 200,
        side as i32 + 200,
    ];
    eprintln!("patch at {x},{y} of {}x{}", frame.width, frame.height);
    let found = screen
        .find_image(&frame, &target, Some(region), &|| true)
        .unwrap();
    let f = found.unwrap_or_else(|| unreachable!("patch at {x},{y} not found"));
    assert!(f.score >= 0.95);
    // A live screen can repeat itself (a striped bar, a row of equal icons),
    // so the match need not be where the patch was cut: it must show the
    // same pixels.
    let (fx, fy) = (f.cx - side as i32 / 2, f.cy - side as i32 / 2);
    let same = (0..side as i32).all(|j| {
        (0..side as i32)
            .all(|i| frame.pixel(fx + i, fy + j) == frame.pixel(x as i32 + i, y as i32 + j))
    });
    assert!(same, "{f:?} does not show the patch cut at {x},{y}");
    // Asked to stop, the search reports nothing rather than a partial best.
    assert_eq!(
        screen.find_image(&frame, &target, Some(region), &|| false),
        Ok(None)
    );
}

#[test]
fn hook_records_drive_the_hotkey_matcher() {
    let mut m = Matcher::new([("start", "f8"), ("launch", "ctrl+shift+pgup")]);
    fn feed(m: &mut Matcher<&'static str>, msg: u32, vk: u32) -> Vec<&'static str> {
        let ev = decode_key(msg, vk, 0, 0, 0, None).unwrap_or_else(|| unreachable!());
        m.on_key(ev.name.as_deref().unwrap_or(""), ev.down)
    }
    assert_eq!(feed(&mut m, WM_KEYDOWN, 0x77), vec!["start"]);
    // The OS repeats a held key: no second start.
    assert!(feed(&mut m, WM_KEYDOWN, 0x77).is_empty());
    feed(&mut m, WM_KEYUP, 0x77);
    feed(&mut m, WM_KEYDOWN, 0xA3); // right Ctrl
    feed(&mut m, WM_KEYDOWN, 0xA0); // left Shift
    assert_eq!(feed(&mut m, WM_KEYDOWN, 0x21), vec!["launch"]); // Page Up
}
