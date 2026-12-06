// SPDX-License-Identifier: GPL-3.0-or-later
//! The pixel check: is the screen this colour at this point, within a
//! tolerance.

use macronaut_core::script::PixelTarget;

use crate::image::Image;

/// Parse a stored colour: `"#rrggbb"` or `"rrggbb"` (any number of leading
/// `#`, surrounding blanks ignored), or a list `"[r, g, b]"` / `"r, g, b"`
/// of which the first three numbers count. Short `#rgb` is not a colour:
/// the Python engine never accepted it, and a script that relied on it
/// would behave differently between the two. `None` for anything else.
pub fn parse_colour(text: &str) -> Option<[i32; 3]> {
    let s = text.trim();
    if s.starts_with('[') || s.contains(',') {
        return parse_list(s);
    }
    let hex = s.trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .map(i32::from)
    };
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// `[r, g, b]` with at least three numbers, truncated towards zero like
/// Python's `int()` and not clamped: `[300, 0, 0]` with tolerance 50 still
/// matches pure red, as it did before.
fn parse_list(s: &str) -> Option<[i32; 3]> {
    let inner = s.trim_start_matches('[').trim_end_matches(']');
    let mut nums = inner
        .split(',')
        .map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite()));
    let mut next = || {
        nums.next()
            .flatten()
            .map(|v| v.trunc().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32)
    };
    Some([next()?, next()?, next()?])
}

/// Whether every channel at `(x, y)` is within `tolerance` of `want`.
/// Outside the frame is no match.
pub fn colour_at_matches(frame: &Image, x: i64, y: i64, want: [i32; 3], tolerance: u32) -> bool {
    let Some(got) = frame.pixel(x, y) else {
        return false;
    };
    got.iter()
        .zip(want)
        .all(|(&g, w)| i64::from(g).abs_diff(i64::from(w)) <= u64::from(tolerance))
}

/// The pixel sensor: the target's colour at its point (screenshot pixels),
/// within its tolerance. An unparseable colour or a point off the frame is
/// no match.
pub fn pixel_matches(frame: &Image, target: &PixelTarget) -> bool {
    match parse_colour(&target.color) {
        Some(want) => colour_at_matches(
            frame,
            i64::from(target.x),
            i64::from(target.y),
            want,
            target.tolerance,
        ),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse_in_every_stored_form() {
        assert_eq!(parse_colour("#1a2B3c"), Some([0x1a, 0x2b, 0x3c]));
        assert_eq!(parse_colour("1a2b3c"), Some([0x1a, 0x2b, 0x3c]));
        assert_eq!(parse_colour("  ##1a2b3c "), Some([0x1a, 0x2b, 0x3c]));
        assert_eq!(parse_colour("[10, 20, 30]"), Some([10, 20, 30]));
        assert_eq!(parse_colour("[10, 20, 30, 40]"), Some([10, 20, 30]));
        assert_eq!(parse_colour("10,20,30"), Some([10, 20, 30]));
    }

    #[test]
    fn malformed_colours_are_none() {
        for bad in [
            "",
            "#abc",
            "#12345",
            "#1234567",
            "#gg0000",
            "[1, 2]",
            "[a, b, c]",
            "#ééé",
        ] {
            assert_eq!(parse_colour(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn tolerance_is_per_channel_and_inclusive() {
        let frame = Image::filled(4, 4, [100, 150, 200]);
        let t = |color: &str, tolerance| PixelTarget {
            x: 1,
            y: 2,
            color: color.into(),
            tolerance,
            timeout_s: 0.0,
        };
        assert!(pixel_matches(&frame, &t("#6e96c8", 10)));
        assert!(!pixel_matches(&frame, &t("#6f96c8", 10)));
        assert!(pixel_matches(&frame, &t("[300, 150, 200]", 200)));
        // 110 vs 100 is exactly 10: inside.
        assert!(pixel_matches(&frame, &t("[110, 140, 210]", 10)));
        // One channel 11 off fails even though the others are exact.
        assert!(!pixel_matches(&frame, &t("[100, 150, 211]", 10)));
        assert!(pixel_matches(&frame, &t("[100, 150, 211]", 11)));
        assert!(pixel_matches(&frame, &t("#6496c8", 0)));
    }

    #[test]
    fn off_frame_or_unparseable_is_no_match() {
        let frame = Image::filled(4, 4, [0, 0, 0]);
        let mut t = PixelTarget {
            x: 4,
            y: 0,
            color: "#000000".into(),
            tolerance: 255,
            timeout_s: 0.0,
        };
        assert!(!pixel_matches(&frame, &t));
        t.x = -1;
        assert!(!pixel_matches(&frame, &t));
        t.x = 0;
        assert!(pixel_matches(&frame, &t));
        t.color = "black".into();
        assert!(!pixel_matches(&frame, &t));
    }
}
