// SPDX-License-Identifier: GPL-3.0-or-later
//! How long a match takes. Ignored by default: run it in release with
//! `cargo test -p macronaut-vision --release --test timing -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::time::Instant;

use common::{blocks, noise};
use macronaut_vision::{MatchOptions, Template, best_match};

fn median_ms(mut f: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

#[test]
#[ignore = "timing; run in release"]
#[allow(clippy::print_stdout)] // The measurement is this test's output.
fn a_full_hd_frame_against_a_64_px_template() {
    let frame = blocks(1920, 1080, 1);
    let tpl = Template::opaque(frame.crop(1500, 700, 64, 64).unwrap());
    let one = MatchOptions {
        scales: &[1.0],
        grayscale: false,
        ..MatchOptions::default()
    };
    let mut found = None;
    let single = median_ms(|| found = best_match(&frame, &tpl, &one));
    assert_eq!(found.map(|m| (m.left, m.top)), Some((1500, 700)));

    // The worst case a polling detect step pays: absent, every rung, both
    // colour and grey.
    let stranger = Template::opaque(blocks(64, 64, 2));
    let ladder = median_ms(|| {
        best_match(&frame, &stranger, &MatchOptions::default());
    });

    // White noise has no detail coarser than a pixel, so it is searched
    // exhaustively: the slowest single comparison there is.
    let noisy = noise(1920, 1080, 0, 256, 3);
    let noise_tpl = Template::opaque(noisy.crop(900, 500, 64, 64).unwrap());
    let exhaustive = median_ms(|| {
        best_match(&noisy, &noise_tpl, &one);
    });
    println!(
        "1920x1080 vs 64x64: one scale {single:.0} ms; full ladder miss (32 comparisons) {ladder:.0} ms;          one scale, exhaustive (white noise) {exhaustive:.0} ms"
    );
    assert!(single < 1000.0, "{single} ms");
}
