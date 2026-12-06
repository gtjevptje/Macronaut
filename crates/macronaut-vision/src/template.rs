// SPDX-License-Identifier: GPL-3.0-or-later
//! Template matching: where on a screenshot a small picture is, and how sure.
//!
//! The score is OpenCV's normalised correlation coefficient
//! (`TM_CCOEFF_NORMED`), computed exactly: the template-times-window sums by
//! a direct integer correlation, the window means and variances from
//! integral images. Two cases have their own path because the coefficient
//! is undefined or misleading for them, and both are located by normalised
//! squared difference and then scored by counting agreeing pixels:
//!
//! - a template with no variance in some channel set (a plain button): the
//!   coefficient divides by zero and OpenCV answered 1.0 at (0, 0);
//! - a template with transparent pixels: those pixels must not count.
//!
//! A large search goes coarse to fine: the screen and template are halved
//! (up to twice), the best local peaks of the coarse map are carried down,
//! and the finest level is scored exactly around them. Halving is used only
//! while the template keeps half its variance, so detail finer than two
//! pixels is always searched exhaustively; a unit test checks the peak is
//! the one the exhaustive scan finds.
//!
//! The template is tried at a fixed ladder of sizes because a picture
//! captured at one display scale is searched for at another; the peak is
//! only about 2.5 % wide in scale, so the ladder is a lookup table of the
//! ratios that occur in practice, not a search.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::image::Image;
use crate::resize::{Plane, resize_for_match, resize_mask};

/// Template sizes tried, as factors of the file's own size, in order.
/// 1.0 leads because a template captured on this screen at this DPI is the
/// common case, and the early exit then makes that one comparison. Each rung
/// costs every miss a full pass, which every poll of a waiting detect step
/// pays, so the list holds Windows scaling and browser zoom ratios only.
pub const DEFAULT_SCALES: [f64; 16] = [
    1.0, 0.9, 1.1, 0.8, 1.25, 0.833, 1.2, 0.75, 1.33, 0.67, 1.5, 0.6, 1.75, 0.571, 2.0, 0.5,
];

/// A match this good ends the search: scores are capped at 1.0, so at most
/// 0.005 is forfeited, and no caller's confidence sits that high.
pub const EARLY_EXIT: f64 = 0.995;

/// A scaled template smaller than this on either side is skipped: it no
/// longer has enough pixels to say anything.
const MIN_TEMPLATE_PX: usize = 8;

/// Per-channel difference, out of 255, that still counts as the same colour
/// when scoring the flat and masked paths: anti-aliasing, not a change.
const FLAT_TOL: i32 = 12;

/// A pixel at or above this alpha is part of the template.
const ALPHA_MIN: u8 = 128;

/// A search area in screenshot (physical) pixels: x, y, width, height.
pub type PhysRegion = [i32; 4];

/// Why a template file gave nothing to search for. Every one means "not
/// found" to a running script; none of them ends a run.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum TemplateError {
    /// No file at that path.
    #[error("template file not found: {0}")]
    Missing(PathBuf),
    /// The file is there but is not an image this build can read.
    #[error("template file {path} could not be read: {reason}")]
    Unreadable {
        /// The file.
        path: PathBuf,
        /// What the decoder said.
        reason: String,
    },
    /// Every pixel is transparent: there is no picture to look for.
    #[error("template file {0} is entirely transparent")]
    Transparent(PathBuf),
}

/// A picture to look for, and which of its pixels count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    image: Image,
    /// `None` for an opaque template, so every template without
    /// transparency takes the ordinary path.
    keep: Option<Vec<bool>>,
}

impl Template {
    /// An opaque template.
    pub fn opaque(image: Image) -> Template {
        Template { image, keep: None }
    }

    /// A template from RGBA bytes: pixels with alpha below 128 do not count.
    /// An alpha channel that keeps everything is ignored; one that keeps
    /// nothing gives `None`.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Template> {
        let image = Image::from_rgba(width, height, rgba).ok()?;
        let keep: Vec<bool> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[_, _, _, a]| *a >= ALPHA_MIN)
            .collect();
        if keep.iter().all(|&k| k) {
            return Some(Template::opaque(image));
        }
        if !keep.iter().any(|&k| k) {
            return None;
        }
        Some(Template {
            image,
            keep: Some(keep),
        })
    }

    /// Read a template file. PNG, JPEG and BMP are read by content, not by
    /// extension.
    pub fn load(path: &Path) -> Result<Template, TemplateError> {
        if !path.is_file() {
            return Err(TemplateError::Missing(path.to_path_buf()));
        }
        let unreadable = |e: &dyn std::fmt::Display| TemplateError::Unreadable {
            path: path.to_path_buf(),
            reason: e.to_string(),
        };
        let reader = image::ImageReader::open(path)
            .map_err(|e| unreadable(&e))?
            .with_guessed_format()
            .map_err(|e| unreadable(&e))?;
        let decoded = reader.decode().map_err(|e| unreadable(&e))?;
        if decoded.color().has_alpha() {
            let rgba = decoded.to_rgba8();
            Template::from_rgba(rgba.width(), rgba.height(), rgba.as_raw())
                .ok_or_else(|| TemplateError::Transparent(path.to_path_buf()))
        } else {
            let rgb = decoded.to_rgb8();
            let (w, h) = (rgb.width(), rgb.height());
            Image::from_rgb(w, h, rgb.into_raw())
                .map(Template::opaque)
                .map_err(|e| unreadable(&e))
        }
    }

    /// The template's pixels (under transparent pixels: whatever the file
    /// held there).
    pub fn image(&self) -> &Image {
        &self.image
    }

    /// Whether some pixels are transparent.
    pub fn is_masked(&self) -> bool {
        self.keep.is_some()
    }
}

/// Where a template was found: its box in screenshot pixels, at the size
/// it was found at, and the score.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Width of the scaled template.
    pub width: i32,
    /// Height of the scaled template.
    pub height: i32,
    /// 0..=1; the correlation coefficient, or the share of agreeing pixels
    /// for flat and masked templates.
    pub score: f64,
    /// The ladder rung it was found at.
    pub scale: f64,
}

impl Match {
    /// The centre of the box, rounded down as the Python engine did.
    pub fn centre(&self) -> (i32, i32) {
        (self.left + self.width / 2, self.top + self.height / 2)
    }
}

/// How to search.
pub struct MatchOptions<'a> {
    /// Ladder of template sizes; empty means [`DEFAULT_SCALES`].
    pub scales: &'a [f64],
    /// Also try in grey when colour finds no near-perfect match, which
    /// rescues a match that a theme's tint spoiled.
    pub grayscale: bool,
    /// Search area in screenshot pixels.
    pub region: Option<PhysRegion>,
    /// Asked before every rung and between the passes; `false` abandons the
    /// search, which then reports nothing rather than a partial best.
    pub keep_going: &'a dyn Fn() -> bool,
}

fn always() -> bool {
    true
}

impl Default for MatchOptions<'_> {
    fn default() -> Self {
        MatchOptions {
            scales: &DEFAULT_SCALES,
            grayscale: true,
            region: None,
            keep_going: &always,
        }
    }
}

/// The part of a `w` x `h` screenshot a region covers, as x0, y0, x1, y1.
/// A region with no area or entirely off the screenshot means the whole
/// screenshot: a search area is an optimisation, and failing it closed
/// would stop a working script from ever matching. Overhang is clipped.
pub fn clip_region(w: u32, h: u32, region: Option<PhysRegion>) -> (u32, u32, u32, u32) {
    let whole = (0, 0, w, h);
    let Some([x, y, rw, rh]) = region else {
        return whole;
    };
    let (x, y, rw, rh) = (i64::from(x), i64::from(y), i64::from(rw), i64::from(rh));
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + rw).min(i64::from(w));
    let y1 = (y + rh).min(i64::from(h));
    if rw <= 0 || rh <= 0 || x1 <= x0 || y1 <= y0 {
        return whole;
    }
    (x0 as u32, y0 as u32, x1 as u32, y1 as u32)
}

/// A stored region (logical virtual-desktop pixels) in screenshot pixels.
/// `desktop` is the logical virtual desktop as x, y, w, h; its x is
/// negative when a monitor sits left of the primary one. `None` when the
/// region has no area after scaling or the desktop has none.
pub fn logical_to_physical(
    region: [i32; 4],
    shot_w: u32,
    shot_h: u32,
    desktop: [i32; 4],
) -> Option<PhysRegion> {
    let [dx, dy, dw, dh] = desktop;
    if dw <= 0 || dh <= 0 {
        return None;
    }
    let sx = f64::from(shot_w) / f64::from(dw);
    let sy = f64::from(shot_h) / f64::from(dh);
    let [lx, ly, lw, lh] = region.map(f64::from);
    // Python's round() is banker's rounding; keep it so a region on a
    // half-pixel boundary lands on the same pixel as before.
    let to_i = |v: f64| {
        v.round_ties_even()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    };
    let px = to_i((lx - f64::from(dx)) * sx);
    let py = to_i((ly - f64::from(dy)) * sy);
    let pw = to_i(lw * sx);
    let ph = to_i(lh * sy);
    if pw <= 0 || ph <= 0 {
        return None;
    }
    Some([px.max(0), py.max(0), pw, ph])
}

/// The best match anywhere in the search area, whatever its score. `None`
/// when nothing could be compared or the search was abandoned.
pub fn best_match(shot: &Image, template: &Template, opts: &MatchOptions<'_>) -> Option<Match> {
    best_match_observed(shot, template, opts, &mut |_| {})
}

/// [`best_match`] at or above `confidence`.
pub fn find(
    shot: &Image,
    template: &Template,
    confidence: f64,
    opts: &MatchOptions<'_>,
) -> Option<Match> {
    best_match(shot, template, opts).filter(|m| m.score >= confidence)
}

/// One template-against-screen comparison, reported to tests that pin how
/// many a search runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Comparison {
    pub grayscale: bool,
    pub scale: f64,
}

pub(crate) fn best_match_observed(
    shot: &Image,
    template: &Template,
    opts: &MatchOptions<'_>,
    seen: &mut dyn FnMut(Comparison),
) -> Option<Match> {
    let (x0, y0, x1, y1) = clip_region(shot.width(), shot.height(), opts.region);
    let scales: &[f64] = if opts.scales.is_empty() {
        &DEFAULT_SCALES
    } else {
        opts.scales
    };
    let tpl = template.image();
    let keep = template.keep.as_deref();
    let colour_needle = Needle {
        data: tpl.as_rgb(),
        w: tpl.width() as usize,
        h: tpl.height() as usize,
        ch: 3,
    };
    // A plain-coloured template IS its colour; in grey any region of the same
    // brightness would answer to it, so there is nothing for grey to rescue.
    let grayscale = opts.grayscale && keep.is_none() && !colour_needle.is_flat();
    let stopped = || !(opts.keep_going)();

    let crop = shot.crop(x0, y0, x1 - x0, y1 - y0)?;
    let pyr = pyramid(Hay::colour(&crop, keep.is_some()));
    let colour = search(
        &pyr,
        colour_needle,
        keep,
        scales,
        opts.keep_going,
        &mut |s| {
            seen(Comparison {
                grayscale: false,
                scale: s,
            })
        },
    );
    // Asked between the passes too: an abandoned pass looks exactly like
    // "not on screen", and must not send the grey pass off after Stop.
    if stopped() {
        return None;
    }
    let colour = colour.ok()?;
    let shift = |m: Option<Match>| {
        m.map(|m| Match {
            left: m.left + x0 as i32,
            top: m.top + y0 as i32,
            ..m
        })
    };
    if !grayscale || colour.is_some_and(|m| m.score >= EARLY_EXIT) {
        return shift(colour);
    }
    let grey_tpl = tpl.to_gray();
    let grey_needle = Needle {
        data: &grey_tpl,
        w: colour_needle.w,
        h: colour_needle.h,
        ch: 1,
    };
    let pyr = pyramid(Hay::grey(&crop));
    let grey = search(&pyr, grey_needle, None, scales, opts.keep_going, &mut |s| {
        seen(Comparison {
            grayscale: true,
            scale: s,
        })
    });
    if stopped() {
        return None;
    }
    let grey = grey.ok()?;
    shift(match (colour, grey) {
        (Some(c), Some(g)) => Some(if c.score >= g.score { c } else { g }),
        (c, g) => c.or(g),
    })
}

/// A template's pixels in the layout the pass works in.
#[derive(Clone, Copy)]
struct Needle<'a> {
    data: &'a [u8],
    w: usize,
    h: usize,
    ch: usize,
}

impl Needle<'_> {
    /// Zero variance in every channel. Measured per channel: a plain blue
    /// button differs between its red, green and blue, and that variation
    /// is not what the coefficient divides by.
    fn is_flat(&self) -> bool {
        let Some(first) = self.data.get(..self.ch) else {
            return true;
        };
        self.data.chunks_exact(self.ch).all(|p| p == first)
    }
}

/// The searched screenshot (or its crop) prepared for one pass.
struct Hay {
    w: usize,
    h: usize,
    ch: usize,
    raw: Vec<u8>,
    samples: Vec<i16>,
    /// Squares of the samples, for the masked path's window energy.
    squares: Vec<i32>,
    /// Per-channel integral of the samples, wrapping: a window sum taken by
    /// wrapping subtraction is exact while the true sum fits in 32 bits,
    /// which it does for any template under sixteen million pixels.
    sum: Vec<u32>,
    /// Integral of the squares over all channels.
    sum_sq: Vec<u64>,
}

impl Hay {
    fn colour(img: &Image, masked: bool) -> Hay {
        Hay::new(
            img.as_rgb().to_vec(),
            img.width() as usize,
            img.height() as usize,
            3,
            masked,
        )
    }

    fn grey(img: &Image) -> Hay {
        Hay::new(
            img.to_gray(),
            img.width() as usize,
            img.height() as usize,
            1,
            false,
        )
    }

    fn new(raw: Vec<u8>, w: usize, h: usize, ch: usize, masked: bool) -> Hay {
        let samples: Vec<i16> = raw.iter().map(|&v| i16::from(v)).collect();
        let (squares, sum, sum_sq) = if masked {
            (
                raw.iter().map(|&v| i32::from(v) * i32::from(v)).collect(),
                Vec::new(),
                Vec::new(),
            )
        } else {
            let (s, q) = integrals(&raw, w, h, ch);
            (Vec::new(), s, q)
        };
        Hay {
            w,
            h,
            ch,
            raw,
            samples,
            squares,
            sum,
            sum_sq,
        }
    }

    /// Per-channel sums and the total of squares over the `tw` x `th`
    /// window at `(x, y)`.
    fn window(&self, x: usize, y: usize, tw: usize, th: usize, s: &mut [i64; 3]) -> i64 {
        let stride = self.w + 1;
        let at = |yy: usize, xx: usize| yy * stride + xx;
        let (a, b, c, d) = (at(y, x), at(y, x + tw), at(y + th, x), at(y + th, x + tw));
        for (k, out) in s.iter_mut().enumerate().take(self.ch) {
            let g = |i: usize| self.sum.get(i * self.ch + k).copied().unwrap_or(0);
            *out = i64::from(
                g(d).wrapping_sub(g(b))
                    .wrapping_sub(g(c))
                    .wrapping_add(g(a)),
            );
        }
        let q = |i: usize| self.sum_sq.get(i).copied().unwrap_or(0);
        (q(d) + q(a)).wrapping_sub(q(b) + q(c)) as i64
    }
}

/// The screen and up to two halvings of it (2x2 averages), for the
/// coarse-to-fine search.
fn pyramid(base: Hay) -> Vec<Hay> {
    let masked = !base.squares.is_empty();
    let mut levels = vec![base];
    for _ in 0..2 {
        let Some(prev) = levels.last() else { break };
        let (w, h, ch) = (prev.w / 2, prev.h / 2, prev.ch);
        if w < PYRAMID_MIN_SIDE || h < PYRAMID_MIN_SIDE {
            break;
        }
        let px = |x: usize, y: usize, c: usize| {
            u32::from(
                prev.raw
                    .get((y * prev.w + x) * ch + c)
                    .copied()
                    .unwrap_or(0),
            )
        };
        let mut raw = Vec::with_capacity(w * h * ch);
        for y in 0..h {
            for x in 0..w {
                for c in 0..ch {
                    let s = px(2 * x, 2 * y, c)
                        + px(2 * x + 1, 2 * y, c)
                        + px(2 * x, 2 * y + 1, c)
                        + px(2 * x + 1, 2 * y + 1, c);
                    raw.push(((s + 2) / 4) as u8);
                }
            }
        }
        let next = Hay::new(raw, w, h, ch, masked);
        levels.push(next);
    }
    levels
}

fn integrals(raw: &[u8], w: usize, h: usize, ch: usize) -> (Vec<u32>, Vec<u64>) {
    let stride = w + 1;
    let mut sum = vec![0u32; stride * (h + 1) * ch];
    let mut sq = vec![0u64; stride * (h + 1)];
    for y in 0..h {
        let mut row_s = [0u32; 3];
        let mut row_q = 0u64;
        for x in 0..w {
            for c in 0..ch {
                let v = raw.get((y * w + x) * ch + c).copied().unwrap_or(0);
                if let Some(r) = row_s.get_mut(c) {
                    *r = r.wrapping_add(u32::from(v));
                }
                row_q += u64::from(v) * u64::from(v);
            }
            let here = (y + 1) * stride + x + 1;
            let above = y * stride + x + 1;
            for (c, r) in row_s.iter().enumerate().take(ch) {
                let up = sum.get(above * ch + c).copied().unwrap_or(0);
                if let Some(o) = sum.get_mut(here * ch + c) {
                    *o = up.wrapping_add(*r);
                }
            }
            let up = sq.get(above).copied().unwrap_or(0);
            if let Some(o) = sq.get_mut(here) {
                *o = up + row_q;
            }
        }
    }
    (sum, sq)
}

/// Which way a pass's raw score ranks positions.
#[derive(Clone, Copy, PartialEq)]
enum Rank {
    Highest,
    Lowest,
}

/// The outcome of one pass: `Err(())` when it was abandoned.
type PassResult = Result<Option<Match>, ()>;

/// One pass over the ladder in one colour mode.
fn search(
    pyr: &[Hay],
    needle: Needle<'_>,
    keep: Option<&[bool]>,
    scales: &[f64],
    keep_going: &dyn Fn() -> bool,
    seen: &mut dyn FnMut(f64),
) -> PassResult {
    let Some(hay) = pyr.first() else {
        return Ok(None);
    };
    if needle.w == 0 || needle.h == 0 {
        return Ok(None);
    }
    // Asked once of the unscaled array actually being matched: scaling a
    // uniform template leaves it uniform.
    let flat = needle.is_flat();
    let mut best: Option<Match> = None;
    for &s in scales {
        if !keep_going() {
            return Err(());
        }
        let tw = (needle.w as f64 * s).round_ties_even() as usize;
        let th = (needle.h as f64 * s).round_ties_even() as usize;
        if tw < MIN_TEMPLATE_PX || th < MIN_TEMPLATE_PX || tw > hay.w || th > hay.h {
            continue;
        }
        let plane = Plane {
            data: needle.data,
            w: needle.w,
            h: needle.h,
            ch: needle.ch,
        };
        let tmpl = resize_for_match(plane, tw, th, s < 1.0);
        let found = match keep {
            Some(k) => {
                let km = resize_mask(k, needle.w, needle.h, tw, th);
                if !km.iter().any(|&b| b) {
                    continue;
                }
                seen(s);
                masked_match(pyr, tmpl, &km, tw, th)
            }
            None if flat => {
                seen(s);
                flat_match(hay, &tmpl, tw, th)
            }
            None => {
                seen(s);
                ccoeff_match(pyr, &tmpl, tw, th)
            }
        };
        if let Some((score, x, y)) = found
            && best.is_none_or(|b| score > b.score)
        {
            best = Some(Match {
                left: x as i32,
                top: y as i32,
                width: tw as i32,
                height: th as i32,
                score,
                scale: s,
            });
        }
        if best.is_some_and(|b| b.score >= EARLY_EXIT) {
            break;
        }
    }
    Ok(best)
}

/// Integer dot products, in the widths the correlation needs.
trait Sample: Copy + Send + Sync {
    fn dot(a: &[Self], b: &[Self]) -> i64;
}

impl Sample for i16 {
    fn dot(a: &[i16], b: &[i16]) -> i64 {
        // Eight independent lanes, each summed over at most 512 products
        // (512 * 2 * 255 * 255 fits an i32 with room to spare), which is the
        // shape LLVM turns into packed multiply-adds.
        let mut total = 0i64;
        for (ca, cb) in a.chunks(4096).zip(b.chunks(4096)) {
            let mut lanes = [0i32; 8];
            let (xa, ra) = ca.as_chunks::<8>();
            let (xb, rb) = cb.as_chunks::<8>();
            for (x, y) in xa.iter().zip(xb) {
                for ((l, &p), &q) in lanes.iter_mut().zip(x).zip(y) {
                    *l += i32::from(p) * i32::from(q);
                }
            }
            let tail: i32 = ra
                .iter()
                .zip(rb)
                .map(|(&p, &q)| i32::from(p) * i32::from(q))
                .sum();
            total += lanes.iter().map(|&l| i64::from(l)).sum::<i64>() + i64::from(tail);
        }
        total
    }
}

impl Sample for i32 {
    fn dot(a: &[i32], b: &[i32]) -> i64 {
        a.iter()
            .zip(b)
            .map(|(&x, &y)| i64::from(x) * i64::from(y))
            .sum()
    }
}

/// Samples of one screen level: `w` pixels a row, `ch` channels each.
#[derive(Clone, Copy)]
struct Grid<'a, T> {
    data: &'a [T],
    w: usize,
    ch: usize,
}

/// A correlation kernel the size of the template.
#[derive(Clone, Copy)]
struct Kern<'a, T> {
    data: &'a [T],
    tw: usize,
    th: usize,
}

/// Sum over the template of template times screen for the window whose
/// top-left is `(x, y)`.
fn correlate_at<T: Sample>(hay: Grid<'_, T>, ker: Kern<'_, T>, x: usize, y: usize) -> i64 {
    let rl = ker.tw * hay.ch;
    let stride = hay.w * hay.ch;
    let mut total = 0i64;
    for ty in 0..ker.th {
        let start = (y + ty) * stride + x * hay.ch;
        if let (Some(win), Some(krow)) = (
            hay.data.get(start..start + rl),
            ker.data.get(ty * rl..(ty + 1) * rl),
        ) {
            total += T::dot(krow, win);
        }
    }
    total
}

/// `acc[x]` = [`correlate_at`] for every `x` of one output row, a
/// template row at a time so each screen row is read while it is in cache.
fn correlate_row<T: Sample>(hay: Grid<'_, T>, ker: Kern<'_, T>, y: usize, acc: &mut [i64]) {
    acc.iter_mut().for_each(|a| *a = 0);
    let ch = hay.ch;
    let rl = ker.tw * ch;
    let stride = hay.w * ch;
    for ty in 0..ker.th {
        let start = (y + ty) * stride;
        let Some(row) = hay.data.get(start..start + stride) else {
            return;
        };
        let Some(krow) = ker.data.get(ty * rl..(ty + 1) * rl) else {
            return;
        };
        for (x, a) in acc.iter_mut().enumerate() {
            if let Some(win) = row.get(x * ch..x * ch + rl) {
                *a += T::dot(krow, win);
            }
        }
    }
}

/// Threads for one scan: a few, because the machine runs other work too.
fn threads_for(rows: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4)
        .min(rows)
        .max(1)
}

/// The score of every window position, row-major. `fill` computes one
/// output row's correlations into the two accumulators.
fn score_map<F, S>(ow: usize, oh: usize, fill: F, score: S) -> Vec<f64>
where
    F: Fn(usize, &mut [i64], &mut [i64]) + Sync,
    S: Fn(usize, usize, i64, i64) -> f64 + Sync,
{
    let mut map = vec![0f64; ow * oh];
    if ow == 0 || oh == 0 {
        return map;
    }
    let n = threads_for(oh);
    let band = oh.div_ceil(n);
    let run = |y0: usize, out: &mut [f64]| {
        let mut acc1 = vec![0i64; ow];
        let mut acc2 = vec![0i64; ow];
        for (dy, row) in out.chunks_exact_mut(ow).enumerate() {
            let y = y0 + dy;
            fill(y, &mut acc1, &mut acc2);
            for (x, ((o, &a), &b)) in row.iter_mut().zip(&acc1).zip(&acc2).enumerate() {
                *o = score(x, y, a, b);
            }
        }
    };
    if n == 1 {
        run(0, &mut map);
    } else {
        std::thread::scope(|sc| {
            for (i, chunk) in map.chunks_mut(band * ow).enumerate() {
                let run = &run;
                sc.spawn(move || run(i * band, chunk));
            }
        });
    }
    map
}

/// The best position in a score map: the first in reading order on a tie,
/// as `minMaxLoc` does.
fn best_in(map: &[f64], ow: usize, rank: Rank) -> Option<(f64, usize, usize)> {
    let mut best: Option<(f64, usize)> = None;
    for (i, &s) in map.iter().enumerate() {
        if best.is_none_or(|(b, _)| rank.better(s, b)) {
            best = Some((s, i));
        }
    }
    best.map(|(s, i)| (s, i % ow.max(1), i / ow.max(1)))
}

impl Rank {
    fn better(self, a: f64, b: f64) -> bool {
        match self {
            Rank::Highest => a > b,
            Rank::Lowest => a < b,
        }
    }
}

/// A template made ready for one way of scoring against one level of the
/// screen.
struct Prepared {
    tw: usize,
    th: usize,
    ch: usize,
    ker: Vec<i16>,
    how: How,
}

enum How {
    /// The correlation coefficient: template sums per channel, `n` times
    /// the template's variance summed over channels, and `n`.
    Ccoeff {
        t_sum: [i128; 3],
        t_var: f64,
        n: i128,
    },
    /// Normalised squared difference over kept pixels; `black` locates by
    /// the screen's energy under the mask instead (see `masked_match`).
    Masked {
        mask: Vec<i32>,
        t_sq: i64,
        black: bool,
    },
}

impl Prepared {
    /// `None` when the template has no variance: the coefficient is then
    /// undefined and the flat path applies.
    fn ccoeff(tmpl: &[u8], tw: usize, th: usize, ch: usize) -> Option<Prepared> {
        let n = (tw * th) as i128;
        let mut t_sum = [0i128; 3];
        let mut t_sq = [0i128; 3];
        for px in tmpl.chunks_exact(ch) {
            for ((s, q), &v) in t_sum.iter_mut().zip(t_sq.iter_mut()).zip(px) {
                *s += i128::from(v);
                *q += i128::from(v) * i128::from(v);
            }
        }
        let t_var: i128 = t_sum
            .iter()
            .zip(&t_sq)
            .take(ch)
            .map(|(s, q)| n * q - s * s)
            .sum();
        if t_var == 0 {
            return None;
        }
        Some(Prepared {
            tw,
            th,
            ch,
            ker: tmpl.iter().map(|&v| i16::from(v)).collect(),
            how: How::Ccoeff {
                t_sum,
                t_var: t_var as f64,
                n,
            },
        })
    }

    fn masked(
        tmpl: &[u8],
        keep: &[bool],
        tw: usize,
        th: usize,
        ch: usize,
        black: bool,
    ) -> Prepared {
        let mut ker = vec![0i16; tw * th * ch];
        let mut mask = vec![0i32; tw * th * ch];
        let mut t_sq = 0i64;
        for (i, (px, &k)) in tmpl.chunks_exact(ch).zip(keep).enumerate() {
            if !k {
                continue;
            }
            for (c, &v) in px.iter().enumerate() {
                if let (Some(kv), Some(mv)) = (ker.get_mut(i * ch + c), mask.get_mut(i * ch + c)) {
                    *kv = i16::from(v);
                    *mv = 1;
                }
                t_sq += i64::from(v) * i64::from(v);
            }
        }
        Prepared {
            tw,
            th,
            ch,
            ker,
            how: How::Masked { mask, t_sq, black },
        }
    }

    fn rank(&self) -> Rank {
        match self.how {
            How::Ccoeff { .. } => Rank::Highest,
            How::Masked { .. } => Rank::Lowest,
        }
    }

    fn out_size(&self, hay: &Hay) -> (usize, usize) {
        (
            (hay.w + 1).saturating_sub(self.tw),
            (hay.h + 1).saturating_sub(self.th),
        )
    }

    /// The score at `(x, y)` from its correlations.
    fn score(&self, hay: &Hay, x: usize, y: usize, cross: i64, energy: i64) -> f64 {
        match &self.how {
            How::Ccoeff { t_sum, t_var, n } => {
                let mut s = [0i64; 3];
                let q = hay.window(x, y, self.tw, self.th, &mut s);
                let mut num = n * i128::from(cross);
                let mut w_var = n * i128::from(q);
                for (ts, &ws) in t_sum.iter().zip(&s).take(self.ch) {
                    num -= ts * i128::from(ws);
                    w_var -= i128::from(ws) * i128::from(ws);
                }
                if w_var <= 0 {
                    // A flat window: OpenCV scores it 0, and so must this,
                    // or a black panel would tie with the real match.
                    return 0.0;
                }
                (num as f64 / (t_var * w_var as f64).sqrt()).clamp(-1.0, 1.0)
            }
            How::Masked { t_sq, black, .. } => {
                if *black {
                    return energy as f64;
                }
                let den = ((*t_sq as f64) * (energy as f64)).sqrt();
                if den > 0.0 && den.is_finite() {
                    (energy - 2 * cross + t_sq) as f64 / den
                } else {
                    // Undefined positions (a black area under the mask) must
                    // not win the minimum over the one real match.
                    1e9
                }
            }
        }
    }

    fn kern<'a, T>(&self, data: &'a [T]) -> Kern<'a, T> {
        Kern {
            data,
            tw: self.tw,
            th: self.th,
        }
    }

    fn map(&self, hay: &Hay) -> Vec<f64> {
        let (ow, oh) = self.out_size(hay);
        let samples = Grid {
            data: &hay.samples[..],
            w: hay.w,
            ch: self.ch,
        };
        let fill = |y: usize, a: &mut [i64], b: &mut [i64]| {
            correlate_row(samples, self.kern(&self.ker), y, a);
            if let How::Masked { mask, .. } = &self.how {
                let squares = Grid {
                    data: &hay.squares[..],
                    w: hay.w,
                    ch: self.ch,
                };
                correlate_row(squares, self.kern(mask), y, b);
            }
        };
        score_map(ow, oh, fill, |x, y, a, b| self.score(hay, x, y, a, b))
    }

    fn at(&self, hay: &Hay, x: usize, y: usize) -> f64 {
        let samples = Grid {
            data: &hay.samples[..],
            w: hay.w,
            ch: self.ch,
        };
        let cross = correlate_at(samples, self.kern(&self.ker), x, y);
        let energy = match &self.how {
            How::Masked { mask, .. } => {
                let squares = Grid {
                    data: &hay.squares[..],
                    w: hay.w,
                    ch: self.ch,
                };
                correlate_at(squares, self.kern(mask), x, y)
            }
            How::Ccoeff { .. } => 0,
        };
        self.score(hay, x, y, cross, energy)
    }
}

/// Below this many multiply-adds a scan is cheap enough to do exhaustively.
const PYRAMID_MIN_WORK: f64 = 5e7;
/// The smallest template side a coarse level may have.
const PYRAMID_MIN_SIDE: usize = 12;
/// A coarse level is used only while halving keeps this share of the
/// template's variance: a template whose detail is finer than two pixels
/// (dither, hairlines) loses it, and is searched exhaustively instead.
const PYRAMID_KEEP_VARIANCE: f64 = 0.5;
/// Candidate positions carried from each coarse level to the next.
const PYRAMID_CANDIDATES: usize = 48;
/// How far around a carried candidate the finer level looks, in its pixels.
const PYRAMID_REACH: i64 = 2;

/// Population variance per pixel, summed over channels, of the kept pixels.
fn variance(tmpl: &[u8], keep: Option<&[bool]>, ch: usize) -> f64 {
    let mut n = 0f64;
    let mut sum = [0f64; 3];
    let mut sq = 0f64;
    for (i, px) in tmpl.chunks_exact(ch).enumerate() {
        if keep.is_some_and(|k| !k.get(i).copied().unwrap_or(false)) {
            continue;
        }
        n += 1.0;
        for (s, &v) in sum.iter_mut().zip(px) {
            *s += f64::from(v);
            sq += f64::from(v) * f64::from(v);
        }
    }
    if n == 0.0 {
        return 0.0;
    }
    sq / n - sum.iter().map(|s| (s / n) * (s / n)).sum::<f64>()
}

/// Halve a template (2x2 averages, a trailing odd row or column dropped)
/// and its mask (a coarse pixel is kept only if all four are).
fn halve(
    tmpl: &[u8],
    keep: Option<&[bool]>,
    w: usize,
    h: usize,
    ch: usize,
) -> (Vec<u8>, Option<Vec<bool>>, usize, usize) {
    let (cw, chh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity(cw * chh * ch);
    let mut mask = keep.map(|_| Vec::with_capacity(cw * chh));
    let px = |x: usize, y: usize, c: usize| {
        u32::from(tmpl.get((y * w + x) * ch + c).copied().unwrap_or(0))
    };
    let kp = |x: usize, y: usize| keep.is_none_or(|k| k.get(y * w + x).copied().unwrap_or(false));
    for y in 0..chh {
        for x in 0..cw {
            for c in 0..ch {
                let s = px(2 * x, 2 * y, c)
                    + px(2 * x + 1, 2 * y, c)
                    + px(2 * x, 2 * y + 1, c)
                    + px(2 * x + 1, 2 * y + 1, c);
                out.push(((s + 2) / 4) as u8);
            }
            if let Some(m) = mask.as_mut() {
                m.push(
                    kp(2 * x, 2 * y)
                        && kp(2 * x + 1, 2 * y)
                        && kp(2 * x, 2 * y + 1)
                        && kp(2 * x + 1, 2 * y + 1),
                );
            }
        }
    }
    (out, mask, cw, chh)
}

/// One template at every level the search will use, finest first.
struct Ladder {
    levels: Vec<Prepared>,
}

impl Ladder {
    /// The levels worth using for this template on this screen. An exact
    /// exhaustive scan when the work is small or the template's detail is
    /// too fine to survive halving.
    fn build(pyr: &[Hay], finest: Prepared, tmpl: &[u8], keep: Option<&[bool]>) -> Ladder {
        let (ow, oh) = pyr.first().map_or((0, 0), |h| finest.out_size(h));
        let work = (ow * oh) as f64 * (finest.tw * finest.th * finest.ch) as f64;
        let black = matches!(finest.how, How::Masked { black: true, .. });
        let mut levels = vec![finest];
        if work < PYRAMID_MIN_WORK || black {
            return Ladder { levels };
        }
        let ch = pyr.first().map_or(3, |h| h.ch);
        let full_var = variance(tmpl, keep, ch);
        let (mut data, mut mask) = (tmpl.to_vec(), keep.map(<[bool]>::to_vec));
        let (mut w, mut h) = (
            levels.first().map_or(0, |p| p.tw),
            levels.first().map_or(0, |p| p.th),
        );
        for hay in pyr.iter().skip(1) {
            let (d, m, cw, chh) = halve(&data, mask.as_deref(), w, h, ch);
            if cw < PYRAMID_MIN_SIDE || chh < PYRAMID_MIN_SIDE || cw > hay.w || chh > hay.h {
                break;
            }
            if variance(&d, m.as_deref(), ch) < PYRAMID_KEEP_VARIANCE * full_var {
                break;
            }
            let prepared = match m.as_deref() {
                Some(mk) if !mk.iter().any(|&k| k) => break,
                Some(mk) => Prepared::masked(&d, mk, cw, chh, ch, false),
                None => match Prepared::ccoeff(&d, cw, chh, ch) {
                    Some(p) => p,
                    None => break,
                },
            };
            levels.push(prepared);
            (data, mask, w, h) = (d, m, cw, chh);
        }
        Ladder { levels }
    }

    /// The best position at the finest level.
    fn locate(&self, pyr: &[Hay]) -> Option<(f64, usize, usize)> {
        let top = self.levels.len().checked_sub(1)?;
        let (coarsest, hay) = (self.levels.get(top)?, pyr.get(top)?);
        let (ow, _) = coarsest.out_size(hay);
        let map = coarsest.map(hay);
        if top == 0 {
            return best_in(&map, ow, coarsest.rank());
        }
        let mut cands = extrema(&map, ow, coarsest.rank());
        for level in (0..top).rev() {
            let (p, hay) = (self.levels.get(level)?, pyr.get(level)?);
            let (ow, oh) = p.out_size(hay);
            let mut seen = std::collections::HashSet::new();
            let mut scored = Vec::new();
            for &(_, cx, cy) in &cands {
                for dy in -PYRAMID_REACH..=PYRAMID_REACH {
                    for dx in -PYRAMID_REACH..=PYRAMID_REACH {
                        let x = 2 * cx as i64 + dx;
                        let y = 2 * cy as i64 + dy;
                        if x < 0 || y < 0 || x >= ow as i64 || y >= oh as i64 {
                            continue;
                        }
                        let (x, y) = (x as usize, y as usize);
                        if seen.insert((y, x)) {
                            scored.push((p.at(hay, x, y), x, y));
                        }
                    }
                }
            }
            let rank = p.rank();
            // Reading order first, so that a stable sort by score keeps the
            // earliest of equal scores in front, as an exhaustive scan would.
            scored.sort_by_key(|&(_, x, y)| (y, x));
            scored.sort_by(|a, b| match rank {
                Rank::Highest => b.0.total_cmp(&a.0),
                Rank::Lowest => a.0.total_cmp(&b.0),
            });
            scored.truncate(PYRAMID_CANDIDATES);
            cands = scored;
        }
        cands.first().copied()
    }
}

/// The best local extrema of a score map (ties to neighbours count), best
/// first, at most [`PYRAMID_CANDIDATES`].
fn extrema(map: &[f64], ow: usize, rank: Rank) -> Vec<(f64, usize, usize)> {
    let oh = map.len() / ow.max(1);
    let at = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= ow as i64 || y >= oh as i64 {
            None
        } else {
            map.get(y as usize * ow + x as usize).copied()
        }
    };
    let mut out = Vec::new();
    for y in 0..oh {
        for x in 0..ow {
            let Some(s) = at(x as i64, y as i64) else {
                continue;
            };
            let peak = (-1..=1).all(|dy| {
                (-1..=1)
                    .all(|dx| at(x as i64 + dx, y as i64 + dy).is_none_or(|n| !rank.better(n, s)))
            });
            if peak {
                out.push((s, x, y));
            }
        }
    }
    out.sort_by(|a, b| match rank {
        Rank::Highest => b.0.total_cmp(&a.0),
        Rank::Lowest => a.0.total_cmp(&b.0),
    });
    out.truncate(PYRAMID_CANDIDATES);
    out
}

/// The ordinary path: the correlation coefficient of mean-subtracted
/// template and window, summed over channels, in exact integer arithmetic
/// until the final division.
fn ccoeff_match(pyr: &[Hay], tmpl: &[u8], tw: usize, th: usize) -> Option<(f64, usize, usize)> {
    let hay = pyr.first()?;
    match Prepared::ccoeff(tmpl, tw, th, hay.ch) {
        Some(p) => Ladder::build(pyr, p, tmpl, None).locate(pyr),
        // Detail averaged away by shrinking: the coefficient is undefined
        // here exactly as for a template that was flat to begin with.
        None => flat_match(hay, tmpl, tw, th),
    }
}

/// A uniform template: found where normalised squared difference is least,
/// then scored by how much of the box really is that colour, because squared
/// difference normalises by the screen's own energy and rates a colour that
/// is nowhere on screen 0.98.
fn flat_match(hay: &Hay, tmpl: &[u8], tw: usize, th: usize) -> Option<(f64, usize, usize)> {
    let ch = hay.ch;
    let colour: Vec<i64> = tmpl.get(..ch)?.iter().map(|&v| i64::from(v)).collect();
    let n = (tw * th) as i64;
    let t_sq = n * colour.iter().map(|c| c * c).sum::<i64>();
    let (ow, oh) = (hay.w - tw + 1, hay.h - th + 1);
    let score = |x: usize, y: usize, _: i64, _: i64| {
        let mut s = [0i64; 3];
        let q = hay.window(x, y, tw, th, &mut s);
        let cross: i64 = colour.iter().zip(s).map(|(c, s)| c * s).sum();
        let num = (q - 2 * cross + t_sq) as f64;
        let t = ((q as f64) * (t_sq as f64)).sqrt();
        // OpenCV's guard: a ratio it cannot form is the worst score.
        if t > 0.0 && num < t { num / t } else { 1.0 }
    };
    let map = score_map(ow, oh, |_, _, _| {}, score);
    let (_, x, y) = best_in(&map, ow, Rank::Lowest)?;
    Some((agreement(hay, tmpl, tw, th, x, y, None), x, y))
}

/// A template with transparent pixels: normalised squared difference over
/// the kept pixels only, then scored by agreement over those pixels. The
/// correlation coefficient cannot be masked usefully (OpenCV returns NaN),
/// and plain correlation cannot reject anything.
fn masked_match(
    pyr: &[Hay],
    mut tmpl: Vec<u8>,
    keep: &[bool],
    tw: usize,
    th: usize,
) -> Option<(f64, usize, usize)> {
    let hay = pyr.first()?;
    let ch = hay.ch;
    // A black cut-out has no energy under its mask, so the normalised ratio
    // is 0/0 everywhere, and at the true match the screen has none either.
    // Squared difference against black is just the screen's energy under the
    // mask, so that is what locates it. The kept pixels are still lifted one
    // level off zero for scoring, as the Python engine did; a tolerance of
    // twelve cannot notice it.
    let kept_black = tmpl
        .chunks_exact(ch)
        .zip(keep)
        .filter(|(_, k)| **k)
        .all(|(px, _)| px.iter().all(|&v| v == 0));
    if kept_black {
        for (px, _) in tmpl.chunks_exact_mut(ch).zip(keep).filter(|(_, k)| **k) {
            px.iter_mut().for_each(|v| *v = 1);
        }
    }
    let p = Prepared::masked(&tmpl, keep, tw, th, ch, kept_black);
    let (_, x, y) = Ladder::build(pyr, p, &tmpl, Some(keep)).locate(pyr)?;
    Some((agreement(hay, &tmpl, tw, th, x, y, Some(keep)), x, y))
}

/// The share of (kept) template pixels whose every channel is within
/// [`FLAT_TOL`] of the screen under it.
fn agreement(
    hay: &Hay,
    tmpl: &[u8],
    tw: usize,
    th: usize,
    x: usize,
    y: usize,
    keep: Option<&[bool]>,
) -> f64 {
    let ch = hay.ch;
    if x + tw > hay.w || y + th > hay.h {
        return 0.0;
    }
    let mut counted = 0u64;
    let mut close = 0u64;
    for ty in 0..th {
        for tx in 0..tw {
            let i = ty * tw + tx;
            if keep.is_some_and(|k| !k.get(i).copied().unwrap_or(false)) {
                continue;
            }
            counted += 1;
            let h0 = ((y + ty) * hay.w + x + tx) * ch;
            let same = (0..ch).all(|c| {
                let a = i32::from(hay.raw.get(h0 + c).copied().unwrap_or(0));
                let b = i32::from(tmpl.get(i * ch + c).copied().unwrap_or(0));
                (a - b).abs() <= FLAT_TOL
            });
            if same {
                close += 1;
            }
        }
    }
    if counted == 0 {
        0.0
    } else {
        close as f64 / counted as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatness_is_measured_per_channel() {
        // T325: a plain blue is flat although its channels differ.
        let blue = Image::filled(40, 20, [40, 90, 200]);
        let n = |img: &Image| {
            Needle {
                data: img.as_rgb(),
                w: 40,
                h: 20,
                ch: 3,
            }
            .is_flat()
        };
        assert!(n(&blue));
        assert!(n(&Image::filled(40, 20, [128, 128, 128])));
        let mut textured = blue.clone();
        textured.put_pixel(3, 4, [41, 90, 200]);
        assert!(!n(&textured));
    }

    #[test]
    fn clip_region_rules() {
        assert_eq!(clip_region(400, 300, None), (0, 0, 400, 300));
        assert_eq!(
            clip_region(400, 300, Some([10, 10, 0, 0])),
            (0, 0, 400, 300)
        );
        assert_eq!(
            clip_region(400, 300, Some([5000, 5000, 10, 10])),
            (0, 0, 400, 300)
        );
        assert_eq!(
            clip_region(400, 300, Some([-500, -500, 100, 100])),
            (0, 0, 400, 300)
        );
        assert_eq!(
            clip_region(400, 300, Some([240, 170, 9000, 9000])),
            (240, 170, 400, 300)
        );
        assert_eq!(
            clip_region(400, 300, Some([-20, -20, 50, 50])),
            (0, 0, 30, 30)
        );
    }

    #[test]
    fn logical_regions_map_onto_the_grab_with_a_negative_origin() {
        // A 1920 px monitor left of the primary: the desktop starts at -1920.
        let desk = [-1920, 0, 3840, 1080];
        assert_eq!(
            logical_to_physical([-1800, 100, 200, 50], 3840, 1080, desk),
            Some([120, 100, 200, 50])
        );
        // At 150 % the grab is bigger than the logical desktop.
        assert_eq!(
            logical_to_physical([-1800, 100, 200, 50], 5760, 1620, desk),
            Some([180, 150, 300, 75])
        );
        assert_eq!(logical_to_physical([0, 0, 0, 10], 3840, 1080, desk), None);
        assert_eq!(
            logical_to_physical([-3000, -50, 10, 10], 3840, 1080, desk),
            Some([0, 0, 10, 10])
        );
    }

    #[test]
    fn integer_dot_products_agree_with_the_long_way() {
        let a: Vec<i16> = (0..5000).map(|i| (i % 256) as i16).collect();
        let b: Vec<i16> = (0..5000).map(|i| ((i * 7) % 256) as i16).collect();
        let long: i64 = a
            .iter()
            .zip(&b)
            .map(|(&x, &y)| i64::from(x) * i64::from(y))
            .sum();
        assert_eq!(i16::dot(&a, &b), long);
    }

    /// The red patch with yellow dots on a black screen (the region tests'
    /// haystack), and a green-and-magenta stranger that is nowhere on it.
    fn haystack() -> (Image, Template, Template) {
        let mut patch = Image::filled(24, 18, [220, 30, 30]);
        for x in (0..24).step_by(6) {
            for y in (0..18).step_by(6) {
                patch.put_pixel(x, y, [250, 250, 40]);
            }
        }
        let mut shot = Image::filled(400, 300, [0, 0, 0]);
        shot.paste(&patch, 260, 190);
        let mut stranger = Image::filled(20, 16, [10, 200, 90]);
        for x in (0..20).step_by(4) {
            stranger.put_pixel(x, x % 16, [250, 0, 250]);
        }
        (shot, Template::opaque(patch), Template::opaque(stranger))
    }

    fn comparisons(
        shot: &Image,
        tpl: &Template,
        opts: &MatchOptions<'_>,
    ) -> (Option<Match>, Vec<Comparison>) {
        let mut seen = Vec::new();
        let m = best_match_observed(shot, tpl, opts, &mut |c| seen.push(c));
        (m, seen)
    }

    #[test]
    fn a_perfect_match_stops_instead_of_searching_every_scale() {
        // T340
        let (shot, patch, _) = haystack();
        let (m, seen) = comparisons(&shot, &patch, &MatchOptions::default());
        assert!(m.is_some_and(|m| m.score >= EARLY_EXIT));
        assert_eq!(seen.len(), 1, "{seen:?}");
    }

    #[test]
    fn a_poor_match_still_searches_everything() {
        // T341: every rung, in colour and again in grey.
        let (shot, _, stranger) = haystack();
        let (m, seen) = comparisons(&shot, &stranger, &MatchOptions::default());
        assert!(m.is_none_or(|m| m.score < EARLY_EXIT));
        assert!(seen.len() > 12, "{}", seen.len());
        assert!(
            seen.iter().any(|c| c.grayscale),
            "the grey pass was skipped"
        );
        assert_eq!(seen.len(), 2 * DEFAULT_SCALES.len());
    }

    #[test]
    fn stopping_between_the_colour_and_grey_passes_is_noticed() {
        // T346: keep_going says yes once per rung of the colour pass and no
        // after it; the grey pass must not start.
        let (shot, _, stranger) = haystack();
        let n = std::cell::Cell::new(0usize);
        let stop_after_colour = || {
            n.set(n.get() + 1);
            n.get() <= DEFAULT_SCALES.len()
        };
        let opts = MatchOptions {
            keep_going: &stop_after_colour,
            ..MatchOptions::default()
        };
        let (m, seen) = comparisons(&shot, &stranger, &opts);
        assert!(m.is_none());
        assert!(
            seen.iter().all(|c| !c.grayscale),
            "grey ran after Stop: {seen:?}"
        );
        assert!(!seen.is_empty());
    }

    #[test]
    fn flat_and_masked_templates_get_no_grey_pass() {
        // Spec 4.4 step 2.
        let (shot, _, _) = haystack();
        let flat = Template::opaque(Image::filled(20, 16, [125, 125, 125]));
        let (_, seen) = comparisons(&shot, &flat, &MatchOptions::default());
        assert!(seen.iter().all(|c| !c.grayscale));
        assert_eq!(seen.len(), DEFAULT_SCALES.len());
    }

    /// A screen of overlapping coloured blocks with a little noise: the
    /// kind of detail a UI has, at the sizes it has it.
    fn blocks(w: u32, h: u32, seed: u64) -> Image {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move |m: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % m.max(1)
        };
        let mut img = Image::filled(w, h, [30, 32, 38]);
        for _ in 0..(w * h / 900) {
            let (bx, by) = (next(u64::from(w)) as i64, next(u64::from(h)) as i64);
            let (bw, bh) = (4 + next(40) as i64, 4 + next(30) as i64);
            let c = [next(256) as u8, next(256) as u8, next(256) as u8];
            for y in by..by + bh {
                for x in bx..bx + bw {
                    img.put_pixel(x, y, c);
                }
            }
        }
        let rgb: Vec<u8> = img
            .as_rgb()
            .iter()
            .map(|&v| (i32::from(v) + next(7) as i32 - 3).clamp(0, 255) as u8)
            .collect();
        Image::from_rgb(w, h, rgb).unwrap()
    }

    fn exhaustive(pyr: &[Hay], tmpl: &[u8], tw: usize, th: usize) -> Option<(f64, usize, usize)> {
        let hay = &pyr[0];
        let p = Prepared::ccoeff(tmpl, tw, th, hay.ch)?;
        let (ow, _) = p.out_size(hay);
        best_in(&p.map(hay), ow, p.rank())
    }

    #[test]
    fn the_coarse_to_fine_search_finds_the_same_peak_as_the_exhaustive_one() {
        let mut used_pyramid = 0;
        for case in 0..14u64 {
            let shot = blocks(360, 260, 100 + case);
            let (tw, th) = (36 + (case as u32 * 7) % 40, 28 + (case as u32 * 5) % 30);
            let (x, y) = (
                (case as u32 * 53) % (360 - tw),
                (case as u32 * 37) % (260 - th),
            );
            let mut tpl = shot.crop(x, y, tw, th).unwrap();
            // Every other case: the template at another size than on screen,
            // so the peak is a rung's resample, not an exact copy.
            if case % 2 == 1 {
                tpl = tpl
                    .resize_lanczos(tw * 4 / 5, th * 4 / 5)
                    .resize_lanczos(tw, th);
            }
            for grey in [false, true] {
                let pyr = if grey {
                    pyramid(Hay::grey(&shot))
                } else {
                    pyramid(Hay::colour(&shot, false))
                };
                let data = if grey {
                    tpl.to_gray()
                } else {
                    tpl.as_rgb().to_vec()
                };
                let (tw, th) = (tw as usize, th as usize);
                let p = Prepared::ccoeff(&data, tw, th, pyr[0].ch).unwrap();
                let ladder = Ladder::build(&pyr, p, &data, None);
                if ladder.levels.len() > 1 {
                    used_pyramid += 1;
                }
                let fast = ladder.locate(&pyr).unwrap();
                let full = exhaustive(&pyr, &data, tw, th).unwrap();
                assert_eq!(
                    (fast.1, fast.2),
                    (full.1, full.2),
                    "case {case} grey {grey}"
                );
                assert_eq!(fast.0, full.0, "case {case} grey {grey}");
            }
        }
        assert!(
            used_pyramid >= 20,
            "only {used_pyramid} searches went coarse-to-fine"
        );
    }

    #[test]
    fn fine_detail_is_searched_exhaustively() {
        // One-pixel dither halves to nearly flat: no coarse level for it.
        let shot = blocks(360, 260, 7);
        let mut tpl = Vec::new();
        for y in 0..40 {
            for x in 0..60 {
                let v = if (x + y) % 2 == 0 { 40 } else { 200 };
                tpl.extend_from_slice(&[v, v, v]);
            }
        }
        let pyr = pyramid(Hay::colour(&shot, false));
        let p = Prepared::ccoeff(&tpl, 60, 40, 3).unwrap();
        assert_eq!(Ladder::build(&pyr, p, &tpl, None).levels.len(), 1);
    }
}
