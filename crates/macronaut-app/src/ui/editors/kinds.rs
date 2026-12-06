// SPDX-License-Identifier: GPL-3.0-or-later
//! The family choice at the top of the Click, Type and Detect editors:
//! which kinds it offers, what a new one starts as, and switching between
//! them without losing what was typed.

use super::EdState;
use macronaut_core::script::*;

/// The kinds a family choice offers, in the order of its segments.
const CLICK_KINDS: [&str; 4] = ["Click", "Move", "Drag", "Scroll"];
const TYPE_KINDS: [&str; 2] = ["Key / combo", "Type text"];
const DETECT_KINDS: [&str; 3] = ["Image", "Text", "Pixel"];

/// The kind a node dropped from the palette opens on: the first of its
/// family, or the kind an old file named.
pub fn first_kind(family: &str) -> Kind {
    match family {
        "move" => fresh(1, Family::Click),
        "drag" => fresh(2, Family::Click),
        "scroll" => fresh(3, Family::Click),
        "type" | "key" | "combo" => fresh(0, Family::Type),
        "text" => fresh(1, Family::Type),
        "wait" => Kind::Wait(Wait {
            ms: 500.0,
            ..Default::default()
        }),
        "detect" | "wait_image" => fresh(0, Family::Detect),
        "wait_text" => fresh(1, Family::Detect),
        "wait_pixel" => fresh(2, Family::Detect),
        _ => fresh(0, Family::Click),
    }
}

/// A new step of segment `index` of `family`, with the defaults the
/// editor shows for a new node.
pub fn fresh(index: usize, family: Family) -> Kind {
    let timeout_s = 5.0;
    match (family, index) {
        (Family::Click, 1) => Kind::Move(Move::default()),
        (Family::Click, 2) => Kind::Drag(Drag::default()),
        (Family::Click, 3) => Kind::Scroll(Scroll::default()),
        (Family::Click, _) => Kind::Click(Click::default()),
        (Family::Type, 1) => Kind::Type(TypeText::default()),
        (Family::Type, _) => Kind::Key(macronaut_core::script::Key::default()),
        (Family::Detect, 1) => Kind::DetectText(DetectText {
            target: TextTarget {
                timeout_s,
                ..Default::default()
            },
            ..Default::default()
        }),
        (Family::Detect, 2) => Kind::DetectPixel(DetectPixel {
            target: PixelTarget {
                color: "#ffffff".into(),
                timeout_s,
                ..Default::default()
            },
            ..Default::default()
        }),
        _ => Kind::DetectImage(DetectImage {
            target: ImageTarget {
                timeout_s,
                ..Default::default()
            },
            ..Default::default()
        }),
    }
}

/// The family choice a kind sits in: its segments and its index.
pub fn segments(kind: &Kind) -> Option<(&'static [&'static str], usize)> {
    Some(match kind {
        Kind::Click(_) => (&CLICK_KINDS, 0),
        Kind::Move(_) => (&CLICK_KINDS, 1),
        Kind::Drag(_) => (&CLICK_KINDS, 2),
        Kind::Scroll(_) => (&CLICK_KINDS, 3),
        Kind::Key(_) => (&TYPE_KINDS, 0),
        Kind::Type(_) => (&TYPE_KINDS, 1),
        Kind::DetectImage(_) => (&DETECT_KINDS, 0),
        Kind::DetectText(_) => (&DETECT_KINDS, 1),
        Kind::DetectPixel(_) => (&DETECT_KINDS, 2),
        _ => return None,
    })
}

/// Switches the working copy to segment `index` of its family. What was
/// typed into the old kind is kept aside, so switching back restores it;
/// the delay and the enabled switch carry over.
pub fn switch_kind(node: &mut Node, st: &mut EdState, index: usize) {
    let family = node.kind.family();
    let common = node.kind.common().cloned();
    let old = std::mem::replace(&mut node.kind, Kind::End);
    let target = fresh(index, family);
    let same = |k: &Kind| std::mem::discriminant(k) == std::mem::discriminant(&target);
    st.stash
        .retain(|k| std::mem::discriminant(k) != std::mem::discriminant(&old));
    st.stash.push(old);
    node.kind = match st.stash.iter().position(same) {
        Some(i) => st.stash.remove(i),
        None => target,
    };
    if let (Some(c), Some(dst)) = (common, node.kind.common_mut()) {
        *dst = c;
    }
    st.result = None;
    st.problem = None;
}
