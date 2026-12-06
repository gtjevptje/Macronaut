// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding text on the screen, given something that can read it.
//!
//! The recogniser itself lives behind [`OcrEngine`]; everything else is here:
//! cropping to the search area, shrinking an image the engine would refuse,
//! the word and phrase matching rules, the second read at a larger size when
//! the first found nothing, and mapping every box back to screenshot pixels.

use macronaut_core::script::TextTarget;
use thiserror::Error;

use crate::image::Image;
use crate::similarity::text_similarity;
use crate::template::PhysRegion;

/// A box in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

impl Rect {
    /// The centre, rounded down.
    pub fn centre(&self) -> (i32, i32) {
        (self.left + self.width / 2, self.top + self.height / 2)
    }

    fn right(&self) -> i32 {
        self.left + self.width
    }

    fn bottom(&self) -> i32 {
        self.top + self.height
    }

    fn centre_y(&self) -> f64 {
        f64::from(self.top) + f64::from(self.height) / 2.0
    }
}

/// One recognised word.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// What was read.
    pub text: String,
    /// Where, in the pixels of the image that was read.
    pub rect: Rect,
    /// The engine's confidence, 0..=1 (Windows OCR always says 1.0).
    pub score: f64,
}

/// One recognised line and, when the engine has them, its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The whole line's text.
    pub text: String,
    /// The line's box: the union of its words.
    pub rect: Rect,
    /// The engine's confidence, 0..=1.
    pub score: f64,
    /// Exact word boxes; empty when the engine only knows lines, in which
    /// case words are estimated by splitting the line's box.
    pub words: Vec<Word>,
}

/// Why text could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum OcrError {
    /// No recogniser on this machine (no language pack, for instance).
    #[error("text recognition unavailable: {0}")]
    Unavailable(String),
    /// The recogniser failed on this image.
    #[error("text recognition failed: {0}")]
    Failed(String),
}

/// A text recogniser. The Windows crate supplies the real one; tests use
/// fakes.
pub trait OcrEngine {
    /// Read every line in `image`; boxes are in `image`'s pixels.
    fn recognise(&self, image: &Image) -> Result<Vec<Line>, OcrError>;
    /// The longest side the engine accepts; 0 for no limit. Windows OCR
    /// returns nothing at all, not an error, for an image one pixel over.
    fn max_dimension(&self) -> u32;
}

/// What a read found, in screenshot pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// Lines, in the engine's order.
    pub lines: Vec<Word>,
    /// Words with any text in them, in reading order (top, then left).
    pub words: Vec<Word>,
}

/// A text box that matched, in screenshot pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBox {
    /// Where.
    pub rect: Rect,
    /// The text read there (the matched words joined by spaces, or the line).
    pub text: String,
    /// Phrase similarity for a phrase match, engine confidence for a line.
    pub score: f64,
}

/// How well a phrase matched.
#[derive(Clone, Debug, PartialEq)]
pub struct PhraseResult {
    /// Every word was found, in order, side by side.
    pub matched: bool,
    /// 1: every word above 90 %; 2: matched with some weaker words;
    /// 3: best effort, not matched; 0: nothing to compare.
    pub tier: u8,
    /// Length-weighted average word similarity, 0..=1.
    pub score: f64,
    /// The box spanning the matched words.
    pub found: Option<TextBox>,
    /// Each matched (or nearest) word and its similarity.
    pub per_word: Vec<(String, f64)>,
}

impl PhraseResult {
    fn nothing() -> PhraseResult {
        PhraseResult {
            matched: false,
            tier: 0,
            score: 0.0,
            found: None,
            per_word: Vec::new(),
        }
    }
}

/// A text match for a running script: the centre of the box (screenshot
/// pixels) and what was read there.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundText {
    /// Centre x.
    pub cx: i32,
    /// Centre y.
    pub cy: i32,
    /// The text read there; goes into the target's `store_var`.
    pub text: String,
    /// The full box.
    pub rect: Rect,
}

/// Word similarity a phrase's words need to count at all.
const MED_THRESH: f64 = 0.6;
/// Word similarity a single word needs in fuzzy mode.
const FUZZ_RATIO: f64 = 0.8;
/// Word similarity a single word needs with fuzzy matching off.
const STRICT_RATIO: f64 = 0.99;
/// The second read's enlargement, at most.
pub const ZOOM: f64 = 2.0;
/// The second read's pixel budget: what a wait-for-text may spend per poll
/// on a screen the text has not appeared on yet.
pub const ZOOM_MAX_PX: f64 = 12_000_000.0;
/// An enlargement below this recovers too little to pay a second read for.
pub const ZOOM_MIN_FACTOR: f64 = 1.15;

/// The scale an image must be shrunk by for the engine to accept it, and
/// the shrunk image; `None` when it fits as it is (every ordinary screen,
/// so the check costs nothing on the common path).
pub fn fit_to_engine(image: &Image, max_dimension: u32) -> Option<(Image, f64)> {
    let longest = image.width().max(image.height());
    if max_dimension == 0 || longest <= max_dimension {
        return None;
    }
    let scale = f64::from(max_dimension) / f64::from(longest);
    let w = ((f64::from(image.width()) * scale) as u32).max(1);
    let h = ((f64::from(image.height()) * scale) as u32).max(1);
    Some((image.resize_lanczos(w, h), scale))
}

/// How much the second read enlarges a `w` x `h` image: up to [`ZOOM`],
/// within [`ZOOM_MAX_PX`] and the engine's size limit; 0.0 when the most it
/// may enlarge is under [`ZOOM_MIN_FACTOR`], which skips the second read.
pub fn zoom_factor(w: u32, h: u32, max_dimension: u32) -> f64 {
    let px = (f64::from(w) * f64::from(h)).max(1.0);
    let mut factor = ZOOM.min((ZOOM_MAX_PX / px).sqrt());
    if max_dimension > 0 {
        factor = factor.min(f64::from(max_dimension) / f64::from(w.max(h).max(1)));
    }
    if factor >= ZOOM_MIN_FACTOR {
        factor
    } else {
        0.0
    }
}

/// The search area as a crop and its origin. A region is clipped to the
/// screenshot; one that leaves nothing gives `None` and nothing is read.
fn crop(shot: &Image, region: Option<PhysRegion>) -> Option<(Image, i32, i32)> {
    let Some([x, y, w, h]) = region else {
        return Some((shot.clone(), 0, 0));
    };
    let x0 = i64::from(x).max(0);
    let y0 = i64::from(y).max(0);
    let x1 = (i64::from(x) + i64::from(w)).min(i64::from(shot.width()));
    let y1 = (i64::from(y) + i64::from(h)).min(i64::from(shot.height()));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let img = shot.crop(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)?;
    Some((img, x0 as i32, y0 as i32))
}

/// Words of a line: the engine's own boxes, or the line's box split in
/// proportion to each token's length when the engine gave none.
fn words_of(line: &Line) -> Vec<Word> {
    if !line.words.is_empty() {
        return line.words.clone();
    }
    let toks: Vec<&str> = line.text.split_whitespace().collect();
    if toks.len() <= 1 {
        return if toks.is_empty() {
            Vec::new()
        } else {
            vec![line.clone_as_word()]
        };
    }
    let total: usize = toks.iter().map(|t| t.chars().count()).sum::<usize>().max(1);
    let r = line.rect;
    let char_px = f64::from(r.width) / line.text.chars().count().max(1) as f64;
    let mut x = f64::from(r.left);
    toks.iter()
        .map(|tk| {
            let share = tk.chars().count() as f64 / total as f64;
            let wt = ((f64::from(r.width) * share) as i32).max(1);
            let word = Word {
                text: (*tk).to_string(),
                rect: Rect {
                    left: x as i32,
                    top: r.top,
                    width: wt,
                    height: r.height,
                },
                score: line.score,
            };
            x += f64::from(wt) + char_px;
            word
        })
        .collect()
}

impl Line {
    fn clone_as_word(&self) -> Word {
        Word {
            text: self.text.clone(),
            rect: self.rect,
            score: self.score,
        }
    }
}

/// Map a box read from an image scaled by `scale` back to screenshot
/// pixels, truncating as the Python engine did.
fn unscale(r: Rect, scale: f64, ox: i32, oy: i32) -> Rect {
    let f = |v: i32| (f64::from(v) / scale) as i32;
    Rect {
        left: f(r.left) + ox,
        top: f(r.top) + oy,
        width: f(r.width).max(1),
        height: f(r.height).max(1),
    }
}

/// Read the search area: crop first (which on a very wide desktop may be
/// what brings it under the engine's limit at full resolution), shrink if
/// the engine would still refuse it, recognise, map back.
pub fn read(
    engine: &dyn OcrEngine,
    shot: &Image,
    region: Option<PhysRegion>,
) -> Result<Reading, OcrError> {
    let Some((img, ox, oy)) = crop(shot, region) else {
        return Ok(Reading::default());
    };
    let (lines, scale) = match fit_to_engine(&img, engine.max_dimension()) {
        Some((small, scale)) => (engine.recognise(&small)?, scale),
        None => (engine.recognise(&img)?, 1.0),
    };
    let mut reading = Reading::default();
    for line in &lines {
        reading.lines.push(Word {
            text: line.text.clone(),
            rect: unscale(line.rect, scale, ox, oy),
            score: line.score,
        });
        for w in words_of(line) {
            if w.text.trim().is_empty() {
                continue;
            }
            reading.words.push(Word {
                rect: unscale(w.rect, scale, ox, oy),
                ..w
            });
        }
    }
    // Stable, so words on one line at one x keep the engine's order.
    reading.words.sort_by_key(|w| (w.rect.top, w.rect.left));
    Ok(reading)
}

fn fold(s: &str, case_sensitive: bool) -> String {
    if case_sensitive {
        s.to_string()
    } else {
        s.to_lowercase()
    }
}

/// The word nearest `target` whatever its score, for a best-effort answer.
fn closest<'a>(target: &str, words: &'a [Word], case_sensitive: bool) -> Option<(&'a Word, f64)> {
    let needle = fold(target, case_sensitive);
    let mut best: Option<(&Word, f64)> = None;
    for w in words {
        let q = text_similarity(&needle, &fold(&w.text, case_sensitive));
        if q > best.map_or(0.0, |b| b.1) {
            best = Some((w, q));
        }
    }
    best
}

/// Match `target` against already-read words. A single word needs
/// `word_thresh`. A phrase is found word by word: each next word must score
/// at least `med_thresh`, sit on the same line (centres within 70 % of the
/// median word height) and follow to the right within a gap of 2.2 median
/// heights; the phrase score is the average similarity weighted by target
/// word length, so accumulated misreads in a long sentence do not sink it.
pub fn match_words(
    words: &[Word],
    target: &str,
    case_sensitive: bool,
    word_thresh: f64,
    med_thresh: f64,
) -> PhraseResult {
    let raw: Vec<&str> = target.split_whitespace().collect();
    if raw.is_empty() || words.is_empty() {
        return PhraseResult::nothing();
    }
    let tgs: Vec<String> = raw.iter().map(|t| fold(t, case_sensitive)).collect();
    let folded: Vec<String> = words
        .iter()
        .map(|w| fold(&w.text, case_sensitive))
        .collect();

    if let [only] = tgs.as_slice() {
        let mut best: Option<(&Word, f64)> = None;
        for (w, text) in words.iter().zip(&folded) {
            let sim = text_similarity(only, text);
            let wins = best.is_none_or(|(bw, bs)| sim > bs || (sim == bs && w.score > bw.score));
            if sim >= word_thresh && wins {
                best = Some((w, sim));
            }
        }
        if let Some((w, sim)) = best {
            return PhraseResult {
                matched: true,
                tier: if sim > 0.9 { 1 } else { 2 },
                score: sim,
                found: Some(TextBox {
                    rect: w.rect,
                    text: w.text.clone(),
                    score: w.score,
                }),
                per_word: vec![(w.text.clone(), sim)],
            };
        }
        let near = raw.first().and_then(|t| closest(t, words, case_sensitive));
        return PhraseResult {
            matched: false,
            tier: 3,
            score: near.map_or(0.0, |n| n.1),
            found: None,
            per_word: near.map(|(w, q)| (w.text.clone(), q)).into_iter().collect(),
        };
    }

    let mut heights: Vec<i32> = words.iter().map(|w| w.rect.height).collect();
    heights.sort_unstable();
    let medh = heights.get(heights.len() / 2).copied().unwrap_or(12);
    let vtol = f64::from(((0.7 * f64::from(medh)) as i32).max(5));
    let htol = 5;
    let max_gap = ((2.2 * f64::from(medh)) as i32).max(10);
    let weights: Vec<usize> = tgs.iter().map(|t| t.chars().count()).collect();
    let weight_sum = weights.iter().sum::<usize>().max(1) as f64;

    let mut best_seq: Option<(f64, Vec<(usize, f64)>)> = None;
    for (si, start_text) in folded.iter().enumerate() {
        let Some(first) = tgs.first() else { break };
        let s0 = text_similarity(first, start_text);
        if s0 < med_thresh {
            continue;
        }
        let mut seq = vec![(si, s0)];
        let mut prev = si;
        let mut complete = true;
        for tg in tgs.iter().skip(1) {
            let Some(p) = words.get(prev) else { break };
            let mut cand: Option<(usize, f64)> = None;
            for (mi, (m, text)) in words.iter().zip(&folded).enumerate() {
                if mi == prev || (m.rect.centre_y() - p.rect.centre_y()).abs() > vtol {
                    continue;
                }
                let gap = m.rect.left - p.rect.right();
                if gap < -htol || gap > max_gap {
                    continue;
                }
                let sim = text_similarity(tg, text);
                if sim >= med_thresh && sim > cand.map_or(0.0, |c| c.1) {
                    cand = Some((mi, sim));
                }
            }
            match cand {
                Some(c) => {
                    seq.push(c);
                    prev = c.0;
                }
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if !complete {
            continue;
        }
        let avg = seq
            .iter()
            .zip(&weights)
            .map(|((_, s), &w)| s * w as f64)
            .sum::<f64>()
            / weight_sum;
        if best_seq.as_ref().is_none_or(|b| avg > b.0) {
            best_seq = Some((avg, seq));
        }
    }

    if let Some((avg, seq)) = best_seq.filter(|b| b.0 >= med_thresh) {
        let chain: Vec<(&Word, f64)> = seq
            .iter()
            .filter_map(|&(i, s)| words.get(i).map(|w| (w, s)))
            .collect();
        let l = chain.iter().map(|(w, _)| w.rect.left).min().unwrap_or(0);
        let t = chain.iter().map(|(w, _)| w.rect.top).min().unwrap_or(0);
        let r = chain.iter().map(|(w, _)| w.rect.right()).max().unwrap_or(0);
        let b = chain
            .iter()
            .map(|(w, _)| w.rect.bottom())
            .max()
            .unwrap_or(0);
        let text = chain
            .iter()
            .map(|(w, _)| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let gold = chain.iter().all(|(_, s)| *s > 0.9) && avg >= word_thresh;
        return PhraseResult {
            matched: true,
            tier: if gold { 1 } else { 2 },
            score: avg,
            found: Some(TextBox {
                rect: Rect {
                    left: l,
                    top: t,
                    width: r - l,
                    height: b - t,
                },
                text,
                score: avg,
            }),
            per_word: chain.iter().map(|(w, s)| (w.text.clone(), *s)).collect(),
        };
    }

    let mut best_single: Option<(&Word, f64)> = None;
    for t in &raw {
        if let Some((w, q)) = closest(t, words, case_sensitive)
            && best_single.is_none_or(|b| q > b.1)
        {
            best_single = Some((w, q));
        }
    }
    match best_single.filter(|b| b.1 >= med_thresh) {
        Some((w, q)) => PhraseResult {
            matched: false,
            tier: 3,
            score: q,
            found: None,
            per_word: vec![(w.text.clone(), q)],
        },
        None => PhraseResult {
            tier: 3,
            ..PhraseResult::nothing()
        },
    }
}

/// The second read: enlarge the search area and match again. Screen text
/// is small and recognisers are trained on scans, so a phrase missed at
/// native size often reads at twice the size. Only a match is kept, with
/// its box divided back out and the crop origin added after that (the
/// origin is in screen pixels, the box in enlarged ones). `None` when the
/// enlargement is not worth paying for, the read failed, or it found
/// nothing either.
fn zoom_rescue(
    engine: &dyn OcrEngine,
    shot: &Image,
    region: Option<PhysRegion>,
    target: &str,
    case_sensitive: bool,
    word_thresh: f64,
    med_thresh: f64,
) -> Option<PhraseResult> {
    let (img, ox, oy) = crop(shot, region)?;
    let factor = zoom_factor(img.width(), img.height(), engine.max_dimension());
    if factor == 0.0 {
        return None;
    }
    let w = ((f64::from(img.width()) * factor) as u32).max(1);
    let h = ((f64::from(img.height()) * factor) as u32).max(1);
    let big = img.resize_lanczos(w, h);
    let reading = read(engine, &big, None).ok()?;
    let mut pr = match_words(
        &reading.words,
        target,
        case_sensitive,
        word_thresh,
        med_thresh,
    );
    if !pr.matched {
        return None;
    }
    let back = |v: i32| (f64::from(v) / factor).round_ties_even() as i32;
    if let Some(found) = pr.found.as_mut() {
        let r = found.rect;
        found.rect = Rect {
            left: back(r.left) + ox,
            top: back(r.top) + oy,
            width: back(r.width).max(1),
            height: back(r.height).max(1),
        };
    }
    Some(pr)
}

/// Read the screen for a phrase and, when that finds nothing and `zoom` is
/// on, read it again enlarged. A failed second read keeps the first answer,
/// so a near-miss is always described in the picture the user is looking at.
#[allow(clippy::too_many_arguments)]
pub fn match_phrase(
    engine: &dyn OcrEngine,
    shot: &Image,
    region: Option<PhysRegion>,
    target: &str,
    case_sensitive: bool,
    word_thresh: f64,
    med_thresh: f64,
    zoom: bool,
) -> Result<PhraseResult, OcrError> {
    let reading = read(engine, shot, region)?;
    Ok(match_on(
        engine,
        shot,
        region,
        &reading,
        target,
        case_sensitive,
        word_thresh,
        med_thresh,
        zoom,
    ))
}

#[allow(clippy::too_many_arguments)]
fn match_on(
    engine: &dyn OcrEngine,
    shot: &Image,
    region: Option<PhysRegion>,
    reading: &Reading,
    target: &str,
    case_sensitive: bool,
    word_thresh: f64,
    med_thresh: f64,
    zoom: bool,
) -> PhraseResult {
    let pr = match_words(
        &reading.words,
        target,
        case_sensitive,
        word_thresh,
        med_thresh,
    );
    if pr.matched || !zoom {
        return pr;
    }
    zoom_rescue(
        engine,
        shot,
        region,
        target,
        case_sensitive,
        word_thresh,
        med_thresh,
    )
    .unwrap_or(pr)
}

/// Whether `needle` stands in `hay` as a whole word: not run on into a
/// letter or digit on either side.
fn contains_word(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    hay.match_indices(needle).any(|(i, m)| {
        let before = hay[..i].chars().next_back();
        let after = hay[i + m.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Find `wanted` (the target's text after variable substitution) with the
/// target's matching options, in `region` (screenshot pixels) or the whole
/// frame. A phrase must match at or above `min_score`. A single word that
/// does not match as a word falls back to the lines: a line containing it,
/// or (fuzzy) one similar enough, from lines the engine is at least
/// `min_score` sure of. The box comes back in screenshot pixels.
pub fn find_text(
    engine: &dyn OcrEngine,
    frame: &Image,
    target: &TextTarget,
    wanted: &str,
    region: Option<PhysRegion>,
) -> Result<Option<FoundText>, OcrError> {
    if wanted.trim().is_empty() {
        return Ok(None);
    }
    let word_thresh = if target.fuzzy {
        FUZZ_RATIO
    } else {
        STRICT_RATIO
    };
    let reading = read(engine, frame, region)?;
    let pr = match_on(
        engine,
        frame,
        region,
        &reading,
        wanted,
        target.case_sensitive,
        word_thresh,
        MED_THRESH,
        true,
    );
    let found = |b: &TextBox| FoundText {
        cx: b.rect.centre().0,
        cy: b.rect.centre().1,
        text: b.text.clone(),
        rect: b.rect,
    };
    if pr.matched
        && pr.score >= target.min_score
        && let Some(b) = &pr.found
    {
        return Ok(Some(found(b)));
    }
    if wanted.split_whitespace().count() >= 2 {
        // The phrase did not confirm; a whole line will not do better.
        return Ok(None);
    }
    let needle = fold(wanted, target.case_sensitive);
    let mut best: Option<(&Word, f64)> = None;
    for line in &reading.lines {
        if line.score < target.min_score {
            continue;
        }
        let hay = fold(&line.text, target.case_sensitive);
        // Exact (case-sensitive, not fuzzy) wants the whole word: "Star"
        // must never be found inside "Starred".
        let exact = target.case_sensitive && !target.fuzzy;
        let quality =
            if (exact && contains_word(&hay, &needle)) || (!exact && hay.contains(&needle)) {
                1.0
            } else if target.fuzzy {
                let q = text_similarity(&needle, &hay);
                if q < FUZZ_RATIO {
                    continue;
                }
                q
            } else {
                continue;
            };
        if best.is_none_or(|(bw, bq)| quality > bq || (quality == bq && line.score > bw.score)) {
            best = Some((line, quality));
        }
    }
    Ok(best.map(|(line, _)| {
        found(&TextBox {
            rect: line.rect,
            text: line.text.clone(),
            score: line.score,
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, left: i32, top: i32, width: i32, height: i32) -> Word {
        Word {
            text: text.into(),
            rect: Rect {
                left,
                top,
                width,
                height,
            },
            score: 1.0,
        }
    }

    #[test]
    fn an_exact_word_is_never_found_inside_a_longer_one() {
        assert!(contains_word("☆ Star 12", "Star"));
        assert!(contains_word("Star", "Star"));
        assert!(contains_word("(Star)", "Star"));
        assert!(!contains_word("Starred 12", "Star"));
        assert!(!contains_word("Unstar", "Star"));
        assert!(contains_word("Starred Star", "Star"));
        assert!(!contains_word("anything", ""));
    }

    #[test]
    fn a_phrase_is_found_word_by_word_side_by_side() {
        let words = [
            word("Save", 100, 50, 40, 14),
            word("changes", 146, 51, 70, 14),
            word("Cancel", 300, 50, 60, 14),
        ];
        let pr = match_words(&words, "save changes", false, 0.8, 0.6);
        assert!(pr.matched);
        assert_eq!(pr.tier, 1);
        let f = pr.found.unwrap();
        assert_eq!(
            f.rect,
            Rect {
                left: 100,
                top: 50,
                width: 116,
                height: 15
            }
        );
        assert_eq!(f.text, "Save changes");
    }

    #[test]
    fn words_too_far_apart_or_on_another_line_are_not_a_phrase() {
        let far = [
            word("Save", 100, 50, 40, 14),
            word("changes", 400, 50, 70, 14),
        ];
        assert!(!match_words(&far, "save changes", false, 0.8, 0.6).matched);
        let below = [
            word("Save", 100, 50, 40, 14),
            word("changes", 146, 80, 70, 14),
        ];
        assert!(!match_words(&below, "save changes", false, 0.8, 0.6).matched);
        // A slight overlap (OCR boxes touch) is still side by side.
        let tight = [
            word("Save", 100, 50, 40, 14),
            word("changes", 137, 50, 70, 14),
        ];
        assert!(match_words(&tight, "save changes", false, 0.8, 0.6).matched);
    }

    #[test]
    fn a_misread_word_lowers_the_tier_not_the_match() {
        let words = [
            word("Save", 100, 50, 40, 14),
            word("chanqes", 146, 50, 70, 14),
        ];
        let pr = match_words(&words, "Save changes", false, 0.8, 0.6);
        assert!(pr.matched);
        assert_eq!(pr.tier, 2);
        assert!(pr.score < 1.0 && pr.score > 0.8, "{}", pr.score);
    }

    #[test]
    fn case_sensitivity_is_honoured() {
        let words = [word("CANCEL", 10, 10, 60, 14)];
        assert!(match_words(&words, "cancel", false, 0.8, 0.6).matched);
        assert!(!match_words(&words, "cancel", true, 0.99, 0.6).matched);
    }

    #[test]
    fn a_single_word_prefers_the_closest_then_the_surest() {
        let mut a = word("Cancal", 10, 10, 60, 14);
        a.score = 0.9;
        let b = word("Cancel", 10, 40, 60, 14);
        let pr = match_words(&[a.clone(), b], "cancel", false, 0.8, 0.6);
        assert_eq!(pr.found.map(|f| f.rect.top), Some(40));
        let mut c = a.clone();
        c.score = 1.0;
        c.rect.top = 70;
        let pr = match_words(&[a, c], "cancel", false, 0.8, 0.6);
        assert_eq!(pr.found.map(|f| f.rect.top), Some(70));
    }

    #[test]
    fn lines_without_word_boxes_are_split_by_length() {
        let line = Line {
            text: "ab cdef".into(),
            rect: Rect {
                left: 0,
                top: 0,
                width: 70,
                height: 10,
            },
            score: 1.0,
            words: Vec::new(),
        };
        let ws = words_of(&line);
        assert_eq!(ws.len(), 2);
        assert_eq!(
            ws.first().map(|w| (w.rect.left, w.rect.width)),
            Some((0, 23))
        );
        assert_eq!(
            ws.get(1).map(|w| (w.rect.left, w.rect.width)),
            Some((33, 46))
        );
    }

    #[test]
    fn zoom_factor_rules() {
        // T370, T371, T372 and the dimension clamp of T362, T363.
        assert_eq!(zoom_factor(1920, 1080, 10000), 2.0);
        assert_eq!(zoom_factor(1366, 768, 10000), 2.0);
        assert_eq!(zoom_factor(400, 120, 10000), 2.0);
        assert!((zoom_factor(3840, 2160, 10000) - 1.203).abs() < 0.01);
        assert!((zoom_factor(3000, 2000, 10000) - 1.41).abs() < 0.01);
        assert_eq!(zoom_factor(20000, 12000, 10000), 0.0);
    }
}
