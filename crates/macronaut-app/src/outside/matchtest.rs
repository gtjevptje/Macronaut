// SPDX-License-Identifier: GPL-3.0-or-later
//! The editor's "Test match": the node's working copy
//! against a fresh screenshot, judged the way a run would judge it, with
//! a preview of where it matched. The judging is pure over a screenshot,
//! so tests feed it a made-up one; only [`spawn`] grabs the real screen.

use crate::ui::editors::MatchResult;
use macronaut_core::script::{ImageTarget, Kind, Node, Test, TextTarget};
use macronaut_engine::traits::Frame;
use macronaut_vision::{Image, MatchOptions, OcrEngine, PhraseResult, Template, best_match};
use std::path::Path;

/// What a node asks the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Probe {
    /// Find an image.
    Image(ImageTarget),
    /// Read text.
    Text(TextTarget),
}

/// What `node` would look for, when it looks for an image or text: a
/// Detect image or text node, or an If or Loop asking about one.
pub fn probe_of(node: &Node) -> Option<Probe> {
    let test = match &node.kind {
        Kind::DetectImage(d) => return Some(Probe::Image(d.target.clone())),
        Kind::DetectText(d) => return Some(Probe::Text(d.target.clone())),
        Kind::If(i) => &i.condition.test,
        Kind::Loop(l) => &l.condition.test,
        _ => return None,
    };
    match test {
        Test::Image(t) => Some(Probe::Image(t.clone())),
        Test::Text(t) => Some(Probe::Text(t.clone())),
        _ => None,
    }
}

/// The outcome of a test before the window shows it, answered before any
/// screen grab when the node is not ready to test.
pub fn precheck(probe: &Probe) -> Option<MatchResult> {
    match probe {
        Probe::Image(t)
            if t.image_path.trim().is_empty() || !Path::new(&t.image_path).is_file() =>
        {
            Some(MatchResult::NoImage)
        }
        Probe::Text(t) if t.text.trim().is_empty() => Some(MatchResult::NoText),
        _ => None,
    }
}

/// The screenshot with the found box, for the preview panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    /// The screenshot, at most [`PREVIEW_MAX_W`] wide.
    pub width: u32,
    /// Its height.
    pub height: u32,
    /// Its RGBA bytes.
    pub rgba: Vec<u8>,
    /// The found box in preview pixels: x, y, w, h.
    pub found: [f32; 4],
    /// Whether the find passes the node's threshold (green) or not (amber).
    pub pass: bool,
    /// The line above the picture.
    pub label: String,
}

/// The widest a preview picture is, as in 2.3.7.
pub const PREVIEW_MAX_W: u32 = 760;

/// The line above an image preview.
pub fn image_label(pct: u32, need: u32) -> String {
    format!("Best match: {pct}%   (threshold {need}%)   — box shows where it matched on screen")
}

/// A whole percent, rounded half to even as Python's `round` did.
fn pct(v: f64) -> u32 {
    (v * 100.0).round_ties_even().clamp(0.0, 100.0) as u32
}

/// The search area of a stored region in frame pixels.
fn region(frame: &Frame, r: Option<[i32; 4]>) -> Option<[i32; 4]> {
    r.and_then(|r| frame.to_physical(r))
}

/// The preview of `found` on `frame`, scaled down to fit.
pub fn preview(frame: &Frame, found: [i32; 4], pass: bool, label: String) -> Option<Preview> {
    let (w, h) = super::geometry::fit_width(frame.width, frame.height, PREVIEW_MAX_W);
    let full = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())?;
    let small = if (w, h) == (frame.width, frame.height) {
        full
    } else {
        image::imageops::resize(&full, w, h, image::imageops::FilterType::Triangle)
    };
    let k = w as f32 / frame.width.max(1) as f32;
    Some(Preview {
        width: w,
        height: h,
        rgba: small.into_raw(),
        found: found.map(|v| v as f32 * k),
        pass,
        label,
    })
}

/// Judges an image target against `frame`.
pub fn judge_image(frame: &Frame, t: &ImageTarget) -> (MatchResult, Option<Preview>) {
    let template = match Template::load(Path::new(&t.image_path)) {
        Ok(t) => t,
        Err(macronaut_vision::TemplateError::Missing(_)) => return (MatchResult::NoImage, None),
        Err(_) => return (MatchResult::Unreadable, None),
    };
    let shot = match Image::from_rgba(frame.width, frame.height, &frame.rgba) {
        Ok(s) => s,
        Err(e) => return (MatchResult::Failed(e.to_string()), None),
    };
    let opts = MatchOptions {
        region: region(frame, t.region),
        ..MatchOptions::default()
    };
    let Some(m) = best_match(&shot, &template, &opts) else {
        return (MatchResult::Unreadable, None);
    };
    let (got, need) = (pct(m.score), pct(t.confidence));
    let pass = m.score >= t.confidence;
    let found = [m.left, m.top, m.width, m.height];
    (
        MatchResult::Image { pct: got, need },
        preview(frame, found, pass, image_label(got, need)),
    )
}

/// 2.3.7's summary of a phrase search (`_phrase_summary`), without its
/// leading mark: the editor draws its own.
pub fn summary(pr: &PhraseResult) -> String {
    let p = pct(pr.score);
    let words = |list: &[(String, f64)]| {
        list.iter()
            .map(|(w, s)| format!("“{w}” {}%", pct(*s)))
            .collect::<Vec<_>>()
            .join(",  ")
    };
    if pr.tier == 1 {
        format!("Gold match — every word ≥90% (phrase {p}%).")
    } else if pr.tier == 2 {
        format!(
            "Match {p}% (weighted average).\nWords:  {}",
            words(&pr.per_word)
        )
    } else if !pr.per_word.is_empty() {
        format!(
            "Best effort {p}% — closest pieces:  {}",
            words(&pr.per_word)
        )
    } else {
        "Not found.".to_string()
    }
}

/// How close each word must be: fuzzy or strict, as a run reads it.
fn word_threshold(t: &TextTarget) -> f64 {
    if t.fuzzy { 0.8 } else { 0.99 }
}

/// The share of words a fuzzy phrase may weigh in at, as a run uses it.
const MED_THRESH: f64 = 0.6;

/// Judges a text target against `frame` with `engine`.
pub fn judge_text(
    engine: &dyn OcrEngine,
    frame: &Frame,
    t: &TextTarget,
) -> (MatchResult, Option<Preview>) {
    let shot = match Image::from_rgba(frame.width, frame.height, &frame.rgba) {
        Ok(s) => s,
        Err(e) => return (MatchResult::Failed(e.to_string()), None),
    };
    let pr = match macronaut_vision::match_phrase(
        engine,
        &shot,
        region(frame, t.region),
        &t.text,
        t.case_sensitive,
        word_threshold(t),
        MED_THRESH,
        true,
    ) {
        Ok(pr) => pr,
        Err(e) => return (MatchResult::Failed(e.to_string()), None),
    };
    let result = MatchResult::Text {
        summary: summary(&pr),
        matched: pr.matched,
        score: pr.score,
        need: t.min_score,
        strong: pr.tier == 1,
    };
    let shown = pr.found.as_ref().filter(|_| pr.matched).and_then(|b| {
        let r = &b.rect;
        let pass = pr.score >= t.min_score;
        let label = image_label(pct(pr.score), pct(t.min_score));
        preview(frame, [r.left, r.top, r.width, r.height], pass, label)
    });
    (result, shown)
}

/// What the test thread reports.
#[derive(Debug)]
pub enum JobMsg {
    /// The screen is grabbed: the window can come back.
    Grabbed,
    /// The result and, when something was found, its preview.
    Done(MatchResult, Option<Box<Preview>>),
}

/// Runs a test on a thread of its own: waits for the window to get out of
/// the way, grabs the screen, judges. `wake` asks the window for a frame.
#[cfg(windows)]
pub fn spawn(
    probe: Probe,
    settle: std::time::Duration,
    wake: impl Fn() + Send + 'static,
) -> std::sync::mpsc::Receiver<JobMsg> {
    use macronaut_engine::traits::Screen;
    let (tx, rx) = std::sync::mpsc::channel();
    let job = move || {
        std::thread::sleep(settle);
        let mut screen = macronaut_win::screen::WinScreen::new();
        let grabbed = screen.grab();
        let _ = tx.send(JobMsg::Grabbed);
        wake();
        let (result, shown) = match grabbed {
            Err(e) => (MatchResult::Failed(e.to_string()), None),
            Ok(frame) => match &probe {
                Probe::Image(t) => judge_image(&frame, t),
                Probe::Text(t) => match macronaut_win::ocr::WinOcr::new() {
                    Ok(engine) => judge_text(&engine, &frame, t),
                    Err(e) => (MatchResult::NoOcr(e.to_string()), None),
                },
            },
        };
        let _ = tx.send(JobMsg::Done(result, shown.map(Box::new)));
        wake();
    };
    if let Err(e) = std::thread::Builder::new()
        .name("macronaut-match-test".into())
        .spawn(job)
    {
        tracing::error!("the match test could not start: {e}");
    }
    rx
}

#[cfg(test)]
#[path = "matchtest_tests.rs"]
mod tests;
