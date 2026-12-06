// SPDX-License-Identifier: GPL-3.0-or-later
//! Template matching end to end: files on disk, through the cache, through
//! `find_image` and `best_match`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::cell::Cell;

use common::{fill, in_disc, noise, save_rgb, save_rgba};
use macronaut_core::script::ImageTarget;
use macronaut_vision::{
    DEFAULT_SCALES, EARLY_EXIT, Image, MatchOptions, Template, TemplateCache, TemplateError,
    best_match, find, find_image, logical_to_physical,
};

fn load(p: &std::path::Path) -> Template {
    Template::load(p).unwrap()
}

/// 480x360 dark texture with a plain blue button, an orange panel whose
/// luminance is mid-grey (125), and a dithered copy of the button.
fn desk() -> Image {
    let mut img = noise(480, 360, 0, 60, 4);
    fill(&mut img, 60, 40, 120, 40, [40, 90, 200]);
    fill(&mut img, 300, 200, 120, 60, [206, 103, 26]);
    let mut rng = common::Rng::new(9);
    for y in 280..320 {
        for x in 60..180 {
            let c = [40i32, 90, 200].map(|v| (v + rng.range(0, 3) as i32 - 1).clamp(0, 255) as u8);
            img.put_pixel(x, y, c);
        }
    }
    img
}

#[test]
fn a_plain_coloured_button_is_found_where_it_actually_is() {
    // T321
    let shot = desk();
    let tpl = load(&save_rgb(
        &shot.crop(60, 40, 120, 40).unwrap(),
        "button.png",
    ));
    let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
    assert_eq!(
        (m.left, m.top),
        (60, 40),
        "a uniform template used to score 1.0 in the corner"
    );
    assert!(m.score > 0.99);
}

#[test]
fn a_colour_that_is_not_on_screen_is_not_found_in_the_corner() {
    // T322
    let shot = desk();
    let tpl = load(&save_rgb(
        &Image::filled(120, 40, [128, 128, 128]),
        "grey.png",
    ));
    let m = best_match(&shot, &tpl, &MatchOptions::default());
    assert!(m.is_none_or(|m| m.score < 0.5), "{m:?}");
    assert!(find(&shot, &tpl, 0.8, &MatchOptions::default()).is_none());
}

#[test]
fn a_uniform_template_is_not_rescued_by_brightness() {
    // T323: grey 125 must not answer to the orange panel of luminance 125.
    let shot = desk();
    let tpl = load(&save_rgb(
        &Image::filled(120, 60, [125, 125, 125]),
        "lum.png",
    ));
    let m = best_match(&shot, &tpl, &MatchOptions::default());
    assert!(m.is_none_or(|m| m.score < 0.5), "{m:?}");
    assert!(find(&shot, &tpl, 0.8, &MatchOptions::default()).is_none());
}

#[test]
fn one_grey_level_of_detail_is_enough_for_the_ordinary_path() {
    // T324
    let shot = desk();
    let tpl = load(&save_rgb(
        &shot.crop(60, 280, 120, 40).unwrap(),
        "dithered.png",
    ));
    let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
    assert!(m.score > 0.9, "{}", m.score);
    assert_eq!((m.left, m.top), (60, 280));
}

#[test]
fn an_ordinary_template_still_matches_the_way_it_did() {
    // T326
    let shot = desk();
    let tpl = load(&save_rgb(
        &shot.crop(200, 120, 90, 40).unwrap(),
        "textured.png",
    ));
    let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
    assert!(m.score > 0.99);
    assert_eq!((m.left, m.top), (200, 120));
}

/// 400x300 busy dark desktop with a green disc (radius 26) at (150, 100).
fn disc_desk() -> Image {
    let mut img = noise(400, 300, 0, 70, 11);
    for y in 0..60 {
        for x in 0..60 {
            if in_disc(x, y, 60, 26) {
                img.put_pixel(150 + x, 100 + y, [30, 160, 90]);
            }
        }
    }
    img
}

/// The disc cut out of the desktop, `under` left under the transparency.
fn cut_disc(shot: &Image, under: u8, name: &str) -> std::path::PathBuf {
    let mut rgba = Vec::new();
    for y in 0..60 {
        for x in 0..60 {
            let inside = in_disc(x, y, 60, 26);
            let c = if inside {
                shot.pixel(150 + x, 100 + y).unwrap()
            } else {
                [under; 3]
            };
            rgba.extend_from_slice(&c);
            rgba.push(if inside { 255 } else { 0 });
        }
    }
    save_rgba(&rgba, 60, 60, name)
}

#[test]
fn a_cut_out_icon_is_found_whatever_is_under_the_transparency() {
    // T327
    let shot = disc_desk();
    for (under, label) in [(0u8, "black"), (255, "white"), (128, "grey")] {
        let tpl = load(&cut_disc(&shot, under, &format!("disc_{label}.png")));
        assert!(tpl.is_masked());
        let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
        assert_eq!((m.left, m.top), (150, 100), "{label}");
        assert!(m.score > 0.95, "{label}: {}", m.score);
        assert!(
            find(&shot, &tpl, 0.8, &MatchOptions::default()).is_some(),
            "{label}"
        );
    }
}

#[test]
fn a_cut_out_icon_that_is_not_there_is_still_not_found() {
    // T328
    let shot = disc_desk();
    let mut rgba = Vec::new();
    for y in 0..60 {
        for x in 0..60 {
            rgba.extend_from_slice(&[35, 35, 35, if in_disc(x, y, 60, 26) { 255 } else { 0 }]);
        }
    }
    let tpl = load(&save_rgba(&rgba, 60, 60, "absent.png"));
    let m = best_match(&shot, &tpl, &MatchOptions::default());
    assert!(m.is_none_or(|m| m.score < 0.2), "{m:?}");
    assert!(find(&shot, &tpl, 0.8, &MatchOptions::default()).is_none());
}

#[test]
fn an_opaque_alpha_channel_changes_nothing() {
    // T329
    let shot = disc_desk();
    let crop = shot.crop(150, 100, 60, 60).unwrap();
    let rgba: Vec<u8> = crop
        .as_rgb()
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|[r, g, b]| [*r, *g, *b, 255])
        .collect();
    let tpl = load(&save_rgba(&rgba, 60, 60, "opaque_rgba.png"));
    assert!(
        !tpl.is_masked(),
        "an alpha channel that says nothing must not mask"
    );
    let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
    assert_eq!((m.left, m.top), (150, 100));
    assert!(m.score > 0.99);
}

#[test]
fn a_template_that_is_entirely_transparent_finds_nothing() {
    // T330
    let shot = disc_desk();
    let p = save_rgba(&[0u8; 40 * 40 * 4], 40, 40, "empty.png");
    assert!(matches!(
        Template::load(&p),
        Err(TemplateError::Transparent(_))
    ));
    let target = ImageTarget {
        image_path: p.to_string_lossy().into_owned(),
        ..ImageTarget::default()
    };
    assert!(find_image(&shot, &target, None, &mut TemplateCache::new(), &|| true).is_none());
}

#[test]
fn the_mask_is_scaled_with_the_template() {
    // T331
    let shot = disc_desk();
    let tpl = load(&cut_disc(&shot, 255, "disc_scaled.png"));
    let opts = MatchOptions {
        scales: &[0.75, 1.0, 1.5],
        ..MatchOptions::default()
    };
    let m = best_match(&shot, &tpl, &opts).unwrap();
    assert!(m.score > 0.95);
    assert_eq!((m.left, m.top), (150, 100));
}

#[test]
fn a_black_cut_out_icon_is_findable_at_all() {
    // T332: all-black kept pixels would make every ratio 0/0.
    let mut shot = noise(400, 300, 60, 200, 3);
    let mut rgba = Vec::new();
    for y in 0..40 {
        for x in 0..40 {
            let inside = in_disc(x, y, 40, 16);
            if inside {
                shot.put_pixel(200 + x, 150 + y, [0, 0, 0]);
            }
            rgba.extend_from_slice(&[0, 0, 0, if inside { 255 } else { 0 }]);
        }
    }
    let tpl = load(&save_rgba(&rgba, 40, 40, "black_icon.png"));
    let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
    assert!(m.score > 0.95, "{}", m.score);
    assert!(
        (m.left - 200).abs() <= 2 && (m.top - 150).abs() <= 2,
        "{m:?}"
    );
}

#[test]
fn a_black_area_on_screen_does_not_swallow_the_search() {
    // T333
    let mut shot = noise(400, 300, 60, 200, 5);
    fill(&mut shot, 10, 10, 130, 110, [0, 0, 0]);
    let mut rgba = Vec::new();
    for y in 0..40 {
        for x in 0..40 {
            let inside = in_disc(x, y, 40, 16);
            if inside {
                shot.put_pixel(300 + x, 200 + y, [30, 160, 90]);
            }
            rgba.extend_from_slice(&[30, 160, 90, if inside { 255 } else { 0 }]);
        }
    }
    let tpl = load(&save_rgba(&rgba, 40, 40, "green_icon.png"));
    let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
    assert!(m.score > 0.95, "{}", m.score);
    assert!(
        (m.left - 300).abs() <= 2 && (m.top - 200).abs() <= 2,
        "{m:?}"
    );
}

/// 400x300 black screen with a 24x18 red patch, yellow dots every 6 px,
/// at (260, 190); and the patch on its own.
fn haystack() -> (Image, Image) {
    let mut patch = Image::filled(24, 18, [220, 30, 30]);
    for x in (0..24).step_by(6) {
        for y in (0..18).step_by(6) {
            patch.put_pixel(x, y, [250, 250, 40]);
        }
    }
    let mut shot = Image::filled(400, 300, [0, 0, 0]);
    shot.paste(&patch, 260, 190);
    (shot, patch)
}

fn with_region(region: Option<[i32; 4]>) -> MatchOptions<'static> {
    MatchOptions {
        region,
        ..MatchOptions::default()
    }
}

#[test]
fn a_region_does_not_move_the_answer() {
    // T334
    let (shot, patch) = haystack();
    let tpl = Template::opaque(patch);
    let whole = find(&shot, &tpl, 0.9, &with_region(None)).unwrap();
    let inside = find(&shot, &tpl, 0.9, &with_region(Some([240, 170, 120, 100]))).unwrap();
    assert_eq!((whole.left, whole.top), (260, 190));
    assert_eq!((inside.left, inside.top), (260, 190));
}

#[test]
fn a_region_that_excludes_the_target_finds_nothing() {
    // T335
    let (shot, patch) = haystack();
    assert!(
        find(
            &shot,
            &Template::opaque(patch),
            0.9,
            &with_region(Some([0, 0, 100, 100]))
        )
        .is_none()
    );
}

#[test]
fn an_unusable_region_searches_everything_rather_than_nothing() {
    // T336
    let (shot, patch) = haystack();
    let tpl = Template::opaque(patch);
    for bad in [
        None,
        Some([10, 10, 0, 0]),
        Some([5000, 5000, 10, 10]),
        Some([-500, -500, 100, 100]),
    ] {
        let m = find(&shot, &tpl, 0.9, &with_region(bad)).unwrap();
        assert_eq!((m.left, m.top), (260, 190), "{bad:?}");
    }
}

#[test]
fn a_region_hanging_off_the_edge_is_clipped_not_discarded() {
    // T337
    let (shot, patch) = haystack();
    let m = find(
        &shot,
        &Template::opaque(patch),
        0.9,
        &with_region(Some([240, 170, 9000, 9000])),
    )
    .unwrap();
    assert_eq!((m.left, m.top), (260, 190));
}

#[test]
fn best_match_reports_the_same_box_with_and_without_a_region() {
    // T338
    let (shot, patch) = haystack();
    let m = best_match(
        &shot,
        &Template::opaque(patch),
        &with_region(Some([200, 150, 150, 120])),
    )
    .unwrap();
    assert_eq!((m.left, m.top), (260, 190));
}

#[test]
fn a_perfect_match_still_returns_the_same_answer() {
    // T339
    let (shot, patch) = haystack();
    let m = best_match(&shot, &Template::opaque(patch), &MatchOptions::default()).unwrap();
    assert_eq!((m.left, m.top), (260, 190));
    assert!(m.score >= EARLY_EXIT);
}

#[test]
fn the_template_is_still_found_at_a_different_size() {
    // T342
    let (shot, patch) = haystack();
    let grown = patch.resize_lanczos(32, 24);
    let m = best_match(&shot, &Template::opaque(grown), &MatchOptions::default()).unwrap();
    assert!(
        (m.left - 260).abs() <= 3 && (m.top - 190).abs() <= 3,
        "{m:?}"
    );
    assert!(m.score > 0.8, "{}", m.score);
}

#[test]
fn a_search_can_be_abandoned_part_way() {
    // T343
    let (shot, patch) = haystack();
    let calls = Cell::new(0);
    let stop_after_one = || {
        calls.set(calls.get() + 1);
        calls.get() <= 1
    };
    let opts = MatchOptions {
        keep_going: &stop_after_one,
        ..MatchOptions::default()
    };
    assert!(best_match(&shot, &Template::opaque(patch), &opts).is_none());
    assert!(calls.get() >= 2, "keep_going was never asked again");
}

#[test]
fn abandoning_reports_not_found_rather_than_a_partial_best() {
    // T344
    let (shot, patch) = haystack();
    let opts = MatchOptions {
        keep_going: &|| false,
        ..MatchOptions::default()
    };
    assert!(find(&shot, &Template::opaque(patch), 0.5, &opts).is_none());
}

#[test]
fn a_callback_that_never_stops_changes_nothing() {
    // T345
    let (shot, patch) = haystack();
    let tpl = Template::opaque(patch);
    let plain = best_match(&shot, &tpl, &MatchOptions::default());
    let guarded = best_match(
        &shot,
        &tpl,
        &MatchOptions {
            keep_going: &|| true,
            ..MatchOptions::default()
        },
    );
    assert_eq!(plain, guarded);
    assert_eq!(guarded.map(|m| (m.left, m.top)), Some((260, 190)));
}

#[test]
fn the_running_flow_actually_passes_the_stop_callback() {
    // T347: the entry point a running script calls takes the callback and
    // honours it.
    let (shot, patch) = haystack();
    let p = save_rgb(&patch, "patch.png");
    let target = ImageTarget {
        image_path: p.to_string_lossy().into_owned(),
        confidence: 0.5,
        ..ImageTarget::default()
    };
    let mut cache = TemplateCache::new();
    assert!(find_image(&shot, &target, None, &mut cache, &|| false).is_none());
    let found = find_image(&shot, &target, None, &mut cache, &|| true).unwrap();
    assert_eq!((found.cx, found.cy), (260 + 12, 190 + 9));
}

#[test]
fn a_missing_or_broken_template_is_not_found_not_an_error() {
    // Spec 4.2: never an error that ends a run.
    let (shot, _) = haystack();
    let mut cache = TemplateCache::new();
    let empty = common::temp_path("zero.png");
    std::fs::write(&empty, b"").unwrap();
    let junk = common::temp_path("junk.png");
    std::fs::write(&junk, b"this is not a picture").unwrap();
    for path in [
        String::new(),
        "Z:/nowhere/at/all.png".into(),
        empty.to_string_lossy().into_owned(),
        junk.to_string_lossy().into_owned(),
    ] {
        let target = ImageTarget {
            image_path: path.clone(),
            ..ImageTarget::default()
        };
        assert!(
            find_image(&shot, &target, None, &mut cache, &|| true).is_none(),
            "{path:?}"
        );
    }
    assert!(matches!(
        cache.get(&empty),
        Err(TemplateError::Unreadable { .. })
    ));
    assert!(matches!(
        cache.get(std::path::Path::new("Z:/nowhere/at/all.png")),
        Err(TemplateError::Missing(_))
    ));
}

#[test]
fn a_recaptured_template_is_picked_up_by_the_cache() {
    let (shot, patch) = haystack();
    let p = common::temp_path("recapture.png");
    image::save_buffer(
        &p,
        Image::filled(24, 18, [0, 200, 0]).as_rgb(),
        24,
        18,
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    let target = ImageTarget {
        image_path: p.to_string_lossy().into_owned(),
        confidence: 0.9,
        ..ImageTarget::default()
    };
    let mut cache = TemplateCache::new();
    assert!(find_image(&shot, &target, None, &mut cache, &|| true).is_none());
    // Different size as well as content, so the stamp changes even where the
    // file system's clock is coarse.
    let bigger = patch.resize_lanczos(24, 18);
    let mut framed = Image::filled(26, 20, [0, 0, 0]);
    framed.paste(&bigger, 1, 1);
    image::save_buffer(&p, framed.as_rgb(), 26, 20, image::ExtendedColorType::Rgb8).unwrap();
    assert!(find_image(&shot, &target, None, &mut cache, &|| true).is_some());
}

#[test]
fn a_monitor_left_of_the_primary_is_searched_in_grab_pixels() {
    // Spec 4.1/4.6: the grab's origin is the virtual desktop's top-left, so
    // a stored region at negative logical x maps to a positive grab x.
    let (shot, patch) = haystack();
    let desktop = [-400, 0, 400, 300];
    let region = logical_to_physical([-150, 180, 60, 40], shot.width(), shot.height(), desktop);
    assert_eq!(region, Some([250, 180, 60, 40]));
    let m = find(
        &shot,
        &Template::opaque(patch.clone()),
        0.9,
        &with_region(region),
    )
    .unwrap();
    assert_eq!((m.left, m.top), (260, 190));
    // At 200 % the grab is twice the logical size and so is everything in it.
    let big = shot.resize_lanczos(800, 600);
    let region = logical_to_physical([-150, 180, 60, 40], 800, 600, desktop);
    assert_eq!(region, Some([500, 360, 120, 80]));
    let m = find(&big, &Template::opaque(patch), 0.8, &with_region(region)).unwrap();
    assert!(
        (m.left - 520).abs() <= 2 && (m.top - 380).abs() <= 2,
        "{m:?}"
    );
    assert_eq!(m.scale, 2.0);
}

// ---- the ladder (T348-T354) -------------------------------------------------

const CAPTURE_WIDTH: f64 = 0.025;
const WINDOWS_SCALINGS: [f64; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];
const BROWSER_ZOOM: [f64; 11] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

fn covered(ratio: f64) -> bool {
    DEFAULT_SCALES
        .iter()
        .any(|s| (ratio - s).abs() / ratio < CAPTURE_WIDTH)
}

#[test]
fn a_common_scaling_ratio_has_a_rung() {
    // T348
    for r in [1.75, 0.571, 1.20, 0.833] {
        assert!(covered(r), "x{r} has no rung");
    }
}

/// A button with structure: blue face, light outline, a few glyph-like
/// bars, yellow dots along the middle.
fn button() -> Image {
    let (w, h) = (120, 34);
    let mut img = Image::filled(w, h, [58, 110, 200]);
    for x in 0..i64::from(w) {
        img.put_pixel(x, 0, [230, 236, 250]);
        img.put_pixel(x, i64::from(h) - 1, [230, 236, 250]);
    }
    for y in 0..i64::from(h) {
        img.put_pixel(0, y, [230, 236, 250]);
        img.put_pixel(i64::from(w) - 1, y, [230, 236, 250]);
    }
    for (i, bar) in [(12, 3), (19, 8), (30, 2), (36, 6), (47, 3)]
        .iter()
        .enumerate()
    {
        fill(
            &mut img,
            bar.0,
            9 + (i as i64 % 2) * 3,
            bar.1,
            14 - (i as i64 % 2) * 3,
            [255, 255, 255],
        );
    }
    for x in (0..i64::from(w)).step_by(17) {
        img.put_pixel(x, i64::from(h) / 2, [250, 220, 60]);
    }
    img
}

/// A dark desktop with rows of slightly lighter panels.
fn panel_desktop(w: u32, h: u32) -> Image {
    let mut img = Image::filled(w, h, [36, 38, 44]);
    for i in 0..80i64 {
        fill(
            &mut img,
            40 + (i % 7) * 260,
            40 + (i / 7) * 100,
            201,
            55,
            [52, 56, 64],
        );
    }
    img
}

#[test]
fn a_template_at_that_ratio_is_actually_found() {
    // T349. The Python test used a 1920x1080 desktop; a 700x420 one keeps
    // the debug-build test quick and tests the same thing (the rung).
    let tpl = Template::opaque(button());
    for ratio in [1.75, 0.571, 1.20, 0.833] {
        let mut shot = panel_desktop(700, 420);
        let w = (120.0_f64 * ratio).round() as u32;
        let h = (34.0_f64 * ratio).round() as u32;
        shot.paste(&button().resize_lanczos(w, h), 300, 200);
        let m = best_match(&shot, &tpl, &MatchOptions::default()).unwrap();
        assert!(
            (m.left - 300).abs() <= 6 && (m.top - 200).abs() <= 6,
            "x{ratio}: {m:?}"
        );
        assert!(m.score >= 0.85, "x{ratio} scored {}", m.score);
    }
}

#[test]
fn every_browser_zoom_level_in_range_has_a_rung() {
    // T350
    let missing: Vec<f64> = BROWSER_ZOOM.into_iter().filter(|z| !covered(*z)).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn the_uncovered_scaling_ratios_are_the_ones_we_think_they_are() {
    // T351
    let mut uncovered: Vec<f64> = Vec::new();
    for a in WINDOWS_SCALINGS {
        for b in WINDOWS_SCALINGS {
            if !covered(b / a) {
                let r = (b / a * 10_000.0).round() / 10_000.0;
                if !uncovered.contains(&r) {
                    uncovered.push(r);
                }
            }
        }
    }
    uncovered.sort_by(f64::total_cmp);
    assert_eq!(
        uncovered,
        vec![0.625, 0.7143, 0.8571, 0.875, 1.1429, 1.1667, 1.4, 1.6]
    );
}

#[test]
fn the_ladder_still_leads_with_no_scaling() {
    // T352
    assert_eq!(DEFAULT_SCALES.first(), Some(&1.0));
}

#[test]
fn the_ladder_has_not_quietly_doubled() {
    // T353
    assert!(DEFAULT_SCALES.len() <= 16);
}

#[test]
fn no_two_rungs_are_close_enough_to_be_the_same_rung() {
    // T354
    let mut s = DEFAULT_SCALES.to_vec();
    s.sort_by(f64::total_cmp);
    for pair in s.windows(2) {
        assert!((pair[1] - pair[0]) / pair[0] >= CAPTURE_WIDTH, "{pair:?}");
    }
}
