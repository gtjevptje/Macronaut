// SPDX-License-Identifier: GPL-3.0-or-later
//! The image thumbnails on Detect, If and Loop nodes. Each file is read and
//! scaled once, not on every frame; it is looked at again only when its
//! modification time moves, checked at most every few seconds.

use egui::{Context, TextureHandle, TextureId, TextureOptions, Vec2, vec2};
use std::collections::HashMap;
use std::time::SystemTime;

/// How often a cached file's modification time is checked, in seconds.
const RECHECK_S: f64 = 2.0;
/// The largest side a thumbnail is stored at: enough for the well at the
/// biggest zoom, small next to a full-screen capture.
const STORE_PX: u32 = 228;

struct Entry {
    texture: Option<TextureHandle>,
    size: Vec2,
    modified: Option<SystemTime>,
    checked: f64,
}

/// The loaded thumbnails, by file path.
#[derive(Default)]
pub struct Thumbs {
    entries: HashMap<String, Entry>,
}

fn modified(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn load(ctx: &Context, path: &str) -> Option<(TextureHandle, Vec2)> {
    let img = image::open(path).ok()?;
    let small = img.thumbnail(STORE_PX, STORE_PX).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
    let tex = ctx.load_texture(format!("thumb:{path}"), pixels, TextureOptions::LINEAR);
    // The size the picture had in the well at zoom 1, keeping its shape.
    let (w, h) = (img.width() as f32, img.height() as f32);
    Some((tex, vec2(w, h)))
}

impl Thumbs {
    /// The texture for `path` and the image's own size; `None` when the
    /// file is missing or is not an image.
    pub fn get(&mut self, ctx: &Context, path: &str, now: f64) -> Option<(TextureId, Vec2)> {
        if path.is_empty() {
            return None;
        }
        let stale = match self.entries.get(path) {
            None => true,
            Some(e) if now - e.checked >= RECHECK_S => modified(path) != e.modified,
            Some(_) => false,
        };
        if stale {
            let m = modified(path);
            let (texture, size) = match m.and_then(|_| load(ctx, path)) {
                Some((t, s)) => (Some(t), s),
                None => (None, Vec2::ZERO),
            };
            self.entries.insert(
                path.to_string(),
                Entry {
                    texture,
                    size,
                    modified: m,
                    checked: now,
                },
            );
        } else if let Some(e) = self.entries.get_mut(path)
            && now - e.checked >= RECHECK_S
        {
            e.checked = now;
        }
        let e = self.entries.get(path)?;
        e.texture.as_ref().map(|t| (t.id(), e.size))
    }
}
