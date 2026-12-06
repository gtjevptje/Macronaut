// SPDX-License-Identifier: GPL-3.0-or-later
//! Text matching end to end against fake recognisers: fitting oversized
//! screens, the zoom rescue, and where the boxes end up.
//! T356, T373 and T374 need the real Windows engine and
//! belong to the crate that wraps it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::cell::RefCell;

use common::fill;
use macronaut_core::script::TextTarget;
use macronaut_vision::{
    Image, Line, OcrEngine, OcrError, Rect, ZOOM_MAX_PX, find_text, fit_to_engine, match_phrase,
    read, zoom_factor,
};

/// Reads one word, and only once the image has been enlarged: below some
/// glyph size Windows OCR returns nothing rather than something wrong. It
/// places the word where an enlargement of a 200 px wide image puts it.
struct NeedsGlasses {
    min_w: u32,
    at: (i32, i32),
    size: (i32, i32),
    reads: RefCell<Vec<(u32, u32)>>,
}

impl NeedsGlasses {
    fn new(min_w: u32) -> NeedsGlasses {
        NeedsGlasses {
            min_w,
            at: (30, 40),
            size: (50, 12),
            reads: RefCell::new(Vec::new()),
        }
    }
}

impl OcrEngine for NeedsGlasses {
    fn recognise(&self, image: &Image) -> Result<Vec<Line>, OcrError> {
        self.reads
            .borrow_mut()
            .push((image.width(), image.height()));
        if image.width() < self.min_w {
            return Ok(Vec::new());
        }
        let f = f64::from(image.width()) / 200.0;
        let s = |v: i32| (f64::from(v) * f) as i32;
        Ok(vec![Line {
            text: "Cancel".into(),
            rect: Rect {
                left: s(self.at.0),
                top: s(self.at.1),
                width: s(self.size.0),
                height: s(self.size.1),
            },
            score: 1.0,
            words: Vec::new(),
        }])
    }

    fn max_dimension(&self) -> u32 {
        10_000
    }
}

fn shot(w: u32, h: u32) -> Image {
    Image::filled(w, h, [240, 240, 240])
}

fn phrase(
    eng: &NeedsGlasses,
    img: &Image,
    region: Option<[i32; 4]>,
    zoom: bool,
) -> macronaut_vision::PhraseResult {
    match_phrase(eng, img, region, "Cancel", false, 0.8, 0.6, zoom).unwrap()
}

#[test]
fn text_too_small_to_read_once_is_read_on_the_second_try() {
    // T364
    let eng = NeedsGlasses::new(400);
    assert!(phrase(&eng, &shot(200, 150), None, true).matched);
    let reads = eng.reads.borrow();
    assert_eq!(reads.len(), 2, "{reads:?}");
    assert!(reads[1].0 > reads[0].0, "the second read has to be bigger");
}

#[test]
fn a_first_read_that_succeeds_costs_no_second_one() {
    // T365
    let eng = NeedsGlasses::new(0);
    assert!(phrase(&eng, &shot(200, 150), None, true).matched);
    assert_eq!(eng.reads.borrow().len(), 1);
}

#[test]
fn the_rescue_can_be_turned_off() {
    // T366
    let eng = NeedsGlasses::new(400);
    assert!(!phrase(&eng, &shot(200, 150), None, false).matched);
    assert_eq!(eng.reads.borrow().len(), 1);
}

#[test]
fn a_rescue_that_also_fails_keeps_the_first_answer() {
    // T367
    let eng = NeedsGlasses::new(u32::MAX);
    let plain = phrase(&eng, &shot(200, 150), None, false);
    let both = phrase(&eng, &shot(200, 150), None, true);
    assert_eq!(both, plain);
    assert_eq!(eng.reads.borrow().len(), 3, "the rescue was not even tried");
}

#[test]
fn the_box_comes_back_in_the_coordinates_of_the_real_screen() {
    // T368
    let eng = NeedsGlasses::new(400);
    let r = phrase(&eng, &shot(200, 150), None, true)
        .found
        .unwrap()
        .rect;
    assert!((r.left - 30).abs() <= 1 && (r.top - 40).abs() <= 1, "{r:?}");
    assert!(
        (r.width - 50).abs() <= 1 && (r.height - 12).abs() <= 1,
        "{r:?}"
    );
}

#[test]
fn a_search_area_offset_survives_the_rescue_too() {
    // T369
    let eng = NeedsGlasses::new(400);
    let r = phrase(&eng, &shot(400, 300), Some([100, 60, 200, 150]), true)
        .found
        .unwrap()
        .rect;
    assert!(
        (r.left - 130).abs() <= 1 && (r.top - 100).abs() <= 1,
        "{r:?}"
    );
}

#[test]
fn a_four_k_screen_is_enlarged_as_far_as_the_budget_allows() {
    // T370
    let f = zoom_factor(3840, 2160, 10_000);
    assert!((f - 1.203).abs() < 0.01, "x{f}");
}

#[test]
fn the_enlargement_is_still_bounded() {
    // T371
    assert_eq!(zoom_factor(1920, 1080, 10_000), 2.0);
    assert_eq!(zoom_factor(400, 120, 10_000), 2.0);
    for (w, h) in [(3840u32, 2160u32), (5120, 2880), (7680, 4320)] {
        let f = zoom_factor(w, h, 10_000);
        assert!(
            f64::from(w) * f64::from(h) * f * f <= ZOOM_MAX_PX * 1.01,
            "{w}x{h} x{f}"
        );
    }
}

#[test]
fn an_enlargement_too_small_to_help_is_not_paid_for() {
    // T372. 4000x2300 already allows less than x1.15 within the budget;
    // the Python test used 20000x12000, which is 720 MB as RGB here.
    assert_eq!(zoom_factor(20_000, 12_000, 10_000), 0.0);
    assert_eq!(zoom_factor(4000, 2300, 10_000), 0.0);
    let eng = NeedsGlasses::new(u32::MAX);
    phrase(&eng, &shot(4000, 2300), None, true);
    assert_eq!(
        eng.reads.borrow().len(),
        1,
        "paid for an enlargement it decided against"
    );
}

/// A recogniser that refuses oversized images the way Windows OCR does
/// (an empty answer, not an error) and otherwise reports one line, "Save
/// changes", over the dark pixels it sees.
struct DarkInk {
    limit: u32,
    seen: RefCell<Vec<(u32, u32)>>,
}

impl DarkInk {
    fn new() -> DarkInk {
        DarkInk {
            limit: 10_000,
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl OcrEngine for DarkInk {
    fn recognise(&self, image: &Image) -> Result<Vec<Line>, OcrError> {
        self.seen.borrow_mut().push((image.width(), image.height()));
        if image.width().max(image.height()) > self.limit {
            return Ok(Vec::new());
        }
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, -1i64, -1i64);
        for y in 0..i64::from(image.height()) {
            for x in 0..i64::from(image.width()) {
                if image.pixel(x, y).is_some_and(|p| p[0] < 128) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        if x1 < 0 {
            return Ok(Vec::new());
        }
        let (l, t, w, h) = (
            x0 as i32,
            y0 as i32,
            (x1 - x0 + 1) as i32,
            (y1 - y0 + 1) as i32,
        );
        Ok(vec![Line {
            text: "Save changes".into(),
            rect: Rect {
                left: l,
                top: t,
                width: w,
                height: h,
            },
            score: 1.0,
            words: Vec::new(),
        }])
    }

    fn max_dimension(&self) -> u32 {
        self.limit
    }
}

/// A wide strip with a dark 120x16 block where the phrase would be.
fn strip(width: u32, at: (i64, i64)) -> Image {
    let mut img = Image::filled(width, 400, [245, 245, 245]);
    fill(&mut img, at.0, at.1, 120, 16, [10, 10, 10]);
    img
}

fn save_changes() -> TextTarget {
    TextTarget {
        text: "Save changes".into(),
        ..TextTarget::default()
    }
}

#[test]
fn the_engine_declares_a_size_limit() {
    // T355: the read path asks the engine for its limit, not a constant.
    let mut eng = DarkInk::new();
    eng.limit = 3000;
    let img = strip(3500, (60, 180));
    read(&eng, &img, None).unwrap();
    assert_eq!(eng.seen.borrow().first().map(|s| s.0), Some(3000));
}

#[test]
fn a_narrow_image_is_not_resized_at_all() {
    // T357
    assert!(fit_to_engine(&strip(1920, (60, 180)), 10_000).is_none());
    let eng = DarkInk::new();
    read(&eng, &strip(1920, (60, 180)), None).unwrap();
    assert_eq!(eng.seen.borrow().as_slice(), &[(1920, 400)]);
}

#[test]
fn text_on_an_oversized_screen_is_still_found() {
    // T358
    let eng = DarkInk::new();
    let found = find_text(
        &eng,
        &strip(10_400, (60, 180)),
        &save_changes(),
        "Save changes",
        None,
    )
    .unwrap();
    assert!(
        found.is_some(),
        "the engine's limit swallowed the whole read"
    );
}

#[test]
fn the_box_comes_back_in_screenshot_pixels_not_scaled_ones() {
    // T359
    let eng = DarkInk::new();
    let at = (10_400 - 900, 180);
    let f = find_text(
        &eng,
        &strip(10_400, at),
        &save_changes(),
        "Save changes",
        None,
    )
    .unwrap()
    .unwrap();
    assert!(
        (i64::from(f.rect.left) - at.0).abs() <= 3,
        "found at {}, planted at {}",
        f.rect.left,
        at.0
    );
    assert!((i64::from(f.rect.top) - at.1).abs() <= 3, "{:?}", f.rect);
    assert!(f.rect.left + f.rect.width <= 10_400);
}

#[test]
fn words_and_regions_agree_on_an_oversized_screen() {
    // T360
    let eng = DarkInk::new();
    let r = read(&eng, &strip(10_400, (60, 180)), None).unwrap();
    assert!(!r.words.is_empty() && !r.lines.is_empty());
    assert!(
        r.words
            .iter()
            .any(|w| w.text.to_lowercase().contains("save"))
    );
    let line = &r.lines[0];
    assert!(r.words.iter().all(|w| w.rect.left >= line.rect.left));
}

#[test]
fn a_region_on_an_oversized_screen_is_cropped_before_fitting() {
    // T361
    let eng = DarkInk::new();
    let at = (10_400 - 900, 180);
    let region = [at.0 as i32 - 60, 140, 600, 120];
    let f = find_text(
        &eng,
        &strip(10_400, at),
        &save_changes(),
        "Save changes",
        Some(region),
    )
    .unwrap()
    .unwrap();
    assert!(
        (i64::from(f.rect.left) - at.0).abs() <= 1,
        "found at {}",
        f.rect.left
    );
    assert_eq!(
        eng.seen.borrow().first(),
        Some(&(600, 120)),
        "the crop was shrunk or not made"
    );
}

#[test]
fn the_rescue_never_enlarges_past_what_the_engine_accepts() {
    // T362
    let lim = 10_000u32;
    let shapes = [
        (5760u32, 190u32),
        (5120, 240),
        (6400, 320),
        (10_320, 200),
        (5120, 1440),
        (7680, 2160),
    ];
    let mut reached = 0;
    for (w, h) in shapes {
        let f = zoom_factor(w, h, lim);
        if f > 0.0 {
            reached += 1;
        }
        assert!(f64::from(w.max(h)) * f <= f64::from(lim), "{w}x{h} at x{f}");
    }
    assert!(
        reached >= 3,
        "the clamp this test exists for was never reached"
    );
}

#[test]
fn an_ordinary_screen_still_gets_the_full_rescue() {
    // T363
    assert_eq!(zoom_factor(1920, 1080, 10_000), 2.0);
    assert_eq!(zoom_factor(1366, 768, 10_000), 2.0);
}

#[test]
fn find_text_honours_min_score_case_and_the_line_fallback() {
    // Spec 5.3 steps 3 and 4 through the public entry point.
    let eng = DarkInk::new();
    let img = strip(800, (60, 180));
    let target = |text: &str, cs: bool, fuzzy: bool| TextTarget {
        text: text.into(),
        case_sensitive: cs,
        fuzzy,
        ..TextTarget::default()
    };
    // One word of the line: found as a word, centre of that word's box.
    let f = find_text(&eng, &img, &target("changes", false, true), "changes", None)
        .unwrap()
        .unwrap();
    assert_eq!(f.text, "changes");
    assert!(f.cx > 60 + 30, "{f:?}");
    // Case-sensitive miss on the word and on the line.
    assert!(
        find_text(&eng, &img, &target("SAVE", true, true), "SAVE", None)
            .unwrap()
            .is_none()
    );
    // A run-together misread matches no single word but is close to the
    // whole line; with fuzzy off it is not close enough.
    let f = find_text(
        &eng,
        &img,
        &target("savechanges", false, true),
        "savechanges",
        None,
    )
    .unwrap()
    .unwrap();
    assert_eq!(f.text, "Save changes");
    assert!(
        find_text(
            &eng,
            &img,
            &target("savechanges", false, false),
            "savechanges",
            None
        )
        .unwrap()
        .is_none()
    );
    // A phrase that does not confirm never falls back to lines.
    assert!(
        find_text(
            &eng,
            &img,
            &target("Save nothing", false, true),
            "Save nothing",
            None
        )
        .unwrap()
        .is_none()
    );
    // Nothing to look for is nothing found, without reading.
    assert!(
        find_text(&eng, &img, &target("", false, true), "  ", None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn an_engine_failure_is_reported_not_swallowed() {
    struct Broken;
    impl OcrEngine for Broken {
        fn recognise(&self, _: &Image) -> Result<Vec<Line>, OcrError> {
            Err(OcrError::Failed("driver gone".into()))
        }
        fn max_dimension(&self) -> u32 {
            0
        }
    }
    let r = find_text(&Broken, &shot(100, 50), &save_changes(), "Save", None);
    assert!(matches!(r, Err(OcrError::Failed(_))));
}
