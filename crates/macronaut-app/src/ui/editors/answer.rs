// SPDX-License-Identifier: GPL-3.0-or-later
//! How a screen answer lands in an editor's working copy, and the colour
//! helpers the pixel fields share.

use super::{EdState, PointField, ScreenAnswer, ScreenRequest};
use macronaut_core::script::{Kind, Node, Test};

/// Reads "#rrggbb" (with or without the hash); `None` when it is not one.
pub fn hex_to_rgb(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let ch = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
    Some([ch(0)?, ch(2)?, ch(4)?])
}

/// A colour as "#rrggbb", lower case, as 2.3.7 wrote picked colours.
pub fn rgb_to_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The condition of an If or a Loop, to fill from a screen answer.
fn test_of(kind: &mut Kind) -> Option<&mut Test> {
    match kind {
        Kind::If(i) => Some(&mut i.condition.test),
        Kind::Loop(l) => Some(&mut l.condition.test),
        _ => None,
    }
}

/// Writes a screen answer into the working copy (see [`super::fulfil`]).
pub fn apply_answer(node: &mut Node, st: &mut EdState, req: &ScreenRequest, answer: ScreenAnswer) {
    match (req, answer) {
        (_, ScreenAnswer::Cancelled) => {}
        (ScreenRequest::PickPoint { field, .. }, ScreenAnswer::Point(x, y)) => {
            set_point(node, *field, x, y);
        }
        (ScreenRequest::PickColour { .. }, ScreenAnswer::Point(x, y)) => {
            set_point(node, PointField::Pixel, x, y);
        }
        (ScreenRequest::PickColour { .. }, ScreenAnswer::Pixel(x, y, c)) => {
            set_point(node, PointField::Pixel, x, y);
            set_colour(node, c);
        }
        (ScreenRequest::PickRegion { .. }, ScreenAnswer::Region(r)) => match &mut node.kind {
            Kind::DetectImage(d) => d.target.region = Some(r),
            Kind::DetectText(d) => d.target.region = Some(r),
            k => match test_of(k) {
                Some(Test::Image(t)) => t.region = Some(r),
                Some(Test::Text(t)) => t.region = Some(r),
                _ => {}
            },
        },
        (
            ScreenRequest::CaptureImage { .. } | ScreenRequest::BrowseImage { .. },
            ScreenAnswer::Image(path),
        ) => {
            st.result = None;
            match &mut node.kind {
                // A new image puts the click point back in its centre (2.13).
                Kind::DetectImage(d) => {
                    d.target.image_path = path;
                    d.then.offset_x = 0;
                    d.then.offset_y = 0;
                }
                k => {
                    if let Some(Test::Image(t)) = test_of(k) {
                        t.image_path = path;
                    }
                }
            }
        }
        _ => {}
    }
}

fn set_point(node: &mut Node, field: PointField, x: i32, y: i32) {
    match (&mut node.kind, field) {
        (Kind::Click(c), _) => (c.x, c.y) = (x, y),
        (Kind::Move(m), _) => (m.x, m.y) = (x, y),
        (Kind::Scroll(s), _) => (s.x, s.y) = (x, y),
        (Kind::Drag(d), PointField::To) => (d.to_x, d.to_y) = (x, y),
        (Kind::Drag(d), _) => (d.x, d.y) = (x, y),
        (Kind::AutoClick(a), _) => (a.fixed_x, a.fixed_y) = (x, y),
        (Kind::DetectPixel(d), _) => (d.target.x, d.target.y) = (x.max(0), y.max(0)),
        (k, _) => {
            if let Some(Test::Pixel(t)) = test_of(k) {
                (t.x, t.y) = (x.max(0), y.max(0));
            }
        }
    }
}

fn set_colour(node: &mut Node, c: [u8; 3]) {
    match &mut node.kind {
        Kind::DetectPixel(d) => d.target.color = rgb_to_hex(c),
        k => {
            if let Some(Test::Pixel(t)) = test_of(k) {
                t.color = rgb_to_hex(c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_read_and_write_as_hex() {
        assert_eq!(hex_to_rgb("#FF8000"), Some([255, 128, 0]));
        assert_eq!(hex_to_rgb("ff8000"), Some([255, 128, 0]));
        assert_eq!(hex_to_rgb("#ff80"), None);
        assert_eq!(hex_to_rgb("#gg0000"), None);
        assert_eq!(rgb_to_hex([255, 128, 0]), "#ff8000");
    }
}
