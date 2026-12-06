// SPDX-License-Identifier: GPL-3.0-or-later
//! Resampling: the three filters the matcher scales templates with, and the
//! Lanczos filter the OCR path enlarges and shrinks screenshots with.
//!
//! Every filter works on interleaved 8-bit samples with `ch` channels, so the
//! same code scales an RGB template and its grey copy. Each is separable:
//! one pass along rows into `f32`, one down columns back to bytes.

/// Pixel data with its geometry: `w * h * ch` bytes, row-major.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane<'a> {
    pub data: &'a [u8],
    pub w: usize,
    pub h: usize,
    pub ch: usize,
}

/// One output sample's taps: the first source index and the weights.
struct Taps {
    start: usize,
    weights: Vec<f32>,
}

/// Separable resample with per-axis tap tables.
fn apply(src: Plane<'_>, dw: usize, dh: usize, xt: &[Taps], yt: &[Taps]) -> Vec<u8> {
    let ch = src.ch;
    let rowlen = dw * ch;
    if src.w == 0 || src.h == 0 || rowlen == 0 || dh == 0 {
        return vec![0u8; rowlen * dh];
    }
    // Rows first, into f32 so the second pass rounds only once.
    let mut mid = vec![0f32; rowlen * src.h];
    for (row, out) in src
        .data
        .chunks_exact(src.w * ch)
        .zip(mid.chunks_exact_mut(rowlen))
    {
        for (t, o) in xt.iter().zip(out.chunks_exact_mut(ch)) {
            let span = row
                .get(t.start * ch..(t.start + t.weights.len()) * ch)
                .unwrap_or(&[]);
            for (w, px) in t.weights.iter().zip(span.chunks_exact(ch)) {
                for (acc, &v) in o.iter_mut().zip(px) {
                    *acc += w * f32::from(v);
                }
            }
        }
    }
    let mut dst = vec![0u8; rowlen * dh];
    let mut acc = vec![0f32; rowlen];
    for (t, out) in yt.iter().zip(dst.chunks_exact_mut(rowlen)) {
        acc.iter_mut().for_each(|a| *a = 0.0);
        for (k, &w) in t.weights.iter().enumerate() {
            let r = t.start + k;
            let srow = mid.get(r * rowlen..(r + 1) * rowlen).unwrap_or(&[]);
            for (a, &v) in acc.iter_mut().zip(srow) {
                *a += w * v;
            }
        }
        for (o, &a) in out.iter_mut().zip(&acc) {
            *o = a.round().clamp(0.0, 255.0) as u8;
        }
    }
    dst
}

/// OpenCV `INTER_LINEAR`: half-pixel centres, edge samples clamped.
fn linear_taps(src: usize, dst: usize) -> Vec<Taps> {
    let scale = src as f64 / dst as f64;
    (0..dst)
        .map(|d| {
            let f = (d as f64 + 0.5) * scale - 0.5;
            let mut s = f.floor();
            let mut frac = f - s;
            if s < 0.0 {
                s = 0.0;
                frac = 0.0;
            }
            let s = s as usize;
            if s + 1 >= src {
                Taps {
                    start: src.saturating_sub(1),
                    weights: vec![1.0],
                }
            } else {
                Taps {
                    start: s,
                    weights: vec![(1.0 - frac) as f32, frac as f32],
                }
            }
        })
        .collect()
}

/// OpenCV `INTER_AREA` when shrinking: each output sample is the average of
/// the source samples its footprint covers, partial ones weighted by how
/// much of them it covers.
fn area_taps(src: usize, dst: usize) -> Vec<Taps> {
    let scale = src as f64 / dst as f64;
    (0..dst)
        .map(|d| {
            let lo = d as f64 * scale;
            let hi = ((d + 1) as f64 * scale).min(src as f64);
            let first = lo.floor() as usize;
            let last = (hi.ceil() as usize).min(src).max(first + 1);
            let weights = (first..last)
                .map(|s| {
                    let a = (s as f64).max(lo);
                    let b = ((s + 1) as f64).min(hi);
                    ((b - a).max(0.0) / (hi - lo)) as f32
                })
                .collect();
            Taps {
                start: first,
                weights,
            }
        })
        .collect()
}

/// Pillow's Lanczos-3 taps, widened by the shrink factor when shrinking so
/// it filters instead of aliasing.
fn lanczos_taps(src: usize, dst: usize) -> Vec<Taps> {
    fn sinc(x: f64) -> f64 {
        if x == 0.0 {
            1.0
        } else {
            let px = std::f64::consts::PI * x;
            px.sin() / px
        }
    }
    fn lanczos(x: f64) -> f64 {
        if (-3.0..3.0).contains(&x) {
            sinc(x) * sinc(x / 3.0)
        } else {
            0.0
        }
    }
    let scale = src as f64 / dst as f64;
    let filterscale = scale.max(1.0);
    let support = 3.0 * filterscale;
    (0..dst)
        .map(|d| {
            let center = (d as f64 + 0.5) * scale;
            let xmin = ((center - support + 0.5).floor().max(0.0)) as usize;
            let xmax = ((center + support + 0.5).floor() as usize).min(src);
            let xmax = xmax.max(xmin + 1).min(src.max(1));
            let mut w: Vec<f64> = (xmin..xmax)
                .map(|x| lanczos((x as f64 - center + 0.5) / filterscale))
                .collect();
            let total: f64 = w.iter().sum();
            if total != 0.0 {
                for v in &mut w {
                    *v /= total;
                }
            }
            Taps {
                start: xmin,
                weights: w.into_iter().map(|v| v as f32).collect(),
            }
        })
        .collect()
}

/// Scale with `INTER_AREA` (shrinking) or `INTER_LINEAR` (growing), the
/// pair the Python matcher picked by whether the scale was below 1.
pub(crate) fn resize_for_match(src: Plane<'_>, dw: usize, dh: usize, shrinking: bool) -> Vec<u8> {
    if dw == src.w && dh == src.h {
        return src.data.to_vec();
    }
    let (xt, yt) = if shrinking {
        (area_taps(src.w, dw), area_taps(src.h, dh))
    } else {
        (linear_taps(src.w, dw), linear_taps(src.h, dh))
    };
    apply(src, dw, dh, &xt, &yt)
}

/// Scale with Lanczos-3, as Pillow's `Image.LANCZOS`.
pub(crate) fn resize_lanczos(src: Plane<'_>, dw: usize, dh: usize) -> Vec<u8> {
    if dw == src.w && dh == src.h {
        return src.data.to_vec();
    }
    apply(
        src,
        dw,
        dh,
        &lanczos_taps(src.w, dw),
        &lanczos_taps(src.h, dh),
    )
}

/// Nearest-neighbour for a yes/no mask: smoothing it would invent
/// half-transparent pixels at every edge of the shape.
pub(crate) fn resize_mask(src: &[bool], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<bool> {
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let sy = ((y * sh) / dh.max(1)).min(sh.saturating_sub(1));
        for x in 0..dw {
            let sx = ((x * sw) / dw.max(1)).min(sw.saturating_sub(1));
            out.push(src.get(sy * sw + sx).copied().unwrap_or(false));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(data: &[u8], w: usize, h: usize) -> Plane<'_> {
        Plane { data, w, h, ch: 1 }
    }

    #[test]
    fn a_flat_image_stays_flat_under_every_filter() {
        // The flat-template path relies on a uniform template staying uniform
        // at every rung.
        let src = vec![77u8; 30 * 20];
        for (dw, dh) in [(15, 10), (45, 30), (22, 13), (37, 29)] {
            for out in [
                resize_for_match(plane(&src, 30, 20), dw, dh, dw < 30),
                resize_lanczos(plane(&src, 30, 20), dw, dh),
            ] {
                assert_eq!(out.len(), dw * dh);
                assert!(out.iter().all(|&v| v == 77), "{dw}x{dh}");
            }
        }
    }

    #[test]
    fn area_halving_averages_pairs() {
        let src = [0u8, 100, 200, 250];
        let out = resize_for_match(plane(&src, 4, 1), 2, 1, true);
        assert_eq!(out, vec![50, 225]);
    }

    #[test]
    fn linear_doubling_interpolates_with_half_pixel_centres() {
        let src = [0u8, 100];
        let out = resize_for_match(plane(&src, 2, 1), 4, 1, false);
        assert_eq!(out, vec![0, 25, 75, 100]);
    }

    #[test]
    fn nearest_mask_keeps_its_shape() {
        let m = [true, false, false, true];
        let out = resize_mask(&m, 2, 2, 4, 4);
        assert_eq!(out.iter().filter(|&&k| k).count(), 8);
        assert!(out.first().copied().unwrap_or(false));
    }
}
