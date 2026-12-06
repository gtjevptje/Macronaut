// SPDX-License-Identifier: GPL-3.0-or-later
//! What Macronaut sees: template matching, pixel checks and the text
//! matching rules around an OCR engine.
//!
//! Pure Rust and headless: no screen grabs and no Windows calls. A screen
//! adapter grabs a frame, wraps it in an [`Image`], and calls
//! [`find_image`], [`find_text`] or [`pixel_matches`]. Every coordinate in
//! and out is in frame (physical) pixels, origin at the top-left of the
//! virtual desktop, so never negative; [`logical_to_physical`] turns a
//! stored (logical) region into that space.
#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::print_stdout,
        clippy::print_stderr,
        clippy::dbg_macro
    )
)]

mod image;
mod pixel;
mod resize;
mod similarity;
mod template;
mod text;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use macronaut_core::script::ImageTarget;

pub use crate::image::{Image, ImageError};
pub use crate::pixel::{colour_at_matches, parse_colour, pixel_matches};
pub use crate::similarity::{sequence_ratio, text_similarity};
pub use crate::template::{
    DEFAULT_SCALES, EARLY_EXIT, Match, MatchOptions, PhysRegion, Template, TemplateError,
    best_match, clip_region, find, logical_to_physical,
};
pub use crate::text::{
    FoundText, Line, OcrEngine, OcrError, PhraseResult, Reading, Rect, TextBox, Word, ZOOM,
    ZOOM_MAX_PX, ZOOM_MIN_FACTOR, find_text, fit_to_engine, match_phrase, match_words, read,
    zoom_factor,
};

/// An image match for a running script.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// Centre x of the box, frame pixels.
    pub cx: i32,
    /// Centre y of the box, frame pixels.
    pub cy: i32,
    /// Match score, 0..=1.
    pub score: f64,
    /// The ladder rung the template was found at.
    pub scale: f64,
    /// The whole box.
    pub matched: Match,
}

/// Decoded templates by path, so a detect step that polls three times a
/// second does not decode its file three times a second. An entry is
/// re-read when the file's modification time or size changes, so a
/// template re-captured while a script runs is picked up on the next poll.
#[derive(Default)]
pub struct TemplateCache {
    entries: HashMap<PathBuf, CacheEntry>,
}

struct CacheEntry {
    stamp: (Option<SystemTime>, u64),
    template: Result<Arc<Template>, TemplateError>,
}

impl TemplateCache {
    /// An empty cache.
    pub fn new() -> TemplateCache {
        TemplateCache::default()
    }

    /// The template at `path`, decoded once per version of the file.
    pub fn get(&mut self, path: &Path) -> Result<Arc<Template>, TemplateError> {
        let meta = match std::fs::metadata(path) {
            Ok(m) if m.is_file() => m,
            _ => {
                self.entries.remove(path);
                return Err(TemplateError::Missing(path.to_path_buf()));
            }
        };
        let stamp = (meta.modified().ok(), meta.len());
        if let Some(e) = self.entries.get(path)
            && e.stamp == stamp
        {
            return e.template.clone();
        }
        let template = Template::load(path).map(Arc::new);
        self.entries.insert(
            path.to_path_buf(),
            CacheEntry {
                stamp,
                template: template.clone(),
            },
        );
        template
    }
}

/// Look for the target's template in `frame`, inside `region` (frame
/// pixels; the caller maps the target's stored logical region with
/// [`logical_to_physical`]). Found at or above the target's confidence, or
/// `None`: for a missing or unreadable template, an empty path, or a search
/// abandoned through `keep_going` (never a partial best, because a detect
/// step clicks what it is handed).
pub fn find_image(
    frame: &Image,
    target: &ImageTarget,
    region: Option<PhysRegion>,
    cache: &mut TemplateCache,
    keep_going: &dyn Fn() -> bool,
) -> Option<Found> {
    if target.image_path.is_empty() {
        return None;
    }
    let template = cache.get(Path::new(&target.image_path)).ok()?;
    let opts = MatchOptions {
        region,
        keep_going,
        ..MatchOptions::default()
    };
    let m = find(frame, &template, target.confidence, &opts)?;
    let (cx, cy) = m.centre();
    Some(Found {
        cx,
        cy,
        score: m.score,
        scale: m.scale,
        matched: m,
    })
}
