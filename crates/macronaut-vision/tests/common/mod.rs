// SPDX-License-Identifier: GPL-3.0-or-later
//! Test images made in code, and template files written to a temp folder.
#![allow(dead_code)]

use std::path::PathBuf;

use macronaut_vision::Image;

/// A small deterministic generator, so every run sees the same "noise".
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `lo..hi`.
    pub fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next() >> 33) as u32 % (hi - lo)
    }
}

/// Every channel of every pixel uniform in `lo..hi`.
pub fn noise(w: u32, h: u32, lo: u32, hi: u32, seed: u64) -> Image {
    let mut rng = Rng::new(seed);
    let rgb = (0..w * h * 3).map(|_| rng.range(lo, hi) as u8).collect();
    Image::from_rgb(w, h, rgb).unwrap()
}

/// Fill a rectangle with one colour.
pub fn fill(img: &mut Image, x: i64, y: i64, w: i64, h: i64, c: [u8; 3]) {
    for yy in y..y + h {
        for xx in x..x + w {
            img.put_pixel(xx, yy, c);
        }
    }
}

/// Whether `(x, y)` is inside a disc of radius `r` centred in an `n`-square.
pub fn in_disc(x: i64, y: i64, n: i64, r: i64) -> bool {
    let c = n / 2;
    (x - c) * (x - c) + (y - c) * (y - c) <= r * r
}

/// A fresh path in a per-process temp folder.
pub fn temp_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("macronaut-vision-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Save an RGB image as PNG.
pub fn save_rgb(img: &Image, name: &str) -> PathBuf {
    let p = temp_path(name);
    image::save_buffer(
        &p,
        img.as_rgb(),
        img.width(),
        img.height(),
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    p
}

/// Save RGBA bytes as PNG.
pub fn save_rgba(rgba: &[u8], w: u32, h: u32, name: &str) -> PathBuf {
    let p = temp_path(name);
    image::save_buffer(&p, rgba, w, h, image::ExtendedColorType::Rgba8).unwrap();
    p
}

/// A screen of overlapping coloured blocks with a little noise: the kind
/// of detail a UI has, at the sizes it has it.
pub fn blocks(w: u32, h: u32, seed: u64) -> Image {
    let mut rng = Rng::new(seed);
    let mut img = Image::filled(w, h, [30, 32, 38]);
    for _ in 0..(w * h / 900) {
        let (bx, by) = (rng.range(0, w) as i64, rng.range(0, h) as i64);
        let (bw, bh) = (rng.range(4, 44) as i64, rng.range(4, 34) as i64);
        let c = [
            rng.range(0, 256) as u8,
            rng.range(0, 256) as u8,
            rng.range(0, 256) as u8,
        ];
        fill(&mut img, bx, by, bw, bh, c);
    }
    let rgb = img
        .as_rgb()
        .iter()
        .map(|&v| (i32::from(v) + rng.range(0, 7) as i32 - 3).clamp(0, 255) as u8)
        .collect();
    Image::from_rgb(w, h, rgb).unwrap()
}
